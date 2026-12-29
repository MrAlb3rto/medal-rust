//! Safe local clip listing, opening, revealing in Explorer and guarded deletion.
use clip_core::library::{ClipEntry, format_bytes, format_library_summary, is_published_mp4};
use std::{
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use windows::{
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    core::{HSTRING, Result, w},
};

/// Maximum clip entries kept in memory per scan.
pub const MAX_LIBRARY_ENTRIES: usize = 500;

#[derive(Debug, Clone)]
pub struct LocalClip {
    pub entry: ClipEntry,
    pub path: PathBuf,
}

/// Scans direct children of `dir` for finalized `.mp4` clips, sorted newest-first.
/// Returns an empty list if `dir` does not exist yet.
pub fn list_clips(dir: &Path) -> Result<Vec<LocalClip>> {
    let read_dir = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => {
            return Err(crate::fail(&format!(
                "No se pudo leer la carpeta '{}': {e}",
                dir.display()
            )));
        }
    };
    let mut clips = Vec::new();
    for item in read_dir {
        if clips.len() >= MAX_LIBRARY_ENTRIES {
            break;
        }
        let Ok(entry) = item else {
            continue;
        };
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_published_mp4(&name) {
            continue;
        }
        let modified_secs = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        clips.push(LocalClip {
            entry: ClipEntry {
                name,
                bytes: meta.len(),
                modified_secs,
            },
            path,
        });
    }
    clips.sort_by(|a, b| {
        b.entry
            .modified_secs
            .cmp(&a.entry.modified_secs)
            .then_with(|| b.entry.name.cmp(&a.entry.name))
    });
    Ok(clips)
}

/// Opens a clip with the system default video player.
pub fn open_clip(path: &Path) -> Result<()> {
    let target = HSTRING::from(path.as_os_str());
    // SAFETY: delegates playback of a local finalized MP4 to Windows shell association.
    let res = unsafe { ShellExecuteW(None, w!("open"), &target, None, None, SW_SHOWNORMAL) };
    if (res.0 as isize) <= 32 {
        return Err(crate::fail(&format!(
            "No se pudo abrir '{}'",
            path.display()
        )));
    }
    Ok(())
}

/// Opens Windows Explorer with `path` selected (or falls back to opening the folder).
pub fn reveal_clip(path: &Path, fallback_dir: &Path) -> Result<()> {
    let arg = HSTRING::from(format!("/select,\"{}\"", path.display()));
    // SAFETY: invokes explorer.exe with `/select,"<local path>"` to highlight the clip.
    let res = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("explorer.exe"),
            &arg,
            None,
            SW_SHOWNORMAL,
        )
    };
    if (res.0 as isize) <= 32 {
        crate::config::open_folder(fallback_dir)?;
    }
    Ok(())
}

/// Deletes `target` ONLY if it is a finalized `.mp4` residing directly inside `allowed_dir`.
pub fn delete_clip_guarded(target: &Path, allowed_dir: &Path) -> Result<()> {
    let canon_dir = fs::canonicalize(allowed_dir).map_err(|e| {
        crate::fail(&format!(
            "Carpeta de clips no accesible '{}': {e}",
            allowed_dir.display()
        ))
    })?;
    let canon_target = fs::canonicalize(target)
        .map_err(|e| crate::fail(&format!("Clip no encontrado '{}': {e}", target.display())))?;
    let parent = canon_target
        .parent()
        .ok_or_else(|| crate::fail("Ruta de clip inválida"))?;
    if parent != canon_dir {
        return Err(crate::fail(
            "Borrado rechazado: el archivo está fuera de la carpeta de clips",
        ));
    }
    let meta = fs::metadata(&canon_target)
        .map_err(|e| crate::fail(&format!("No se pudo inspeccionar el clip: {e}")))?;
    if !meta.is_file() {
        return Err(crate::fail("Borrado rechazado: no es un archivo regular"));
    }
    let name = canon_target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !is_published_mp4(&name) {
        return Err(crate::fail(
            "Borrado rechazado: solo se borran archivos MP4 finalizados",
        ));
    }
    fs::remove_file(&canon_target)
        .map_err(|e| crate::fail(&format!("No se pudo borrar '{name}': {e}")))
}

/// Prints clips in `dir` to stdout without launching any UI.
pub fn print_clips(dir: &Path) -> Result<()> {
    let clips = list_clips(dir)?;
    let total: u64 = clips.iter().map(|c| c.entry.bytes).sum();
    println!(
        "Biblioteca ({}): {}",
        dir.display(),
        format_library_summary(clips.len(), total)
    );
    for (idx, clip) in clips.iter().enumerate() {
        println!(
            "  [{idx:02}] {} ({})",
            clip.entry.name,
            format_bytes(clip.entry.bytes)
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_and_guarded_delete_enforce_directory_and_extension() {
        let stamp = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("clipapp-lib-test-{stamp}"));
        let clips = root.join("clips");
        let outside = root.join("outside.mp4");
        fs::create_dir_all(&clips).unwrap();
        let good = clips.join("clip-1.mp4");
        let partial = clips.join("clip-2.partial.mp4");
        let note = clips.join("notes.txt");
        fs::write(&good, b"mp4data").unwrap();
        fs::write(&partial, b"partial").unwrap();
        fs::write(&note, b"text").unwrap();
        fs::write(&outside, b"outside").unwrap();

        let listed = list_clips(&clips).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].entry.name, "clip-1.mp4");

        // Refuse outside file and non-finalized files.
        assert!(delete_clip_guarded(&outside, &clips).is_err());
        assert!(delete_clip_guarded(&partial, &clips).is_err());
        assert!(delete_clip_guarded(&note, &clips).is_err());
        assert!(outside.exists());
        assert!(partial.exists());

        // Allow finalized clip inside clips dir.
        delete_clip_guarded(&good, &clips).unwrap();
        assert!(!good.exists());

        let _ = fs::remove_dir_all(&root);
    }
}
