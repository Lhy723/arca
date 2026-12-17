//! Catalog search execution and list geometry for the shell.
//!
//! Provider calls block on subprocesses, so the shell runs them on the
//! background executor and applies results on the UI thread. This module holds
//! no GPUI state; it only builds requests, runs read-only source queries and
//! translates outcomes. No mutation is ever issued from here.

use std::rc::Rc;

use arca_core::{
    AvailableUpdate, CatalogApp, CatalogDetails, CommunityMappings, IdentityRegistry,
    InstalledInstance, MappingGroup, PackageProvider, PackageRef, ProviderError, ProviderHealth,
    ProviderKind, ProviderResult,
};
use arca_providers::{ScoopInstallation, ScoopProvider, SystemCommandRunner, WingetProvider};
use arca_storage::MappingStore;
use gpui_kit::{Pixels, Size, px, size};

use crate::sources::Source;

/// Fixed row height for catalog results.
pub(crate) const ROW_HEIGHT: f32 = 56.0;

/// Cap on results requested from each source.
const SEARCH_LIMIT: usize = 200;

/// One source's last observed health, for the status line.
#[derive(Debug)]
pub(crate) struct SourceStatus {
    pub(crate) label: &'static str,
    pub(crate) provider: ProviderKind,
    pub(crate) health: ProviderHealth,
}

/// A source that failed while the other sources still answered.
#[derive(Debug, PartialEq)]
pub(crate) struct SourceFailure {
    pub(crate) label: &'static str,
    pub(crate) message: String,
}

/// A completed search, tagged with the query it answered.
#[derive(Debug)]
pub(crate) struct SearchOutcome {
    pub(crate) query: String,
    pub(crate) apps: Vec<CatalogApp>,
    pub(crate) failures: Vec<SourceFailure>,
}

/// A details request tagged with the package it was made for.
#[derive(Debug)]
pub(crate) struct DetailsOutcome {
    pub(crate) result: ProviderResult<CatalogDetails>,
}

/// Loads source-provided details for exactly one offering.
pub(crate) fn details(package: PackageRef) -> DetailsOutcome {
    let result = Source::for_kind(package.provider).and_then(|source| source.details(&package));
    DetailsOutcome { result }
}

/// Installed software observed across every source that can report it.
pub(crate) struct Inventory {
    pub(crate) instances: Vec<InstalledInstance>,
    /// Sources that could not answer; a missing manager is not one of them.
    pub(crate) failures: Vec<SourceFailure>,
}

/// Reads every source that declares an installed-software listing.
pub(crate) fn installed() -> Inventory {
    let mut answers = Vec::new();
    for kind in [
        ProviderKind::Winget,
        ProviderKind::MsStore,
        ProviderKind::Scoop,
    ] {
        if !arca_providers::declared_capabilities(kind).list_installed {
            continue;
        }
        let result = Source::for_kind(kind).and_then(|source| source.installed());
        answers.push((kind, result));
    }
    combine(answers)
}

/// The aggregation seam: no I/O, so the merge rules are testable.
fn combine(answers: Vec<(ProviderKind, ProviderResult<Vec<InstalledInstance>>)>) -> Inventory {
    let mut instances = Vec::new();
    let mut failures = Vec::new();
    for (kind, result) in answers {
        match result {
            Ok(mut rows) => instances.append(&mut rows),
            // A manager that is simply not installed is a normal state the
            // status line already reports; it is not an inventory failure.
            Err(ProviderError::Unavailable { .. }) => {}
            Err(error) => failures.push(SourceFailure {
                label: label_of(kind),
                message: error.to_string(),
            }),
        }
    }
    Inventory {
        instances,
        failures,
    }
}

/// The provider's name as the interface writes it, valid in either language.
pub(crate) fn label_of(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::Winget => "WinGet",
        ProviderKind::MsStore => "Microsoft Store",
        ProviderKind::Scoop => "Scoop",
    }
}

pub(crate) fn item_sizes(count: usize) -> Rc<Vec<Size<Pixels>>> {
    Rc::new(vec![size(px(0.), px(ROW_HEIGHT)); count])
}

/// The identity registry plus the mapping data the settings pane shows.
pub(crate) struct IdentitySetup {
    pub(crate) registry: IdentityRegistry,
    pub(crate) store: Option<MappingStore>,
    pub(crate) bundled: Vec<MappingGroup>,
    pub(crate) local: Vec<MappingGroup>,
    pub(crate) warning: Option<String>,
}

/// Builds the exact-identity registry from the bundled mappings and the user's
/// local overrides.
///
/// Failures are reported rather than hidden: a malformed bundled file or local
/// file leaves the app grouping nothing and surfaces the reason in Settings.
pub(crate) fn identity_setup() -> IdentitySetup {
    let mut setup = IdentitySetup {
        registry: IdentityRegistry::new(arca_core::COMMUNITY_MAPPINGS_VERSION),
        store: MappingStore::default_location(),
        bundled: Vec::new(),
        local: Vec::new(),
        warning: None,
    };

    match CommunityMappings::bundled() {
        Ok(bundled) => match setup.registry.apply_groups(bundled.mappings(), false) {
            Ok(()) => setup.bundled = bundled.mappings().to_vec(),
            Err(error) => {
                setup.registry = IdentityRegistry::new(arca_core::COMMUNITY_MAPPINGS_VERSION);
                setup.warning = Some(format!(
                    "Bundled identity mappings were not applied: {error}"
                ));
            }
        },
        Err(error) => {
            setup.warning = Some(format!(
                "Bundled identity mappings could not be loaded: {error}"
            ));
        }
    }

    if let Some(store) = &setup.store {
        match store.load() {
            Ok(local) if !local.is_empty() => match setup.registry.apply_groups(&local, true) {
                Ok(()) => setup.local = local,
                Err(error) => {
                    setup.warning =
                        Some(format!("Local identity mappings were not applied: {error}"));
                }
            },
            Ok(_) => {}
            Err(error) => {
                setup.warning = Some(format!(
                    "Local identity mappings could not be read: {error}"
                ));
            }
        }
    }
    setup
}

/// Searches every configured read-only source concurrently.
pub(crate) fn search(query: String, registry: &IdentityRegistry) -> SearchOutcome {
    let (community, store, scoop) = std::thread::scope(|scope| {
        let community =
            scope.spawn(|| WingetProvider::new(SystemCommandRunner).search(&query, SEARCH_LIMIT));
        let store = scope
            .spawn(|| WingetProvider::msstore(SystemCommandRunner).search(&query, SEARCH_LIMIT));
        let scoop = scope.spawn(|| {
            ScoopInstallation::discover().map(|installation| {
                ScoopProvider::new(SystemCommandRunner, installation).search(&query, SEARCH_LIMIT)
            })
        });
        (
            join(community, "WinGet"),
            join(store, "Store"),
            join_scoop(scoop),
        )
    });

    let mut apps = Vec::new();
    let mut failures = Vec::new();
    for (label, result) in [("WinGet", community), ("Store", store)] {
        match result {
            Ok(found) => push_unique(&mut apps, found),
            Err(error) => failures.push(SourceFailure {
                label,
                message: error.to_string(),
            }),
        }
    }
    match scoop {
        Some(Ok(found)) => push_unique(&mut apps, found),
        Some(Err(error)) => failures.push(SourceFailure {
            label: "Scoop",
            message: error.to_string(),
        }),
        None => {}
    }

    SearchOutcome {
        query,
        apps: registry.group(apps),
        failures,
    }
}

/// Searches one of WinGet's own tags.
///
/// Only WinGet publishes tags among the configured sources, so this is a
/// single-source query; its failures are reported the way a search's are.
pub(crate) fn search_tag(tag: String, registry: &IdentityRegistry) -> SearchOutcome {
    let result = WingetProvider::new(SystemCommandRunner).search_tag(&tag, SEARCH_LIMIT);
    let (apps, failures) = match result {
        Ok(found) => (found, Vec::new()),
        Err(error) => (
            Vec::new(),
            vec![SourceFailure {
                label: "WinGet",
                message: error.to_string(),
            }],
        ),
    };
    SearchOutcome {
        query: tag,
        apps: registry.group(apps),
        failures,
    }
}

fn push_unique(apps: &mut Vec<CatalogApp>, incoming: Vec<CatalogApp>) {
    for app in incoming {
        if !apps.iter().any(|held| held.refs() == app.refs()) {
            apps.push(app);
        }
    }
}

fn join(
    handle: std::thread::ScopedJoinHandle<'_, ProviderResult<Vec<CatalogApp>>>,
    label: &str,
) -> ProviderResult<Vec<CatalogApp>> {
    handle.join().unwrap_or_else(|_| {
        Err(ProviderError::Unavailable {
            reason: format!("{label} search stopped unexpectedly"),
        })
    })
}

fn join_scoop(
    handle: std::thread::ScopedJoinHandle<'_, Option<ProviderResult<Vec<CatalogApp>>>>,
) -> Option<ProviderResult<Vec<CatalogApp>>> {
    handle.join().unwrap_or_else(|_| {
        Some(Err(ProviderError::Unavailable {
            reason: "Scoop search stopped unexpectedly".to_owned(),
        }))
    })
}

/// Probes each source CLI without touching installed software.
pub(crate) fn probe() -> Vec<SourceStatus> {
    std::thread::scope(|scope| {
        let community = scope.spawn(|| SourceStatus {
            label: "WinGet",
            provider: ProviderKind::Winget,
            health: health_of(WingetProvider::new(SystemCommandRunner)),
        });
        let store = scope.spawn(|| SourceStatus {
            label: "Store",
            provider: ProviderKind::MsStore,
            health: health_of(WingetProvider::msstore(SystemCommandRunner)),
        });
        let scoop = scope.spawn(|| SourceStatus {
            label: "Scoop",
            provider: ProviderKind::Scoop,
            health: match ScoopInstallation::discover() {
                Some(installation) => {
                    health_of(ScoopProvider::new(SystemCommandRunner, installation))
                }
                None => ProviderHealth::Missing {
                    guidance: "Install Scoop to include its bucket packages.".to_owned(),
                },
            },
        });
        vec![
            community.join().unwrap_or_else(|_| {
                broken(ProviderKind::Winget, "WinGet probe stopped unexpectedly")
            }),
            store.join().unwrap_or_else(|_| {
                broken(ProviderKind::MsStore, "Store probe stopped unexpectedly")
            }),
            scoop.join().unwrap_or_else(|_| {
                broken(ProviderKind::Scoop, "Scoop probe stopped unexpectedly")
            }),
        ]
    })
}

/// One source's update check result.
pub(crate) struct SourceUpdates {
    pub(crate) label: &'static str,
    pub(crate) result: ProviderResult<Vec<AvailableUpdate>>,
}

/// The sources that declare update support.
fn update_kinds() -> Vec<ProviderKind> {
    [
        ProviderKind::Winget,
        ProviderKind::MsStore,
        ProviderKind::Scoop,
    ]
    .into_iter()
    .filter(|kind| arca_providers::declared_capabilities(*kind).check_updates)
    .collect()
}

/// Checks every source that declares update support.
pub(crate) fn updates() -> Vec<SourceUpdates> {
    update_kinds()
        .into_iter()
        .map(|kind| SourceUpdates {
            label: label_of(kind),
            result: Source::for_kind(kind).and_then(|source| source.updates()),
        })
        .collect()
}

fn health_of<P: PackageProvider>(provider: P) -> ProviderHealth {
    provider
        .health()
        .unwrap_or_else(|error| ProviderHealth::Broken {
            reason: error.to_string(),
        })
}

fn broken(provider: ProviderKind, reason: &str) -> SourceStatus {
    SourceStatus {
        label: label_of(provider),
        provider,
        health: ProviderHealth::Broken {
            reason: reason.to_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arca_core::{PackageId, PackageRef, ProviderKind, SourceId};

    #[test]
    fn only_sources_that_declare_update_checks_are_asked() {
        assert_eq!(update_kinds(), vec![ProviderKind::Winget]);
    }

    #[test]
    fn row_geometry_matches_the_requested_count() {
        let sizes = item_sizes(3);
        assert_eq!(sizes.len(), 3);
        assert_eq!(sizes[0].height, px(ROW_HEIGHT));
        assert_eq!(sizes[0].width, px(0.));
    }

    #[test]
    fn equal_names_from_distinct_packages_stay_separate() {
        let winget = CatalogApp::new(
            "Git",
            vec![PackageRef::new(
                ProviderKind::Winget,
                SourceId::new("winget").unwrap(),
                PackageId::new("Git.Git").unwrap(),
            )],
        )
        .unwrap();
        let scoop = CatalogApp::new(
            "git",
            vec![PackageRef::new(
                ProviderKind::Scoop,
                SourceId::new("main").unwrap(),
                PackageId::new("git").unwrap(),
            )],
        )
        .unwrap();
        let mut apps = Vec::new();
        push_unique(&mut apps, vec![winget]);
        push_unique(&mut apps, vec![scoop]);
        assert_eq!(apps.len(), 2, "names alone must never merge offerings");
    }

    fn row(kind: ProviderKind, id: &str) -> InstalledInstance {
        InstalledInstance {
            display_name: None,
            package: PackageRef::new(
                kind,
                SourceId::new(match kind {
                    ProviderKind::Winget => "winget",
                    ProviderKind::MsStore => "msstore",
                    ProviderKind::Scoop => "main",
                })
                .unwrap(),
                PackageId::new(id).unwrap(),
            ),
            installed_version: "1.0".to_owned(),
            scope: arca_core::InstallScope::User,
            ownership: arca_core::Ownership::Observed { provider: kind },
        }
    }

    #[test]
    fn inventory_merges_sources_and_reports_only_real_failures() {
        let merged = combine(vec![
            (
                ProviderKind::Winget,
                Ok(vec![row(ProviderKind::Winget, "Git.Git")]),
            ),
            (
                ProviderKind::Scoop,
                Ok(vec![row(ProviderKind::Scoop, "brotli")]),
            ),
            (
                ProviderKind::MsStore,
                Err(ProviderError::Unavailable {
                    reason: "not installed".to_owned(),
                }),
            ),
        ]);
        assert_eq!(merged.instances.len(), 2);
        assert_eq!(merged.instances[1].package.id.as_str(), "brotli");
        assert!(
            merged.failures.is_empty(),
            "a missing manager is a normal state, not an inventory failure"
        );

        let partial = combine(vec![(
            ProviderKind::MsStore,
            Err(ProviderError::InvalidOutput {
                reason: "msstore list failed".to_owned(),
            }),
        )]);
        assert_eq!(partial.failures.len(), 1);
        assert_eq!(partial.failures[0].label, "Microsoft Store");
    }

    #[test]
    fn identical_offerings_are_shown_once() {
        let package = PackageRef::new(
            ProviderKind::Winget,
            SourceId::new("winget").unwrap(),
            PackageId::new("Git.Git").unwrap(),
        );
        let first = CatalogApp::new("Git", vec![package.clone()]).unwrap();
        let second = CatalogApp::new("Git", vec![package]).unwrap();
        let mut apps = Vec::new();
        push_unique(&mut apps, vec![first]);
        push_unique(&mut apps, vec![second]);
        assert_eq!(apps.len(), 1);
    }
}
