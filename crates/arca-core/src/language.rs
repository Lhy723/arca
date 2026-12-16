//! Preferred interface language.
//!
//! The domain only names the approved first-release languages; rendering and
//! translation live in the application layer.

/// An interface language approved for the first release.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    /// English.
    #[default]
    En,
    /// Simplified Chinese.
    ZhCn,
}

impl Language {
    /// The stable code persisted in preferences.
    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::ZhCn => "zh-CN",
        }
    }

    /// Parses a persisted code, rejecting unknown values.
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "en" => Some(Self::En),
            "zh-CN" => Some(Self::ZhCn),
            _ => None,
        }
    }
}

/// Every language the first release ships.
pub const RELEASE_LANGUAGES: [Language; 2] = [Language::En, Language::ZhCn];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip_and_reject_unknown_values() {
        for language in RELEASE_LANGUAGES {
            assert_eq!(Language::from_code(language.code()), Some(language));
        }
        assert_eq!(Language::from_code("zh"), None);
        assert_eq!(Language::from_code(""), None);
    }
}
