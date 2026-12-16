//! In-memory fake provider for unit tests and clearly labeled development use.
//!
//! This is not a product provider and never talks to a package manager.

use std::cell::RefCell;

use crate::package::{CatalogApp, CatalogDetails, InstalledInstance, PackageRef, ProviderKind};
use crate::provider::{
    PackageProvider, ProviderCapabilities, ProviderError, ProviderHealth, ProviderResult,
};

#[derive(Debug)]
pub struct FakeProvider {
    kind: ProviderKind,
    capabilities: ProviderCapabilities,
    health: ProviderHealth,
    pub catalog: Vec<CatalogDetails>,
    pub installed: Vec<InstalledInstance>,
    pub search_error: Option<ProviderError>,
    pub installed_error: Option<ProviderError>,
    searches: RefCell<Vec<String>>,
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
            installed: Vec::new(),
            search_error: None,
            installed_error: None,
            searches: RefCell::new(Vec::new()),
        }
    }

    pub fn with_health(mut self, health: ProviderHealth) -> Self {
        self.health = health;
        self
    }

    pub fn with_catalog(mut self, catalog: Vec<CatalogDetails>) -> Self {
        self.catalog = catalog;
        self
    }

    pub fn with_installed(mut self, installed: Vec<InstalledInstance>) -> Self {
        self.installed = installed;
        self
    }

    pub fn searches(&self) -> Vec<String> {
        self.searches.borrow().clone()
    }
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
        Ok(self.installed.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::{InstallScope, Ownership, PackageId, SourceId};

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
        }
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
        let exact = PackageRef::new(
            ProviderKind::Winget,
            SourceId::new("winget").unwrap(),
            PackageId::new("Git.Git").unwrap(),
        );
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
        let package = PackageRef::new(
            ProviderKind::Winget,
            SourceId::new("winget").unwrap(),
            PackageId::new("Git.Git").unwrap(),
        );
        let provider = FakeProvider::new(ProviderKind::Winget).with_installed(vec![
            InstalledInstance {
                package: package.clone(),
                installed_version: "2.55.0.2".to_owned(),
                scope: InstallScope::Machine,
                ownership: Ownership::Observed {
                    provider: ProviderKind::Winget,
                },
            },
            InstalledInstance {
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
}
