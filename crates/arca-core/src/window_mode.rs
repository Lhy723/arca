//! How Arca behaves after its last window closes.

/// The closed-window mode the user selected.
///
/// Exactly one mode is active at a time and the default keeps the application
/// foreground-only: closing the window ends the process. `Scheduler` describes
/// the planned per-user scheduled task; registration is a separate, explicit
/// action and is not performed by simply selecting the mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClosedWindowMode {
    /// Closing the window ends Arca.
    #[default]
    Foreground,
    /// Closing the window hides it to the notification area while Arca stays
    /// available for manual work.
    Tray,
    /// Closing the window ends the visible process; the planned scheduled task
    /// performs maintenance later.
    Scheduler,
}

impl ClosedWindowMode {
    /// Stable identifier used by the preference file.
    pub fn code(self) -> &'static str {
        match self {
            Self::Foreground => "foreground",
            Self::Tray => "tray",
            Self::Scheduler => "scheduler",
        }
    }

    /// Parses a stored identifier, rejecting values this build does not know.
    ///
    /// `interactive` and `scheduled` are accepted as legacy spellings because
    /// earlier preview builds wrote them; a preference file must never become
    /// unreadable because this enum was renamed.
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "foreground" | "interactive" => Some(Self::Foreground),
            "tray" => Some(Self::Tray),
            "scheduler" | "scheduled" => Some(Self::Scheduler),
            _ => None,
        }
    }

    /// Whether selecting this mode needs the notification-area icon.
    pub fn uses_tray(self) -> bool {
        self == Self::Tray
    }
}

#[cfg(test)]
mod tests {
    use super::ClosedWindowMode;
    #[test]
    fn legacy_mode_codes_still_parse() {
        assert_eq!(
            ClosedWindowMode::from_code("interactive"),
            Some(ClosedWindowMode::Foreground)
        );
        assert_eq!(
            ClosedWindowMode::from_code("scheduled"),
            Some(ClosedWindowMode::Scheduler)
        );
        assert_eq!(ClosedWindowMode::from_code("nonsense"), None);
    }

    #[test]
    fn codes_round_trip() {
        for mode in [
            ClosedWindowMode::Foreground,
            ClosedWindowMode::Tray,
            ClosedWindowMode::Scheduler,
        ] {
            assert_eq!(ClosedWindowMode::from_code(mode.code()), Some(mode));
        }
        assert_eq!(ClosedWindowMode::from_code("daemon"), None);
    }

    #[test]
    fn foreground_is_the_default() {
        assert_eq!(ClosedWindowMode::default(), ClosedWindowMode::Foreground);
        assert!(!ClosedWindowMode::default().uses_tray());
        assert!(ClosedWindowMode::Tray.uses_tray());
    }
}
