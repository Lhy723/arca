//! Opt-in automatic-update policy.
//!
//! Automatic installation is off by default and only an explicit policy can
//! allow it. Evaluation is pure: the scheduler supplies the current local time,
//! the observed instance, the provider-reported available version and the
//! interaction constraints. Nothing here executes a package manager.

use std::collections::BTreeSet;

use crate::package::{InstalledInstance, Ownership, PackageId, PackageRef, ProviderKind, SourceId};

/// One exact managed installation an exclusion applies to.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UpdateTarget {
    pub provider: ProviderKind,
    pub source: SourceId,
    pub id: PackageId,
}

impl UpdateTarget {
    pub fn of(instance: &InstalledInstance) -> Self {
        Self::of_ref(&instance.package)
    }

    /// The target a package reference names, without needing an observation.
    pub fn of_ref(package: &PackageRef) -> Self {
        Self {
            provider: package.provider,
            source: package.source.clone(),
            id: package.id.clone(),
        }
    }

    pub fn matches(&self, instance: &InstalledInstance) -> bool {
        self.provider == instance.package.provider
            && self.source == instance.package.source
            && self.id == instance.package.id
    }
}

/// A local daily maintenance window in minutes after midnight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaintenanceWindow {
    start_minute: u16,
    end_minute: u16,
}

impl MaintenanceWindow {
    pub const DEFAULT: Self = Self {
        start_minute: 3 * 60,
        end_minute: 5 * 60,
    };

    /// Creates a window; an end before the start wraps over midnight.
    pub fn new(start_minute: u16, end_minute: u16) -> Option<Self> {
        (start_minute < 24 * 60 && end_minute < 24 * 60 && start_minute != end_minute).then_some(
            Self {
                start_minute,
                end_minute,
            },
        )
    }

    pub fn start_minute(&self) -> u16 {
        self.start_minute
    }

    pub fn end_minute(&self) -> u16 {
        self.end_minute
    }

    pub fn contains(&self, minute_of_day: u16) -> bool {
        if self.start_minute < self.end_minute {
            (self.start_minute..self.end_minute).contains(&minute_of_day)
        } else {
            minute_of_day >= self.start_minute || minute_of_day < self.end_minute
        }
    }
}

/// Constraints a provider or the machine imposes on an update.
///
/// Facts are unknown unless a caller states them. An unattended pass may only
/// run an update it can prove quiet, so `Default` (nothing known) blocks the
/// update instead of assuming a silent installer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UpdateInteractions {
    /// Set only by a caller that actually knows the interaction facts.
    pub interactions_known: bool,
    pub requires_interaction: bool,
    pub requires_elevation: bool,
    pub new_terms: bool,
    pub app_running: bool,
}

impl UpdateInteractions {
    /// Facts for an update known to need no prompt, elevation, terms or close.
    pub fn silent() -> Self {
        Self {
            interactions_known: true,
            ..Self::default()
        }
    }
}

/// Why an automatic update is not allowed to start now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    /// Automatic installation is not opted in.
    Disabled,
    /// The policy cannot confirm which manager owns the installation.
    UnknownOwnership,
    /// The exact installation is excluded by the user.
    Excluded,
    /// The current local time is outside the maintenance window.
    OutsideWindow,
    /// The provider reports no newer version for this installation.
    NoAvailableUpdate,
    /// The installer would need an interactive answer.
    InteractiveInstaller,
    /// The update would need an elevation prompt.
    ElevationRequired,
    /// The source would present new terms that the user has not accepted.
    NewTerms,
    /// The application must be closed first.
    AppRunning,
    /// Nothing is known about the prompts this update would need.
    InteractionUnknown,
}

impl SkipReason {
    pub fn message(self) -> &'static str {
        match self {
            Self::Disabled => "Automatic installation is off.",
            Self::UnknownOwnership => "Arca cannot verify which manager owns this installation.",
            Self::Excluded => "This app is excluded from automatic updates.",
            Self::OutsideWindow => "Outside the maintenance window.",
            Self::NoAvailableUpdate => "The source reports no update.",
            Self::InteractiveInstaller => "The installer needs an interactive answer.",
            Self::ElevationRequired => "The update needs an elevation prompt.",
            Self::NewTerms => "New source terms need the user's consent.",
            Self::AppRunning => "The app must be closed first.",
            Self::InteractionUnknown => "Arca cannot tell whether this update needs a prompt.",
        }
    }
}

/// Outcome of one policy evaluation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Allowed {
        target: UpdateTarget,
        from: String,
        to: String,
    },
    Skipped {
        target: UpdateTarget,
        reason: SkipReason,
    },
}

impl Decision {
    pub fn is_allowed(&self) -> bool {
        matches!(self, Self::Allowed { .. })
    }

    pub fn skip_reason(&self) -> Option<SkipReason> {
        match self {
            Self::Allowed { .. } => None,
            Self::Skipped { reason, .. } => Some(*reason),
        }
    }
}

/// Persisted, user-owned automatic-update policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdatePolicy {
    automatic_install: bool,
    window: MaintenanceWindow,
    exclusions: BTreeSet<UpdateTarget>,
}

impl Default for UpdatePolicy {
    fn default() -> Self {
        Self {
            automatic_install: false,
            window: MaintenanceWindow::DEFAULT,
            exclusions: BTreeSet::new(),
        }
    }
}

impl UpdatePolicy {
    pub fn automatic_install(&self) -> bool {
        self.automatic_install
    }

    pub fn set_automatic_install(&mut self, enabled: bool) {
        self.automatic_install = enabled;
    }

    pub fn window(&self) -> MaintenanceWindow {
        self.window
    }

    pub fn set_window(&mut self, window: MaintenanceWindow) {
        self.window = window;
    }

    pub fn is_excluded(&self, target: &UpdateTarget) -> bool {
        self.exclusions.contains(target)
    }

    pub fn exclude(&mut self, target: UpdateTarget) -> bool {
        self.exclusions.insert(target)
    }

    pub fn include(&mut self, target: &UpdateTarget) -> bool {
        self.exclusions.remove(target)
    }

    pub fn exclusions(&self) -> impl Iterator<Item = &UpdateTarget> {
        self.exclusions.iter()
    }

    /// Evaluates one observed installation.
    ///
    /// Precedence: disabled policy, unverifiable ownership, exclusion, window,
    /// availability, then interaction constraints. A version string is only
    /// compared for equality: no cross-source ordering is assumed.
    pub fn evaluate(
        &self,
        instance: &InstalledInstance,
        available_version: Option<&str>,
        now_minute_of_day: u16,
        interactions: UpdateInteractions,
    ) -> Decision {
        let target = UpdateTarget::of(instance);
        let skip = |reason| Decision::Skipped {
            target: target.clone(),
            reason,
        };
        if !self.automatic_install {
            return skip(SkipReason::Disabled);
        }
        if !matches!(
            instance.ownership,
            Ownership::Observed { provider } if provider == instance.package.provider
        ) {
            return skip(SkipReason::UnknownOwnership);
        }
        if self.is_excluded(&target) {
            return skip(SkipReason::Excluded);
        }
        if !self.window.contains(now_minute_of_day) {
            return skip(SkipReason::OutsideWindow);
        }
        let Some(available) = available_version else {
            return skip(SkipReason::NoAvailableUpdate);
        };
        if available == instance.installed_version {
            return skip(SkipReason::NoAvailableUpdate);
        }
        if interactions.new_terms {
            return skip(SkipReason::NewTerms);
        }
        if interactions.requires_elevation {
            return skip(SkipReason::ElevationRequired);
        }
        if interactions.requires_interaction {
            return skip(SkipReason::InteractiveInstaller);
        }
        if interactions.app_running {
            return skip(SkipReason::AppRunning);
        }
        if !interactions.interactions_known {
            return skip(SkipReason::InteractionUnknown);
        }
        Decision::Allowed {
            target,
            from: instance.installed_version.clone(),
            to: available.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::{PackageRef, ProviderKind, SourceId};

    fn instance(version: &str) -> InstalledInstance {
        InstalledInstance {
            display_name: None,
            package: PackageRef::new(
                ProviderKind::Winget,
                SourceId::new("winget").unwrap(),
                PackageId::new("Git.Git").unwrap(),
            ),
            installed_version: version.to_owned(),
            scope: crate::package::InstallScope::Unknown,
            ownership: Ownership::Observed {
                provider: ProviderKind::Winget,
            },
        }
    }

    fn opted_in() -> UpdatePolicy {
        let mut policy = UpdatePolicy::default();
        policy.set_automatic_install(true);
        policy
    }

    #[test]
    fn automatic_install_is_off_by_default() {
        let decision =
            UpdatePolicy::default().evaluate(&instance("1.0"), Some("1.1"), 0, Default::default());
        assert_eq!(
            decision,
            Decision::Skipped {
                target: UpdateTarget::of(&instance("1.0")),
                reason: SkipReason::Disabled
            }
        );
    }

    #[test]
    fn default_window_covers_early_morning_only() {
        let window = MaintenanceWindow::DEFAULT;
        assert!(window.contains(3 * 60));
        assert!(!window.contains(2 * 60));
        assert!(!window.contains(5 * 60));
    }

    #[test]
    fn overnight_window_wraps_midnight() {
        let window = MaintenanceWindow::new(23 * 60, 2 * 60).unwrap();
        assert!(window.contains(23 * 60 + 30));
        assert!(window.contains(60));
        assert!(!window.contains(12 * 60));
    }

    #[test]
    fn rejects_degenerate_windows() {
        assert!(MaintenanceWindow::new(0, 0).is_none());
        assert!(MaintenanceWindow::new(24 * 60, 60).is_none());
    }

    #[test]
    fn allowed_only_within_window_and_with_a_different_version() {
        let policy = opted_in();
        let allowed = policy.evaluate(
            &instance("1.0"),
            Some("1.1"),
            4 * 60,
            UpdateInteractions::silent(),
        );
        assert_eq!(
            allowed,
            Decision::Allowed {
                target: UpdateTarget::of(&instance("1.0")),
                from: "1.0".to_owned(),
                to: "1.1".to_owned()
            }
        );
        assert_eq!(
            policy.evaluate(&instance("1.0"), Some("1.1"), 12 * 60, Default::default()),
            Decision::Skipped {
                target: UpdateTarget::of(&instance("1.0")),
                reason: SkipReason::OutsideWindow
            }
        );
        assert_eq!(
            policy.evaluate(&instance("1.0"), Some("1.0"), 4 * 60, Default::default()),
            Decision::Skipped {
                target: UpdateTarget::of(&instance("1.0")),
                reason: SkipReason::NoAvailableUpdate
            }
        );
        assert_eq!(
            policy.evaluate(&instance("1.0"), None, 4 * 60, Default::default()),
            Decision::Skipped {
                target: UpdateTarget::of(&instance("1.0")),
                reason: SkipReason::NoAvailableUpdate
            }
        );
    }

    #[test]
    fn unknown_ownership_blocks_even_opted_in_updates() {
        let mut observed = instance("1.0");
        observed.ownership = Ownership::Unknown;
        assert_eq!(
            opted_in().evaluate(&observed, Some("1.1"), 4 * 60, Default::default()),
            Decision::Skipped {
                target: UpdateTarget::of(&observed),
                reason: SkipReason::UnknownOwnership
            }
        );
    }

    #[test]
    fn exclusion_matches_the_exact_identity_only() {
        let mut policy = opted_in();
        let target = UpdateTarget::of(&instance("1.0"));
        assert!(policy.exclude(target.clone()));
        assert!(!policy.exclude(target.clone()));
        assert_eq!(
            policy.evaluate(&instance("1.0"), Some("1.1"), 4 * 60, Default::default()),
            Decision::Skipped {
                target: target.clone(),
                reason: SkipReason::Excluded
            }
        );
        assert!(policy.include(&target));
        assert!(
            policy
                .evaluate(
                    &instance("1.0"),
                    Some("1.1"),
                    4 * 60,
                    UpdateInteractions::silent()
                )
                .is_allowed()
        );
    }

    #[test]
    fn interaction_constraints_skip_with_reasons() {
        let policy = opted_in();
        let cases = [
            (
                UpdateInteractions {
                    requires_interaction: true,
                    ..UpdateInteractions::silent()
                },
                SkipReason::InteractiveInstaller,
            ),
            (
                UpdateInteractions {
                    requires_elevation: true,
                    ..UpdateInteractions::silent()
                },
                SkipReason::ElevationRequired,
            ),
            (
                UpdateInteractions {
                    new_terms: true,
                    ..UpdateInteractions::silent()
                },
                SkipReason::NewTerms,
            ),
            (
                UpdateInteractions {
                    app_running: true,
                    ..UpdateInteractions::silent()
                },
                SkipReason::AppRunning,
            ),
        ];
        for (interactions, reason) in cases {
            assert_eq!(
                policy.evaluate(&instance("1.0"), Some("1.1"), 4 * 60, interactions),
                Decision::Skipped {
                    target: UpdateTarget::of(&instance("1.0")),
                    reason
                }
            );
        }
    }

    #[test]
    fn unknown_interaction_facts_are_never_assumed_quiet() {
        let policy = opted_in();
        let instance = instance("1.0");
        assert_eq!(
            policy.evaluate(&instance, Some("1.1"), 4 * 60, Default::default()),
            Decision::Skipped {
                target: UpdateTarget::of(&instance),
                reason: SkipReason::InteractionUnknown
            }
        );
        assert!(
            policy
                .evaluate(&instance, Some("1.1"), 4 * 60, UpdateInteractions::silent())
                .is_allowed()
        );
    }

    #[test]
    fn a_package_ref_names_the_same_target_as_an_observation() {
        let observed = instance("1.0");
        assert_eq!(
            UpdateTarget::of(&observed),
            UpdateTarget::of_ref(&observed.package)
        );
        let elsewhere = PackageRef::new(
            ProviderKind::Winget,
            SourceId::new("winget-font").unwrap(),
            observed.package.id.clone(),
        );
        assert_ne!(
            UpdateTarget::of(&observed),
            UpdateTarget::of_ref(&elsewhere)
        );
    }

    #[test]
    fn skip_messages_are_stable() {
        assert_eq!(
            SkipReason::OutsideWindow.message(),
            "Outside the maintenance window."
        );
    }
}
