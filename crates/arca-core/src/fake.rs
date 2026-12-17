//! In-memory fake provider for unit tests and clearly labeled development use.
//!
//! This is not a product provider and never talks to a package manager.

use std::cell::RefCell;
use std::rc::Rc;

use crate::job::OperationKind;
use crate::package::{
    AvailableUpdate, CatalogApp, CatalogDetails, InstallScope, InstalledInstance, Ownership,
    PackageRef, ProviderKind,
};
use crate::provider::{
    PackageProvider, ProviderCapabilities, ProviderError, ProviderHealth, ProviderResult,
};

/// One mutation the fake provider was asked to perform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MutationRecord {
    pub kind: OperationKind,
    pub package: PackageRef,
    pub version: Option<String>,
    /// What the caller consented to install into, so a test can prove the scope
    /// reaches the provider instead of being dropped in the middle.
    pub scope: InstallScope,
}

/// Shared state is behind `Rc` so clones keep recording into the same
/// inventory and mutation log, which is what tests and UI previews expect.
#[derive(Clone, Debug)]
pub struct FakeProvider {
    kind: ProviderKind,
    capabilities: ProviderCapabilities,
    health: ProviderHealth,
    pub catalog: Vec<CatalogDetails>,
    pub search_error: Option<ProviderError>,
    pub installed_error: Option<ProviderError>,
    installed: Rc<RefCell<Vec<InstalledInstance>>>,
    mutations: Rc<RefCell<Vec<MutationRecord>>>,
    updates: Rc<RefCell<Vec<AvailableUpdate>>>,
    mutation_error: Rc<RefCell<Option<ProviderError>>>,
    searches: Rc<RefCell<Vec<String>>>,
}

impl FakeProvider {
    pub fn new(kind: ProviderKind) -> Self {
        Self {
            kind,
            capabilities: ProviderCapabilities::read_only(),
            health: ProviderHealth::Ready {
                version: Some("fake-1.0".to_owned()),
            },
            catalog: Vec::new(),
            search_error: None,
            installed_error: None,
            installed: Rc::new(RefCell::new(Vec::new())),
            mutations: Rc::new(RefCell::new(Vec::new())),
            updates: Rc::new(RefCell::new(Vec::new())),
            mutation_error: Rc::new(RefCell::new(None)),
            searches: Rc::new(RefCell::new(Vec::new())),
        }
    }

    pub fn with_health(mut self, health: ProviderHealth) -> Self {
        self.health = health;
        self
    }

    pub fn with_capabilities(mut self, capabilities: ProviderCapabilities) -> Self {
        self.capabilities = capabilities;
        self
    }

    pub fn with_catalog(mut self, catalog: Vec<CatalogDetails>) -> Self {
        self.catalog = catalog;
        self
    }

    pub fn with_installed(self, installed: Vec<InstalledInstance>) -> Self {
        *self.installed.borrow_mut() = installed;
        self
    }

    pub fn with_updates(self, updates: Vec<AvailableUpdate>) -> Self {
        *self.updates.borrow_mut() = updates;
        self
    }

    /// Makes the next mutation fail with `error` without changing inventory.
    pub fn fail_next_mutation(&self, error: ProviderError) {
        *self.mutation_error.borrow_mut() = Some(error);
    }

    pub fn searches(&self) -> Vec<String> {
        self.searches.borrow().clone()
    }

    pub fn mutations(&self) -> Vec<MutationRecord> {
        self.mutations.borrow().clone()
    }

    fn mutate(
        &self,
        kind: OperationKind,
        package: &PackageRef,
        version: Option<&str>,
        scope: InstallScope,
    ) -> ProviderResult<()> {
        self.mutations.borrow_mut().push(MutationRecord {
            kind,
            package: package.clone(),
            version: version.map(str::to_owned),
            scope,
        });
        if let Some(error) = self.mutation_error.borrow_mut().take() {
            return Err(error);
        }

        let mut installed = self.installed.borrow_mut();
        let position = installed
            .iter()
            .position(|instance| same_package(&instance.package, package));
        match kind {
            OperationKind::Install => {
                let entry = InstalledInstance {
                    display_name: None,
                    package: package.clone(),
                    installed_version: version.unwrap_or("1.0.0").to_owned(),
                    scope: InstallScope::Unknown,
                    ownership: Ownership::Observed {
                        provider: self.kind,
                    },
                };
                match position {
                    Some(index) => installed[index] = entry,
                    None => installed.push(entry),
                }
            }
            OperationKind::Update => {
                let Some(index) = position else {
                    return Err(ProviderError::NotFound);
                };
                installed[index].installed_version = version.unwrap_or("2.0.0").to_owned();
            }
            OperationKind::Uninstall => {
                if let Some(index) = position {
                    installed.remove(index);
                }
            }
        }
        Ok(())
    }
}

fn same_package(candidate: &PackageRef, requested: &PackageRef) -> bool {
    candidate.provider == requested.provider
        && candidate.source == requested.source
        && candidate.id == requested.id
}

impl PackageProvider for FakeProvider {
    fn kind(&self) -> ProviderKind {
        self.kind
    }

    fn capabilities(&self) -> ProviderCapabilities {
        self.capabilities
    }

    fn health(&self) -> ProviderResult<ProviderHealth> {
        Ok(self.health.clone())
    }

    fn search(&self, query: &str, limit: usize) -> ProviderResult<Vec<CatalogApp>> {
        self.searches.borrow_mut().push(query.to_owned());
        if let Some(error) = &self.search_error {
            return Err(error.clone());
        }
        let needle = query.to_lowercase();
        let mut apps = Vec::new();
        for details in &self.catalog {
            if !needle.is_empty()
                && !details.name.to_lowercase().contains(&needle)
                && !details.package.id.as_str().to_lowercase().contains(&needle)
            {
                continue;
            }
            let app = CatalogApp::new(details.name.clone(), vec![details.package.clone()])
                .map_err(|_| ProviderError::InvalidOutput {
                    reason: "fake catalog entry has no package reference".to_owned(),
                })?;
            apps.push(app);
            if apps.len() == limit {
                break;
            }
        }
        Ok(apps)
    }

    fn details(&self, package: &PackageRef) -> ProviderResult<CatalogDetails> {
        self.catalog
            .iter()
            .find(|details| &details.package == package)
            .cloned()
            .ok_or(ProviderError::NotFound)
    }

    fn installed(&self) -> ProviderResult<Vec<InstalledInstance>> {
        if let Some(error) = &self.installed_error {
            return Err(error.clone());
        }
        Ok(self.installed.borrow().clone())
    }

    fn updates(&self) -> ProviderResult<Vec<AvailableUpdate>> {
        Ok(self.updates.borrow().clone())
    }

    fn install(
        &self,
        package: &PackageRef,
        version: Option<&str>,
        scope: InstallScope,
    ) -> ProviderResult<()> {
        self.mutate(OperationKind::Install, package, version, scope)
    }

    fn update(
        &self,
        package: &PackageRef,
        version: Option<&str>,
        scope: InstallScope,
    ) -> ProviderResult<()> {
        self.mutate(OperationKind::Update, package, version, scope)
    }

    fn uninstall(&self, package: &PackageRef, scope: InstallScope) -> ProviderResult<()> {
        self.mutate(OperationKind::Uninstall, package, None, scope)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::{PackageId, SourceId};

    fn details(name: &str, id: &str) -> CatalogDetails {
        CatalogDetails {
            package: PackageRef::new(
                ProviderKind::Winget,
                SourceId::new("winget").unwrap(),
                PackageId::new(id).unwrap(),
            ),
            name: name.to_owned(),
            version: Some("1.0.0".to_owned()),
            publisher: Some("Example".to_owned()),
            description: None,
            homepage: None,
            license: None,
            installer_sha256: None,
            store_product_id: None,
            pricing: None,
            category: None,
            terms_url: None,
        }
    }

    fn git() -> PackageRef {
        PackageRef::new(
            ProviderKind::Winget,
            SourceId::new("winget").unwrap(),
            PackageId::new("Git.Git").unwrap(),
        )
    }

    #[test]
    fn search_matches_names_and_ids_case_insensitively_and_honors_limit() {
        let provider = FakeProvider::new(ProviderKind::Winget).with_catalog(vec![
            details("Git", "Git.Git"),
            details("GitHub CLI", "GitHub.cli"),
            details("7-Zip", "7zip.7zip"),
        ]);

        let apps = provider.search("git", 10).unwrap();
        assert_eq!(apps.len(), 2);
        assert_eq!(provider.search("GIT", 1).unwrap().len(), 1);
        assert_eq!(
            provider.search("7zip", 10).unwrap()[0].display_name(),
            "7-Zip"
        );
        assert_eq!(provider.searches(), vec!["git", "GIT", "7zip"]);
    }

    #[test]
    fn no_results_are_not_a_provider_failure() {
        let provider =
            FakeProvider::new(ProviderKind::Winget).with_catalog(vec![details("Git", "Git.Git")]);
        assert!(provider.search("nothing", 10).unwrap().is_empty());

        let failing =
            FakeProvider::new(ProviderKind::Winget).with_health(ProviderHealth::Missing {
                guidance: "install App Installer".to_owned(),
            });
        assert!(matches!(
            failing.health().unwrap(),
            ProviderHealth::Missing { .. }
        ));

        let broken = FakeProvider {
            search_error: Some(ProviderError::Unavailable {
                reason: "winget.exe missing".to_owned(),
            }),
            ..FakeProvider::new(ProviderKind::Winget)
        };
        assert_eq!(
            broken.search("git", 10).unwrap_err(),
            ProviderError::Unavailable {
                reason: "winget.exe missing".to_owned()
            }
        );
    }

    #[test]
    fn details_require_an_exact_source_qualified_identity() {
        let provider =
            FakeProvider::new(ProviderKind::Winget).with_catalog(vec![details("Git", "Git.Git")]);
        let exact = git();
        assert_eq!(provider.details(&exact).unwrap().name, "Git");

        let wrong_source = PackageRef {
            source: SourceId::new("winget-font").unwrap(),
            ..exact
        };
        assert_eq!(
            provider.details(&wrong_source).unwrap_err(),
            ProviderError::NotFound
        );
    }

    #[test]
    fn installed_reports_observed_instances_and_errors() {
        let package = git();
        let provider = FakeProvider::new(ProviderKind::Winget).with_installed(vec![
            InstalledInstance {
                display_name: None,
                package: package.clone(),
                installed_version: "2.55.0.2".to_owned(),
                scope: InstallScope::Machine,
                ownership: Ownership::Observed {
                    provider: ProviderKind::Winget,
                },
            },
            InstalledInstance {
                display_name: None,
                package: PackageRef {
                    id: PackageId::new("Unknown.App").unwrap(),
                    ..package.clone()
                },
                installed_version: "1.0".to_owned(),
                scope: InstallScope::Unknown,
                ownership: Ownership::Unknown,
            },
        ]);
        let installed = provider.installed().unwrap();
        assert_eq!(installed.len(), 2);
        assert_eq!(installed[1].ownership, Ownership::Unknown);

        let failing = FakeProvider {
            installed_error: Some(ProviderError::Timeout),
            ..FakeProvider::new(ProviderKind::Winget)
        };
        assert_eq!(failing.installed().unwrap_err(), ProviderError::Timeout);
    }

    #[test]
    fn mutations_change_inventory_and_are_recorded() {
        let provider = FakeProvider::new(ProviderKind::Winget);
        let package = git();

        provider
            .install(&package, Some("2.56.1.2"), InstallScope::Unknown)
            .unwrap();
        let installed = provider.installed().unwrap();
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].installed_version, "2.56.1.2");

        provider
            .update(&package, Some("2.57.0"), InstallScope::Unknown)
            .unwrap();
        assert_eq!(provider.installed().unwrap()[0].installed_version, "2.57.0");

        provider.uninstall(&package, InstallScope::Unknown).unwrap();
        assert!(provider.installed().unwrap().is_empty());

        let kinds: Vec<OperationKind> = provider
            .mutations()
            .into_iter()
            .map(|record| record.kind)
            .collect();
        assert_eq!(
            kinds,
            vec![
                OperationKind::Install,
                OperationKind::Update,
                OperationKind::Uninstall
            ]
        );
    }

    #[test]
    fn failed_mutation_leaves_inventory_untouched() {
        let provider = FakeProvider::new(ProviderKind::Winget);
        provider.fail_next_mutation(ProviderError::PermissionDenied {
            reason: "elevation declined".to_owned(),
        });

        assert!(
            provider
                .install(&git(), None, InstallScope::Unknown)
                .is_err()
        );
        assert!(provider.installed().unwrap().is_empty());
        assert_eq!(provider.mutations().len(), 1);
    }
}
