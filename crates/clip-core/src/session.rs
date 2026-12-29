//! Platform-independent session state machine, window filtering and
//! opt-in source matching rules.

/// Maximum automatic retries after a recoverable DXGI device loss.
pub const MAX_DEVICE_RESETS: u32 = 3;

/// Returns the backoff delay in milliseconds for a 1-based recovery attempt.
pub fn recovery_backoff_ms(attempt: u32) -> u64 {
    match attempt {
        0 | 1 => 200,
        2 => 500,
        _ => 1000,
    }
}

/// Returns whether another automatic recovery attempt is permitted.
pub fn should_retry_recovery(attempt: u32, max_attempts: u32) -> bool {
    attempt < max_attempts
}

/// High-level lifecycle state of a capture/replay session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    NoSource,
    Active,
    Paused,
    SourceClosed,
    Recovering { attempt: u32, max_attempts: u32 },
    Error,
}

impl SessionState {
    /// Short Spanish status label for console logs, tray tooltips and UI.
    pub fn label(self) -> &'static str {
        match self {
            Self::NoSource => "Sin fuente",
            Self::Active => "Activa",
            Self::Paused => "Pausada",
            Self::SourceClosed => "Fuente cerrada",
            Self::Recovering { .. } => "Recuperando",
            Self::Error => "Error",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Active | Self::Recovering { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionEvent {
    SourceSelected,
    Pause,
    Resume,
    DeviceLost { attempt: u32, max_attempts: u32 },
    DeviceRecovered,
    Closed,
    Fail,
    ClearSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionOutcome {
    Changed(SessionState),
    Ignored(SessionState),
}

/// Pure, deterministic state transition function.
pub fn transition(current: SessionState, event: SessionEvent) -> TransitionOutcome {
    let next = match (current, event) {
        (
            SessionState::NoSource
            | SessionState::SourceClosed
            | SessionState::Error
            | SessionState::Paused
            | SessionState::Active
            | SessionState::Recovering { .. },
            SessionEvent::SourceSelected,
        ) => Some(SessionState::Active),
        (SessionState::Active | SessionState::Recovering { .. }, SessionEvent::Pause) => {
            Some(SessionState::Paused)
        }
        (SessionState::Paused, SessionEvent::Resume) => Some(SessionState::Active),
        (
            SessionState::Active | SessionState::Recovering { .. },
            SessionEvent::DeviceLost {
                attempt,
                max_attempts,
            },
        ) => Some(SessionState::Recovering {
            attempt,
            max_attempts,
        }),
        (SessionState::Recovering { .. }, SessionEvent::DeviceRecovered) => {
            Some(SessionState::Active)
        }
        (
            SessionState::Active | SessionState::Paused | SessionState::Recovering { .. },
            SessionEvent::Closed,
        ) => Some(SessionState::SourceClosed),
        (_, SessionEvent::Fail) => Some(SessionState::Error),
        (
            SessionState::Paused | SessionState::SourceClosed | SessionState::Error,
            SessionEvent::ClearSource,
        ) => Some(SessionState::NoSource),
        _ => None,
    };
    match next {
        Some(state) if state != current => TransitionOutcome::Changed(state),
        Some(state) => TransitionOutcome::Ignored(state),
        None => TransitionOutcome::Ignored(current),
    }
}

/// Minimal platform-independent metadata describing a capturable window.
/// Stores only the executable file name (never full paths).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowCandidate {
    pub id: u64,
    pub title: String,
    pub exe_name: Option<String>,
    pub is_minimized: bool,
}

impl WindowCandidate {
    pub fn matches_hint(&self, hint_lower: &str) -> bool {
        if self.title.to_lowercase().contains(hint_lower) {
            return true;
        }
        if let Some(exe) = &self.exe_name {
            let exe_lower = exe.to_lowercase();
            if exe_lower.contains(hint_lower) {
                return true;
            }
            let stem = exe_lower.strip_suffix(".exe").unwrap_or(&exe_lower);
            if stem == hint_lower {
                return true;
            }
        }
        false
    }
}

/// Result of opt-in window detection. Only `Unique` permits skipping the picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MatchOutcome {
    Unique(WindowCandidate),
    Ambiguous(Vec<WindowCandidate>),
    None,
}

/// Matches an explicit user hint against enumerated windows.
/// Never guesses when zero or multiple candidates match.
pub fn resolve_candidates(candidates: &[WindowCandidate], hint: Option<&str>) -> MatchOutcome {
    let Some(raw) = hint else {
        return MatchOutcome::None;
    };
    let normalized = raw.trim().to_lowercase();
    if normalized.is_empty() {
        return MatchOutcome::None;
    }
    let matches: Vec<WindowCandidate> = candidates
        .iter()
        .filter(|c| c.matches_hint(&normalized))
        .cloned()
        .collect();
    match matches.len() {
        0 => MatchOutcome::None,
        1 => MatchOutcome::Unique(matches.into_iter().next().expect("checked len == 1")),
        _ => MatchOutcome::Ambiguous(matches),
    }
}

/// Filters out invisible, owned, tool, self, empty-title and shell chrome windows.
pub fn is_capturable_window_filter(
    title: &str,
    class_name: &str,
    visible: bool,
    has_owner: bool,
    is_tool_window: bool,
    is_self: bool,
) -> bool {
    if !visible || has_owner || is_tool_window || is_self {
        return false;
    }
    if title.trim().is_empty() {
        return false;
    }
    !matches!(
        class_name,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "ApplicationFrameInputSinkWindow"
            | "EdgeUiInputTopWndClass"
            | "EdgeUiInputWndClass"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(id: u64, title: &str, exe: Option<&str>, minimized: bool) -> WindowCandidate {
        WindowCandidate {
            id,
            title: title.to_owned(),
            exe_name: exe.map(str::to_owned),
            is_minimized: minimized,
        }
    }

    #[test]
    fn lifecycle_transitions_cover_pause_resume_close_and_recovery() {
        let mut s = SessionState::NoSource;
        assert_eq!(s.label(), "Sin fuente");
        assert!(!s.is_active());

        // Cannot resume without a source.
        assert_eq!(
            transition(s, SessionEvent::Resume),
            TransitionOutcome::Ignored(SessionState::NoSource)
        );
        assert_eq!(
            transition(s, SessionEvent::SourceSelected),
            TransitionOutcome::Changed(SessionState::Active)
        );
        s = SessionState::Active;
        assert!(s.is_active());

        assert_eq!(
            transition(s, SessionEvent::Pause),
            TransitionOutcome::Changed(SessionState::Paused)
        );
        s = SessionState::Paused;
        assert!(!s.is_active());

        assert_eq!(
            transition(s, SessionEvent::Resume),
            TransitionOutcome::Changed(SessionState::Active)
        );
        s = SessionState::Active;

        assert_eq!(
            transition(
                s,
                SessionEvent::DeviceLost {
                    attempt: 1,
                    max_attempts: MAX_DEVICE_RESETS
                }
            ),
            TransitionOutcome::Changed(SessionState::Recovering {
                attempt: 1,
                max_attempts: MAX_DEVICE_RESETS
            })
        );
        s = SessionState::Recovering {
            attempt: 1,
            max_attempts: MAX_DEVICE_RESETS,
        };
        assert!(s.is_active());
        assert_eq!(
            transition(s, SessionEvent::DeviceRecovered),
            TransitionOutcome::Changed(SessionState::Active)
        );

        assert_eq!(
            transition(s, SessionEvent::Closed),
            TransitionOutcome::Changed(SessionState::SourceClosed)
        );
        assert_eq!(
            transition(SessionState::SourceClosed, SessionEvent::Resume),
            TransitionOutcome::Ignored(SessionState::SourceClosed)
        );
        assert_eq!(
            transition(SessionState::SourceClosed, SessionEvent::SourceSelected),
            TransitionOutcome::Changed(SessionState::Active)
        );
        assert_eq!(
            transition(SessionState::SourceClosed, SessionEvent::ClearSource),
            TransitionOutcome::Changed(SessionState::NoSource)
        );
        assert_eq!(
            transition(SessionState::Active, SessionEvent::Fail),
            TransitionOutcome::Changed(SessionState::Error)
        );
        assert_eq!(
            transition(SessionState::Error, SessionEvent::SourceSelected),
            TransitionOutcome::Changed(SessionState::Active)
        );
    }

    #[test]
    fn recovery_policy_matches_backoff_schedule() {
        assert!(should_retry_recovery(0, MAX_DEVICE_RESETS));
        assert!(should_retry_recovery(2, MAX_DEVICE_RESETS));
        assert!(!should_retry_recovery(3, MAX_DEVICE_RESETS));
        assert_eq!(recovery_backoff_ms(1), 200);
        assert_eq!(recovery_backoff_ms(2), 500);
        assert_eq!(recovery_backoff_ms(3), 1000);
    }

    #[test]
    fn resolve_requires_explicit_hint_and_refuses_ambiguity() {
        let windows = vec![
            win(1, "Valorant", Some("VALORANT-Win64-Shipping.exe"), false),
            win(2, "Notepad - notas.txt", Some("notepad.exe"), false),
            win(3, "Notepad - tareas.txt", Some("notepad.exe"), true),
        ];

        assert_eq!(resolve_candidates(&windows, None), MatchOutcome::None);
        assert_eq!(
            resolve_candidates(&windows, Some("   ")),
            MatchOutcome::None
        );
        assert_eq!(
            resolve_candidates(&windows, Some("minecraft")),
            MatchOutcome::None
        );

        assert_eq!(
            resolve_candidates(&windows, Some("valorant")),
            MatchOutcome::Unique(windows[0].clone())
        );

        match resolve_candidates(&windows, Some("notepad")) {
            MatchOutcome::Ambiguous(list) => {
                assert_eq!(list.len(), 2);
                assert_eq!(list[0].id, 2);
                assert_eq!(list[1].id, 3);
            }
            other => panic!("expected Ambiguous, got {other:?}"),
        }
    }

    #[test]
    fn window_filter_rejects_non_capturable_chrome() {
        assert!(is_capturable_window_filter(
            "Mi Juego",
            "UnrealWindow",
            true,
            false,
            false,
            false
        ));
        assert!(!is_capturable_window_filter(
            "Mi Juego",
            "UnrealWindow",
            false,
            false,
            false,
            false
        ));
        assert!(!is_capturable_window_filter(
            "",
            "UnrealWindow",
            true,
            false,
            false,
            false
        ));
        assert!(!is_capturable_window_filter(
            "ClipApp",
            "ClipAppDiagnostic",
            true,
            false,
            false,
            true
        ));
        assert!(!is_capturable_window_filter(
            "Overlay",
            "SomeClass",
            true,
            false,
            true,
            false
        ));
        assert!(!is_capturable_window_filter(
            "Popup",
            "SomeClass",
            true,
            true,
            false,
            false
        ));
        assert!(!is_capturable_window_filter(
            "Program Manager",
            "Progman",
            true,
            false,
            false,
            false
        ));
    }
}
