//! Windows built-in Media Foundation AAC-LC hardware/local encoder MFT.
//!
//! Encodes 48 kHz stereo 16-bit PCM into raw AAC-LC packets (192 kbps) with
//! `MF_MT_USER_DATA` extracted for zero-re-encode MP4 muxing.

use crate::fail;
use clip_core::{
    audio::{
        AAC_FRAME_SAMPLES, AUDIO_BITRATE, AUDIO_CHANNELS, AUDIO_SAMPLE_RATE, AudioPacket,
        AudioStreamConfig,
    },
    replay::TICKS_PER_SECOND,
};
use std::{mem::ManuallyDrop, sync::Arc};
use windows::{
    Win32::{Media::MediaFoundation::*, System::Com::CoTaskMemFree},
    core::{Interface, Result},
};

/// Bytes per 1024-sample stereo 16-bit PCM frame (4096 bytes).
const PCM_FRAME_BYTES: u32 = (AAC_FRAME_SAMPLES * (AUDIO_CHANNELS as usize) * 2) as u32;
/// Duration of one 1024-sample AAC frame at 48 kHz in 100 ns units (~213,333 ticks).
pub const AAC_FRAME_TICKS: i64 =
    (AAC_FRAME_SAMPLES as i64 * TICKS_PER_SECOND) / AUDIO_SAMPLE_RATE as i64;

struct Activation(IMFActivate);
impl Drop for Activation {
    fn drop(&mut self) {
        // SAFETY: shutdown releases any MFT resources held by the activation.
        if let Err(e) = unsafe { self.0.ShutdownObject() } {
            eprintln!("AAC ShutdownObject: {e}");
        }
    }
}

pub(super) struct AacEncoder {
    _activation: Activation,
    transform: IMFTransform,
    pub stream_config: AudioStreamConfig,
    output_buf_size: u32,
}

impl AacEncoder {
    pub fn open() -> Result<Self> {
        let input_info = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Audio,
            guidSubtype: MFAudioFormat_PCM,
        };
        let output_info = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Audio,
            guidSubtype: MFAudioFormat_AAC,
        };
        let mut raw = std::ptr::null_mut();
        let mut count = 0u32;
        let items = unsafe {
            MFTEnumEx(
                MFT_CATEGORY_AUDIO_ENCODER,
                MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_LOCALMFT | MFT_ENUM_FLAG_SORTANDFILTER,
                Some(&input_info),
                Some(&output_info),
                &mut raw,
                &mut count,
            )?;
            let mut list = Vec::with_capacity(count as usize);
            for i in 0..count as usize {
                if let Some(item) = raw.add(i).read() {
                    list.push(item);
                }
            }
            CoTaskMemFree(Some(raw.cast()));
            list
        };
        if items.is_empty() {
            return Err(fail("Media Foundation no encontró ningún encoder AAC"));
        }

        let mut last_err = None;
        for item in items {
            match Self::activate(item) {
                Ok(enc) => return Ok(enc),
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.unwrap_or_else(|| fail("Ningún encoder AAC aceptó 48 kHz estéreo")))
    }

    fn activate(item: IMFActivate) -> Result<Self> {
        // SAFETY: configure synchronous built-in AAC encoder for 48 kHz stereo PCM -> AAC-LC 192 kbps.
        unsafe {
            let transform: IMFTransform = item.ActivateObject()?;
            let activation = Activation(item);

            let input = MFCreateMediaType()?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            input.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            input.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            input.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE)?;
            input.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, u32::from(AUDIO_CHANNELS))?;
            let block_align = u32::from(AUDIO_CHANNELS) * 2;
            input.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, block_align)?;
            input.SetUINT32(
                &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
                AUDIO_SAMPLE_RATE * block_align,
            )?;
            transform.SetInputType(0, &input, 0)?;

            let output = MFCreateMediaType()?;
            output.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            output.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
            output.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            output.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE)?;
            output.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, u32::from(AUDIO_CHANNELS))?;
            output.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AUDIO_BITRATE / 8)?;
            output.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?; // raw AAC-LC frames
            output.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)?; // AAC-LC L2
            transform.SetOutputType(0, &output, 0)?;

            let actual = transform.GetOutputCurrentType(0)?;
            let user_data_len = actual.GetBlobSize(&MF_MT_USER_DATA)? as usize;
            let mut user_data = vec![0u8; user_data_len];
            actual.GetBlob(&MF_MT_USER_DATA, &mut user_data, None)?;

            let out_info = transform.GetOutputStreamInfo(0)?;
            let output_buf_size = out_info.cbSize.max(4096);

            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;

            Ok(Self {
                _activation: activation,
                transform,
                stream_config: AudioStreamConfig {
                    sample_rate: AUDIO_SAMPLE_RATE,
                    channels: AUDIO_CHANNELS,
                    bitrate: AUDIO_BITRATE,
                    user_data: Arc::from(user_data),
                },
                output_buf_size,
            })
        }
    }

    /// Encodes one 1024-sample stereo `i16` PCM chunk (`PCM_FRAME_BYTES`) stamped at `qpc_pts`.
    pub fn encode(&self, pcm: &[i16], qpc_pts: i64, out: &mut Vec<AudioPacket>) -> Result<()> {
        debug_assert_eq!(pcm.len() * 2, PCM_FRAME_BYTES as usize);
        // SAFETY: synchronous MFT call; every buffer Lock is paired with Unlock.
        unsafe {
            let buf = MFCreateMemoryBuffer(PCM_FRAME_BYTES)?;
            let mut ptr = std::ptr::null_mut();
            buf.Lock(&mut ptr, None, None)?;
            std::ptr::copy_nonoverlapping(pcm.as_ptr().cast::<u8>(), ptr, PCM_FRAME_BYTES as usize);
            let _ = buf.Unlock();
            buf.SetCurrentLength(PCM_FRAME_BYTES)?;

            let sample = MFCreateSample()?;
            sample.AddBuffer(&buf)?;
            sample.SetSampleTime(qpc_pts)?;
            sample.SetSampleDuration(AAC_FRAME_TICKS)?;

            self.transform.ProcessInput(0, &sample, 0)?;
            self.drain_available(out)
        }
    }

    pub fn flush(&self, out: &mut Vec<AudioPacket>) -> Result<()> {
        // SAFETY: end-of-stream + drain flushes trailing AAC encoder delay frames.
        unsafe {
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0);
            let _ = self.drain_available(out);
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            Ok(())
        }
    }

    unsafe fn drain_available(&self, out: &mut Vec<AudioPacket>) -> Result<()> {
        // SAFETY: caller ensures MFT is active. ManuallyDrop fields are always taken.
        unsafe {
            loop {
                let sample = MFCreateSample()?;
                sample.AddBuffer(&MFCreateMemoryBuffer(self.output_buf_size)?)?;
                let mut buffer = MFT_OUTPUT_DATA_BUFFER {
                    pSample: ManuallyDrop::new(Some(sample)),
                    ..Default::default()
                };
                let mut status = 0u32;
                let res =
                    self.transform
                        .ProcessOutput(0, std::slice::from_mut(&mut buffer), &mut status);
                let produced = ManuallyDrop::take(&mut buffer.pSample);
                drop(ManuallyDrop::take(&mut buffer.pEvents));
                match res {
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                    Err(e) => return Err(e),
                    Ok(()) => {
                        if let Some(s) = produced {
                            let pts = s.GetSampleTime()?;
                            let dur = s.GetSampleDuration().unwrap_or(AAC_FRAME_TICKS).max(1);
                            let mem = s.ConvertToContiguousBuffer()?;
                            let mut ptr = std::ptr::null_mut();
                            let mut len = 0u32;
                            mem.Lock(&mut ptr, None, Some(&mut len))?;
                            let bytes = std::slice::from_raw_parts(ptr, len as usize).to_vec();
                            let _ = mem.Unlock();
                            if !bytes.is_empty() {
                                out.push(AudioPacket {
                                    data: Arc::from(bytes),
                                    qpc_pts: pts,
                                    duration: dur,
                                });
                            }
                        }
                    }
                }
            }
            Ok(())
        }
    }
}

/// Reconstructs the compressed AAC `IMFMediaType` for zero-re-encode MP4 muxing.
pub(crate) fn compressed_media_type(cfg: &AudioStreamConfig) -> Result<IMFMediaType> {
    // SAFETY: scalar attributes and MF_MT_USER_DATA blob from the live AAC encoder.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, cfg.sample_rate)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, u32::from(cfg.channels))?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, cfg.bitrate / 8)?;
        t.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
        t.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)?;
        t.SetBlob(&MF_MT_USER_DATA, &cfg.user_data)?;
        Ok(t)
    }
}

/// Used by `encoder::replay` when verifying audio packets in child tests.
#[allow(dead_code)]
pub(crate) fn _check_interface(_: &impl Interface) {}
