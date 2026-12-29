//! Shared platform-independent application definitions.

pub mod audio;
pub mod config;
pub mod hotkey;
pub mod library;
pub mod replay;
pub mod session;
pub mod toast;

pub const APP_NAME: &str = "ClipApp";
pub const DEFAULT_REPLAY_SECONDS: u32 = 30;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_replay_duration_is_30_seconds() {
        assert_eq!(DEFAULT_REPLAY_SECONDS, 30);
    }
}
