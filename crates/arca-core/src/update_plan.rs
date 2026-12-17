//! Pure planning for a user-triggered update-all-eligible pass.
//!
//! The pass evaluates every observed installation with the stored
//! [`UpdatePolicy`] and reports the selected updates together with every
//! skipped candidate and its [`SkipReason`]. Nothing here executes a package
//! manager. Selected candidates are ordered for serial execution: Arca never
//! runs two mutations at once.
//!
//! `app_name` is the exact source package id until catalog metadata is
//! resolved. `running_apps` entries are matched exactly against that name.

use std::collections::{BTreeMap, BTreeSet};

use crate::package::{AvailableUpdate, InstalledInstance};
use crate::update_policy::{Decision, UpdateInteractions, UpdatePolicy, UpdateTarget};

pub use crate::update_policy::SkipReason;

/// Minutes in one local day; `now_minutes` wraps modulo this value.
const MINUTES_PER_DAY: u32 = 24 * 60;

/// One installation considered by an update-all-eligible pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateCandidate {
    /// Exact source-qualified identity the pass would update.
    pub target: UpdateTarget,
    /// Installed version reported by the observation.
    pub from: String,
    /// Version offered by the source, or empty when no update is reported.
    pub to: String,
    /// Display label available without catalog lookup; the package id.
    pub app_name: String,
}

/// What the plan decided for one candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CandidateOutcome {
    /// The candidate is eligible and appears in [`UpdatePlan::selected`].
    Selected,
    /// The candidate is not eligible; the policy's reason is preserved.
    Skipped(SkipReason),
}

/// Result of planning an update-all-eligible pass.
///
/// `candidates` lists selected candidates first, sorted by app name then exact
/// identity, followed by skipped candidates in the same order. Execution is
/// serial: the caller applies `selected` one mutation at a time. Arca never
/// runs two mutations at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdatePlan {
    /// Every considered candidate with its outcome, in deterministic order.
    pub candidates: Vec<(UpdateCandidate, CandidateOutcome)>,
    /// Eligible candidates in execution order.
    pub selected: Vec<UpdateCandidate>,
}

/// Plans one update-all-eligible pass over the observed installations.
///
/// Every installation in `installed` is evaluated once, keyed by its exact
/// [`UpdateTarget`]. An update in `updates` supplies the offered version only
/// when its exact target matches an observed installation; otherwise the
/// installation is evaluated with no available version and skipped with
/// [`SkipReason::NoAvailableUpdate`]. `now_minutes` is reduced modulo one day.
///
/// No provider can declare whether an update needs a prompt, elevation or new
/// terms, so every candidate is planned with unknown interaction facts and
/// skipped with [`SkipReason::InteractionUnknown`] unless a known fact already
/// applies. Running apps are the one fact this entry point receives: an entry
/// in `running_apps` equal to the candidate's `app_name` sets
/// [`UpdateInteractions::app_running`], which is reported before the unknown
/// state. Callers that can prove an update quiet use [`plan_with_declared`].
pub fn plan(
    policy: &UpdatePolicy,
    installed: &[InstalledInstance],
    updates: &[AvailableUpdate],
    now_minutes: u32,
    running_apps: &[String],
) -> UpdatePlan {
    plan_with_declared(
        policy,
        installed,
        updates,
        now_minutes,
        running_apps,
        &|_| UpdateInteractions::default(),
    )
}

/// Plans with provider-declared interaction facts supplied by `declared`.
///
/// Providers do not currently expose an interaction declaration on the
/// portable port, so [`plan`] passes `UpdateInteractions::default()` (nothing
/// known). Callers that gain such declarations, and tests, use this seam;
/// `running_apps` still augments `app_running` on top of the declared facts.
fn plan_with_declared(
    policy: &UpdatePolicy,
    installed: &[InstalledInstance],
    updates: &[AvailableUpdate],
    now_minutes: u32,
    running_apps: &[String],
    declared: &dyn Fn(&AvailableUpdate) -> UpdateInteractions,
) -> UpdatePlan {
    let minute_of_day = (now_minutes % MINUTES_PER_DAY) as u16;

    let mut installed_by_target: BTreeMap<UpdateTarget, &InstalledInstance> = BTreeMap::new();
    for instance in installed {
        installed_by_target
            .entry(UpdateTarget::of(instance))
            .or_insert(instance);
    }
    let mut updates_by_target: BTreeMap<UpdateTarget, &AvailableUpdate> = BTreeMap::new();
    for update in updates {
        updates_by_target
            .entry(UpdateTarget::of(&update.instance))
            .or_insert(update);
    }

    let mut selected_entries: Vec<(UpdateCandidate, CandidateOutcome)> = Vec::new();
    let mut skipped_entries: Vec<(UpdateCandidate, CandidateOutcome)> = Vec::new();

    for (target, instance) in installed_by_target {
        let update = updates_by_target.get(&target).copied();
        let app_name = instance.package.id.as_str().to_owned();
        let mut interactions = update.map(declared).unwrap_or_default();
        interactions.app_running |= running_apps.iter().any(|running| running == &app_name);

        let decision = policy.evaluate(
            instance,
            update.map(|update| update.available_version.as_str()),
            minute_of_day,
            interactions,
        );
        let (outcome, to) = match decision {
            Decision::Allowed { to, .. } => (CandidateOutcome::Selected, to),
            Decision::Skipped { reason, .. } => (
                CandidateOutcome::Skipped(reason),
                update
                    .map(|update| update.available_version.clone())
                    .unwrap_or_default(),
            ),
        };
        let candidate = UpdateCandidate {
            target,
            from: instance.installed_version.clone(),
            to,
            app_name,
        };
        let entry = (candidate, outcome);
        if matches!(entry.1, CandidateOutcome::Selected) {
            selected_entries.push(entry);
        } else {
            skipped_entries.push(entry);
        }
    }

    selected_entries.sort_by(|left, right| sort_key(&left.0).cmp(&sort_key(&right.0)));
    skipped_entries.sort_by(|left, right| sort_key(&left.0).cmp(&sort_key(&right.0)));

    let selected = selected_entries
        .iter()
        .map(|(candidate, _)| candidate.clone())
        .collect();
    let mut candidates = selected_entries;
    candidates.extend(skipped_entries);
    UpdatePlan {
        candidates,
        selected,
    }
}

fn sort_key(candidate: &UpdateCandidate) -> (&str, &UpdateTarget) {
    (candidate.app_name.as_str(), &candidate.target)
}

/// Lists installed updates whose provider declares an interaction.
///
/// Only updates whose exact [`UpdateTarget`] is present in `installed` are
/// considered, so stale update listings are ignored. An interaction is
/// declared when any [`UpdateInteractions`] flag is set; the returned targets
/// are sorted by exact identity.
///
/// The portable provider port currently exposes no interaction declaration, so
/// this entry point uses default (quiet) facts and returns no targets.
pub fn interactive_required(
    installed: &[InstalledInstance],
    updates: &[AvailableUpdate],
) -> Vec<UpdateTarget> {
    interactive_required_declared(installed, updates, &|_| UpdateInteractions::default())
}

fn interactive_required_declared(
    installed: &[InstalledInstance],
    updates: &[AvailableUpdate],
    declared: &dyn Fn(&AvailableUpdate) -> UpdateInteractions,
) -> Vec<UpdateTarget> {
    let observed: BTreeSet<UpdateTarget> = installed.iter().map(UpdateTarget::of).collect();
    let mut required: BTreeSet<UpdateTarget> = BTreeSet::new();
    for update in updates {
        let target = UpdateTarget::of(&update.instance);
        if observed.contains(&target) && declares_interaction(declared(update)) {
            required.insert(target);
        }
    }
    required.into_iter().collect()
}

fn declares_interaction(interactions: UpdateInteractions) -> bool {
    interactions.requires_interaction
        || interactions.requires_elevation
        || interactions.new_terms
        || interactions.app_running
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MaintenanceWindow;
    use crate::package::{InstallScope, Ownership, PackageId, PackageRef, ProviderKind, SourceId};

    const IN_WINDOW: u32 = 4 * 60;
    const OUTSIDE_WINDOW: u32 = 12 * 60;

    fn instance(
        provider: ProviderKind,
        source: &str,
        id: &str,
        version: &str,
    ) -> InstalledInstance {
        InstalledInstance {
            display_name: None,
            package: PackageRef::new(
                provider,
                SourceId::new(source).unwrap(),
                PackageId::new(id).unwrap(),
            ),
            installed_version: version.to_owned(),
            scope: InstallScope::User,
            ownership: Ownership::Observed { provider },
        }
    }

    fn reported(instance: InstalledInstance, available: &str) -> AvailableUpdate {
        AvailableUpdate {
            instance,
            available_version: available.to_owned(),
        }
    }

    fn policy_enabled() -> UpdatePolicy {
        let mut policy = UpdatePolicy::default();
        policy.set_automatic_install(true);
        policy
    }

    fn outcome_for(planned: &UpdatePlan, id: &str) -> CandidateOutcome {
        planned
            .candidates
            .iter()
            .find(|(candidate, _)| candidate.app_name == id)
            .map(|(_, outcome)| outcome.clone())
            .unwrap()
    }

    /// Plans with interaction facts known to be quiet, so tests exercise the
    /// policy rather than the unknown-interaction guard.
    fn planned(
        policy: &UpdatePolicy,
        installed: &[InstalledInstance],
        updates: &[AvailableUpdate],
        now_minutes: u32,
        running_apps: &[String],
    ) -> UpdatePlan {
        plan_with_declared(
            policy,
            installed,
            updates,
            now_minutes,
            running_apps,
            &|_| UpdateInteractions::silent(),
        )
    }

    #[test]
    fn unknown_interactions_skip_every_candidate() {
        let git = instance(ProviderKind::Winget, "winget", "Git.Git", "1.0");
        let updates = vec![reported(git.clone(), "1.1")];
        let planned = plan(&policy_enabled(), &[git], &updates, IN_WINDOW, &[]);
        assert!(planned.selected.is_empty());
        assert_eq!(
            outcome_for(&planned, "Git.Git"),
            CandidateOutcome::Skipped(SkipReason::InteractionUnknown)
        );
    }

    #[test]
    fn disabled_policy_selects_nothing() {
        let git = instance(ProviderKind::Winget, "winget", "Git.Git", "1.0");
        let updates = vec![reported(git.clone(), "1.1")];
        let planned = planned(&UpdatePolicy::default(), &[git], &updates, IN_WINDOW, &[]);
        assert!(planned.selected.is_empty());
        assert_eq!(planned.candidates.len(), 1);
        assert_eq!(
            planned.candidates[0].0,
            UpdateCandidate {
                target: UpdateTarget::of(&instance(
                    ProviderKind::Winget,
                    "winget",
                    "Git.Git",
                    "1.0"
                )),
                from: "1.0".to_owned(),
                to: "1.1".to_owned(),
                app_name: "Git.Git".to_owned(),
            }
        );
        assert_eq!(
            planned.candidates[0].1,
            CandidateOutcome::Skipped(SkipReason::Disabled)
        );
    }

    #[test]
    fn exclusions_match_the_exact_identity_only() {
        let winget_git = instance(ProviderKind::Winget, "winget", "Git.Git", "1.0");
        let scoop_git = instance(ProviderKind::Scoop, "main", "Git.Git", "1.0");
        let updates = vec![
            reported(winget_git.clone(), "1.1"),
            reported(scoop_git.clone(), "1.1"),
        ];
        let mut policy = policy_enabled();
        assert!(policy.exclude(UpdateTarget::of(&winget_git)));
        let planned = planned(&policy, &[winget_git, scoop_git], &updates, IN_WINDOW, &[]);
        assert_eq!(planned.selected.len(), 1);
        assert_eq!(planned.selected[0].target.provider, ProviderKind::Scoop);
        assert_eq!(planned.candidates[0].1, CandidateOutcome::Selected);
        assert_eq!(
            planned.candidates[1],
            (
                UpdateCandidate {
                    target: UpdateTarget::of(&instance(
                        ProviderKind::Winget,
                        "winget",
                        "Git.Git",
                        "1.0"
                    )),
                    from: "1.0".to_owned(),
                    to: "1.1".to_owned(),
                    app_name: "Git.Git".to_owned(),
                },
                CandidateOutcome::Skipped(SkipReason::Excluded)
            )
        );
    }

    #[test]
    fn outside_window_skips_every_candidate() {
        let git = instance(ProviderKind::Winget, "winget", "Git.Git", "1.0");
        let updates = vec![reported(git.clone(), "1.1")];
        let planned = planned(&policy_enabled(), &[git], &updates, OUTSIDE_WINDOW, &[]);
        assert!(planned.selected.is_empty());
        assert_eq!(
            outcome_for(&planned, "Git.Git"),
            CandidateOutcome::Skipped(SkipReason::OutsideWindow)
        );
    }

    #[test]
    fn missing_or_equal_update_reports_no_available_update() {
        let missing = instance(ProviderKind::Winget, "winget", "A.App", "1.0");
        let current = instance(ProviderKind::Winget, "winget", "B.App", "1.0");
        let updates = vec![reported(current.clone(), "1.0")];
        let planned = planned(
            &policy_enabled(),
            &[missing, current],
            &updates,
            IN_WINDOW,
            &[],
        );
        assert!(planned.selected.is_empty());
        assert_eq!(planned.candidates.len(), 2);
        assert_eq!(
            outcome_for(&planned, "A.App"),
            CandidateOutcome::Skipped(SkipReason::NoAvailableUpdate)
        );
        assert_eq!(
            outcome_for(&planned, "B.App"),
            CandidateOutcome::Skipped(SkipReason::NoAvailableUpdate)
        );
        assert_eq!(planned.candidates[0].0.to, "");
        assert_eq!(planned.candidates[1].0.to, "1.0");
    }

    #[test]
    fn unknown_ownership_is_skipped() {
        let mut git = instance(ProviderKind::Winget, "winget", "Git.Git", "1.0");
        git.ownership = Ownership::Unknown;
        let updates = vec![reported(git.clone(), "1.1")];
        let planned = planned(&policy_enabled(), &[git], &updates, IN_WINDOW, &[]);
        assert!(planned.selected.is_empty());
        assert_eq!(
            outcome_for(&planned, "Git.Git"),
            CandidateOutcome::Skipped(SkipReason::UnknownOwnership)
        );
    }

    #[test]
    fn new_terms_are_skipped() {
        let git = instance(ProviderKind::Winget, "winget", "Git.Git", "1.0");
        let updates = vec![reported(git.clone(), "1.1")];
        let planned =
            plan_with_declared(&policy_enabled(), &[git], &updates, IN_WINDOW, &[], &|_| {
                UpdateInteractions {
                    new_terms: true,
                    ..UpdateInteractions::default()
                }
            });
        assert!(planned.selected.is_empty());
        assert_eq!(
            outcome_for(&planned, "Git.Git"),
            CandidateOutcome::Skipped(SkipReason::NewTerms)
        );
    }

    #[test]
    fn elevation_is_skipped() {
        let git = instance(ProviderKind::Winget, "winget", "Git.Git", "1.0");
        let updates = vec![reported(git.clone(), "1.1")];
        let planned =
            plan_with_declared(&policy_enabled(), &[git], &updates, IN_WINDOW, &[], &|_| {
                UpdateInteractions {
                    requires_elevation: true,
                    ..UpdateInteractions::default()
                }
            });
        assert!(planned.selected.is_empty());
        assert_eq!(
            outcome_for(&planned, "Git.Git"),
            CandidateOutcome::Skipped(SkipReason::ElevationRequired)
        );
    }

    #[test]
    fn interactive_installer_is_skipped() {
        let git = instance(ProviderKind::Winget, "winget", "Git.Git", "1.0");
        let updates = vec![reported(git.clone(), "1.1")];
        let planned =
            plan_with_declared(&policy_enabled(), &[git], &updates, IN_WINDOW, &[], &|_| {
                UpdateInteractions {
                    requires_interaction: true,
                    ..UpdateInteractions::default()
                }
            });
        assert!(planned.selected.is_empty());
        assert_eq!(
            outcome_for(&planned, "Git.Git"),
            CandidateOutcome::Skipped(SkipReason::InteractiveInstaller)
        );
    }

    #[test]
    fn running_app_is_skipped() {
        let git = instance(ProviderKind::Winget, "winget", "Git.Git", "1.0");
        let zip = instance(ProviderKind::Winget, "winget", "7zip.7zip", "1.0");
        let updates = vec![reported(git.clone(), "1.1"), reported(zip.clone(), "1.1")];
        let running = vec!["Git.Git".to_owned()];
        let planned = planned(
            &policy_enabled(),
            &[git, zip],
            &updates,
            IN_WINDOW,
            &running,
        );
        assert_eq!(planned.selected.len(), 1);
        assert_eq!(planned.selected[0].app_name, "7zip.7zip");
        assert_eq!(
            outcome_for(&planned, "Git.Git"),
            CandidateOutcome::Skipped(SkipReason::AppRunning)
        );
    }

    #[test]
    fn declared_interactions_are_reported_for_observed_updates() {
        let interactive = instance(ProviderKind::Winget, "winget", "A.App", "1.0");
        let elevated = instance(ProviderKind::Winget, "winget", "B.App", "1.0");
        let quiet = instance(ProviderKind::Winget, "winget", "C.App", "1.0");
        let stale = instance(ProviderKind::Winget, "winget", "D.App", "1.0");
        let updates = vec![
            reported(elevated.clone(), "1.1"),
            reported(quiet.clone(), "1.1"),
            reported(stale.clone(), "1.1"),
            reported(interactive.clone(), "1.1"),
        ];
        let targets = interactive_required_declared(
            &[interactive.clone(), elevated.clone(), quiet.clone()],
            &updates,
            &|update| match update.instance.package.id.as_str() {
                "A.App" => UpdateInteractions {
                    requires_interaction: true,
                    ..UpdateInteractions::default()
                },
                "B.App" => UpdateInteractions {
                    requires_elevation: true,
                    ..UpdateInteractions::default()
                },
                _ => UpdateInteractions::default(),
            },
        );
        assert_eq!(
            targets,
            vec![UpdateTarget::of(&interactive), UpdateTarget::of(&elevated),]
        );
        assert!(
            interactive_required(&[interactive, elevated, quiet], &updates).is_empty(),
            "no provider declaration currently marks any update interactive"
        );
    }

    #[test]
    fn candidates_are_ordered_deterministically() {
        let a = instance(ProviderKind::Winget, "winget", "A.App", "1.0");
        let b_winget = instance(ProviderKind::Winget, "winget", "B.App", "1.0");
        let b_scoop = instance(ProviderKind::Scoop, "main", "B.App", "1.0");
        let m = instance(ProviderKind::Winget, "winget", "M.App", "1.0");
        let z = instance(ProviderKind::Winget, "winget", "Z.App", "1.0");
        let installed = vec![
            z.clone(),
            b_scoop.clone(),
            m.clone(),
            a.clone(),
            b_winget.clone(),
        ];
        let updates = vec![
            reported(m.clone(), "1.1"),
            reported(z.clone(), "1.1"),
            reported(b_winget.clone(), "1.1"),
            reported(a.clone(), "1.1"),
            reported(b_scoop.clone(), "1.1"),
        ];
        let mut policy = policy_enabled();
        assert!(policy.exclude(UpdateTarget::of(&z)));
        let running = vec!["M.App".to_owned()];
        let first = planned(&policy, &installed, &updates, IN_WINDOW, &running);

        let names: Vec<&str> = first
            .candidates
            .iter()
            .map(|(candidate, _)| candidate.app_name.as_str())
            .collect();
        assert_eq!(names, vec!["A.App", "B.App", "B.App", "M.App", "Z.App"]);
        let selected: Vec<UpdateCandidate> = first
            .candidates
            .iter()
            .take_while(|(_, outcome)| matches!(outcome, CandidateOutcome::Selected))
            .map(|(candidate, _)| candidate.clone())
            .collect();
        assert_eq!(first.selected, selected);
        assert_eq!(first.selected.len(), 3);
        assert_eq!(first.candidates[1].0.target.provider, ProviderKind::Winget);
        assert_eq!(first.candidates[2].0.target.provider, ProviderKind::Scoop);
        assert_eq!(
            outcome_for(&first, "M.App"),
            CandidateOutcome::Skipped(SkipReason::AppRunning)
        );
        assert_eq!(
            outcome_for(&first, "Z.App"),
            CandidateOutcome::Skipped(SkipReason::Excluded)
        );

        let mut reversed_installed = installed;
        reversed_installed.reverse();
        let mut reversed_updates = updates;
        reversed_updates.reverse();
        let reordered = planned(
            &policy,
            &reversed_installed,
            &reversed_updates,
            IN_WINDOW,
            &running,
        );
        assert_eq!(reordered, first);
    }

    #[test]
    fn minutes_past_one_day_wrap_into_the_window() {
        let git = instance(ProviderKind::Winget, "winget", "Git.Git", "1.0");
        let updates = vec![reported(git.clone(), "1.1")];
        let mut policy = policy_enabled();
        policy.set_window(MaintenanceWindow::new(23 * 60, 60).expect("valid window"));

        // 24h + 30min is 00:30 of the next day, inside 23:00-01:00.
        let wrapped = planned(
            &policy,
            std::slice::from_ref(&git),
            &updates,
            24 * 60 + 30,
            &[],
        );
        assert_eq!(wrapped.selected.len(), 1);

        let daytime = planned(&policy, std::slice::from_ref(&git), &updates, 13 * 60, &[]);
        assert!(daytime.selected.is_empty());
        assert_eq!(
            outcome_for(&daytime, "Git.Git"),
            CandidateOutcome::Skipped(SkipReason::OutsideWindow)
        );
    }

    #[test]
    fn one_target_plans_once_even_with_duplicate_observations() {
        let git = instance(ProviderKind::Winget, "winget", "Git.Git", "1.0");
        let updates = vec![reported(git.clone(), "1.1")];
        let planned = planned(
            &policy_enabled(),
            &[git.clone(), git],
            &updates,
            IN_WINDOW,
            &[],
        );
        assert_eq!(planned.candidates.len(), 1);
        assert_eq!(planned.selected.len(), 1);
    }

    #[test]
    fn declared_interactions_keep_their_precedence_order() {
        let git = instance(ProviderKind::Winget, "winget", "Git.Git", "1.0");
        let updates = vec![reported(git.clone(), "1.1")];
        let planned = plan_with_declared(
            &policy_enabled(),
            std::slice::from_ref(&git),
            &updates,
            IN_WINDOW,
            &[],
            &|_| UpdateInteractions {
                interactions_known: true,
                new_terms: true,
                requires_elevation: true,
                requires_interaction: true,
                app_running: true,
            },
        );
        assert_eq!(
            outcome_for(&planned, "Git.Git"),
            CandidateOutcome::Skipped(SkipReason::NewTerms)
        );

        let elevation_only = plan_with_declared(
            &policy_enabled(),
            std::slice::from_ref(&git),
            &updates,
            IN_WINDOW,
            &[],
            &|_| UpdateInteractions {
                requires_elevation: true,
                app_running: true,
                ..UpdateInteractions::default()
            },
        );
        assert_eq!(
            outcome_for(&elevation_only, "Git.Git"),
            CandidateOutcome::Skipped(SkipReason::ElevationRequired)
        );
    }

    #[test]
    fn empty_inputs_produce_an_empty_plan() {
        let planned = planned(&policy_enabled(), &[], &[], IN_WINDOW, &[]);
        assert_eq!(
            planned,
            UpdatePlan {
                candidates: Vec::new(),
                selected: Vec::new(),
            }
        );
        assert!(interactive_required(&[], &[]).is_empty());
    }
}
