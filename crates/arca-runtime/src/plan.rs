//! Pure planning for unattended maintenance: which observed updates a policy allows.

use arca_core::{AvailableUpdate, Decision, InstalledInstance, UpdateInteractions, UpdatePolicy};

/// One observed update together with the policy decision for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedUpdate {
    pub update: AvailableUpdate,
    pub decision: Decision,
}

impl PlannedUpdate {
    pub fn is_allowed(&self) -> bool {
        self.decision.is_allowed()
    }
}

/// Evaluates every reported update against `policy` at `minute_of_day`.
///
/// Interaction facts come from the caller: this function never assumes an
/// installer is silent. Order is preserved so the audit log follows the source
/// listing.
pub fn plan(
    updates: &[AvailableUpdate],
    policy: &UpdatePolicy,
    minute_of_day: u16,
    interactions: &dyn Fn(&InstalledInstance) -> UpdateInteractions,
) -> Vec<PlannedUpdate> {
    updates
        .iter()
        .map(|update| PlannedUpdate {
            update: update.clone(),
            decision: policy.evaluate(
                &update.instance,
                Some(&update.available_version),
                minute_of_day,
                interactions(&update.instance),
            ),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use arca_core::{
        InstallScope, InstalledInstance, Ownership, PackageId, PackageRef, ProviderKind, SourceId,
        UpdateTarget,
    };

    fn instance(id: &str) -> InstalledInstance {
        InstalledInstance {
            display_name: None,
            package: PackageRef::new(
                ProviderKind::Winget,
                SourceId::new("winget").unwrap(),
                PackageId::new(id).unwrap(),
            ),
            installed_version: "1.0.0".to_owned(),
            scope: InstallScope::User,
            ownership: Ownership::Observed {
                provider: ProviderKind::Winget,
            },
        }
    }

    fn updates() -> Vec<AvailableUpdate> {
        vec![
            AvailableUpdate {
                instance: instance("Git.Git"),
                available_version: "2.0.0".to_owned(),
            },
            AvailableUpdate {
                instance: instance("7zip.7zip"),
                available_version: "2.0.0".to_owned(),
            },
        ]
    }

    fn quiet(_: &InstalledInstance) -> UpdateInteractions {
        UpdateInteractions::silent()
    }

    #[test]
    fn unknown_interaction_facts_are_skipped() {
        let mut policy = UpdatePolicy::default();
        policy.set_automatic_install(true);
        let planned = plan(&updates(), &policy, 200, &|_: &InstalledInstance| {
            UpdateInteractions::default()
        });
        assert!(planned.iter().all(|entry| !entry.is_allowed()));
        assert_eq!(
            planned[0].decision.skip_reason(),
            Some(arca_core::SkipReason::InteractionUnknown)
        );
    }

    #[test]
    fn disabled_policy_allows_nothing() {
        let planned = plan(&updates(), &UpdatePolicy::default(), 200, &quiet);
        assert!(planned.iter().all(|entry| !entry.is_allowed()));
    }

    #[test]
    fn exclusions_are_applied_per_exact_package() {
        let mut policy = UpdatePolicy::default();
        policy.set_automatic_install(true);
        let target = UpdateTarget::of(&instance("7zip.7zip"));
        policy.exclude(target);
        let planned = plan(&updates(), &policy, 200, &quiet);
        assert!(planned[0].is_allowed());
        assert!(!planned[1].is_allowed());
    }

    #[test]
    fn interactive_installers_are_skipped() {
        let mut policy = UpdatePolicy::default();
        policy.set_automatic_install(true);
        let planned = plan(&updates(), &policy, 200, &|_: &InstalledInstance| {
            UpdateInteractions {
                requires_interaction: true,
                ..UpdateInteractions::silent()
            }
        });
        assert!(planned.iter().all(|entry| !entry.is_allowed()));
    }
}
