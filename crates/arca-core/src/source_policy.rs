//! Choosing one exact offering for a consequential action.
//!
//! Selection is a policy decision separated from catalog matching and action
//! routing. A candidate is only selected when its exact source-qualified
//! identity is eligible; ambiguity or an unavailable explicit choice stops the
//! flow instead of silently substituting another source.

use crate::package::{PackageRef, ProviderKind, SourceId};

/// A source-qualified offering family, used for priority and overrides.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SourceKey {
    provider: ProviderKind,
    source: SourceId,
}

impl SourceKey {
    pub fn new(provider: ProviderKind, source: SourceId) -> Self {
        Self { provider, source }
    }

    /// The offering family a package belongs to.
    ///
    /// Scoop exposes one bucket per package, but its trust and priority are
    /// configured per manager, so every Scoop bucket maps to the single
    /// `scoop` family. Keeping the bucket in the package identity still lets
    /// diagnostics name the exact bucket.
    pub fn of(package: &PackageRef) -> Self {
        let source = match package.provider {
            ProviderKind::Scoop => SourceId::new("scoop").expect("static scoop family id"),
            _ => package.source.clone(),
        };
        Self::new(package.provider, source)
    }

    pub fn provider(&self) -> ProviderKind {
        self.provider
    }

    pub fn source(&self) -> &SourceId {
        &self.source
    }

    fn matches(&self, package: &PackageRef) -> bool {
        // The manager-level family (`scoop`) and one explicit bucket (`main`)
        // are both valid keys: priority is configured per manager, while a
        // per-app override may deliberately name one bucket.
        *self == Self::of(package)
            || (package.provider == self.provider && package.source == self.source)
    }
}

/// Why no offering could be selected without a user decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChoiceReason {
    /// The action-level choice is not among the eligible offerings.
    ExplicitUnavailable,
    /// The per-app override is not among the eligible offerings.
    OverrideUnavailable,
    /// No candidate belongs to a prioritized, eligible source.
    NoEligibleSource,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection<'a> {
    Selected(&'a PackageRef),
    NeedsChoice { reason: ChoiceReason },
}

/// Selects one offering for a new install.
///
/// Precedence is action-level choice, per-app override, then the global
/// priority order. The first eligible candidate wins in each tier.
pub fn select<'a>(
    candidates: &'a [PackageRef],
    priority: &[SourceKey],
    explicit: Option<&SourceKey>,
    per_app: Option<&SourceKey>,
) -> Selection<'a> {
    if let Some(key) = explicit {
        return candidates
            .iter()
            .find(|package| key.matches(package))
            .map_or(
                Selection::NeedsChoice {
                    reason: ChoiceReason::ExplicitUnavailable,
                },
                Selection::Selected,
            );
    }

    if let Some(key) = per_app {
        return candidates
            .iter()
            .find(|package| key.matches(package))
            .map_or(
                Selection::NeedsChoice {
                    reason: ChoiceReason::OverrideUnavailable,
                },
                Selection::Selected,
            );
    }

    for key in priority {
        if let Some(package) = candidates.iter().find(|package| key.matches(package)) {
            return Selection::Selected(package);
        }
    }

    Selection::NeedsChoice {
        reason: ChoiceReason::NoEligibleSource,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::PackageId;

    fn package(provider: ProviderKind, source: &str, id: &str) -> PackageRef {
        PackageRef::new(
            provider,
            SourceId::new(source).unwrap(),
            PackageId::new(id).unwrap(),
        )
    }

    fn key(provider: ProviderKind, source: &str) -> SourceKey {
        SourceKey::new(provider, SourceId::new(source).unwrap())
    }

    fn factory_priority() -> Vec<SourceKey> {
        vec![
            key(ProviderKind::Winget, "winget"),
            key(ProviderKind::MsStore, "msstore"),
            key(ProviderKind::Scoop, "main"),
        ]
    }

    #[test]
    fn global_priority_picks_the_first_eligible_source() {
        let candidates = vec![
            package(ProviderKind::Scoop, "main", "git"),
            package(ProviderKind::MsStore, "msstore", "9NKSQGP7F2NH"),
            package(ProviderKind::Winget, "winget", "Git.Git"),
        ];
        let Selection::Selected(chosen) = select(&candidates, &factory_priority(), None, None)
        else {
            panic!("expected a selection");
        };
        assert_eq!(chosen.provider, ProviderKind::Winget);
        assert_eq!(chosen.id.as_str(), "Git.Git");
    }

    #[test]
    fn explicit_action_choice_wins_over_priority() {
        let candidates = vec![
            package(ProviderKind::Winget, "winget", "Git.Git"),
            package(ProviderKind::MsStore, "msstore", "9NKSQGP7F2NH"),
        ];
        let wanted = key(ProviderKind::MsStore, "msstore");
        let Selection::Selected(chosen) =
            select(&candidates, &factory_priority(), Some(&wanted), None)
        else {
            panic!("expected a selection");
        };
        assert_eq!(chosen.provider, ProviderKind::MsStore);
    }

    #[test]
    fn per_app_override_wins_over_global_priority() {
        let candidates = vec![
            package(ProviderKind::Winget, "winget", "Git.Git"),
            package(ProviderKind::Scoop, "main", "git"),
        ];
        let wanted = key(ProviderKind::Scoop, "main");
        let Selection::Selected(chosen) =
            select(&candidates, &factory_priority(), None, Some(&wanted))
        else {
            panic!("expected a selection");
        };
        assert_eq!(chosen.provider, ProviderKind::Scoop);
    }

    #[test]
    fn unavailable_explicit_choice_requires_a_decision() {
        let candidates = vec![package(ProviderKind::Winget, "winget", "Git.Git")];
        let wanted = key(ProviderKind::MsStore, "msstore");
        assert_eq!(
            select(&candidates, &factory_priority(), Some(&wanted), None),
            Selection::NeedsChoice {
                reason: ChoiceReason::ExplicitUnavailable
            }
        );
    }

    #[test]
    fn unavailable_override_does_not_silently_fall_back() {
        let candidates = vec![package(ProviderKind::Winget, "winget", "Git.Git")];
        let wanted = key(ProviderKind::Scoop, "main");
        assert_eq!(
            select(&candidates, &factory_priority(), None, Some(&wanted)),
            Selection::NeedsChoice {
                reason: ChoiceReason::OverrideUnavailable
            }
        );
    }

    #[test]
    fn no_prioritized_candidate_needs_a_decision() {
        let candidates = vec![package(ProviderKind::Scoop, "extras", "git")];
        assert_eq!(
            select(&candidates, &factory_priority(), None, None),
            Selection::NeedsChoice {
                reason: ChoiceReason::NoEligibleSource
            }
        );
    }
}
