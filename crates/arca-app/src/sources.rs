//! Builds the concrete provider for a source-qualified offering.
//!
//! The shell never guesses a provider: it uses the candidate's provider kind
//! and fails honestly when that manager is missing (Scoop without a local
//! installation) instead of substituting another source.

use arca_core::{
    CatalogApp, CatalogDetails, InstallScope, InstalledInstance, PackageProvider, PackageRef,
    ProviderCapabilities, ProviderError, ProviderHealth, ProviderKind, ProviderResult,
};
use arca_providers::{ScoopInstallation, ScoopProvider, SystemCommandRunner, WingetProvider};

/// One concrete source adapter, dispatched by provider kind.
pub(crate) enum Source {
    Winget(WingetProvider<SystemCommandRunner>),
    Store(WingetProvider<SystemCommandRunner>),
    Scoop(ScoopProvider<SystemCommandRunner>),
}

impl Source {
    pub(crate) fn for_kind(kind: ProviderKind) -> Result<Self, ProviderError> {
        match kind {
            ProviderKind::Winget => Ok(Self::Winget(WingetProvider::new(SystemCommandRunner))),
            ProviderKind::MsStore => Ok(Self::Store(WingetProvider::msstore(SystemCommandRunner))),
            ProviderKind::Scoop => {
                let installation =
                    ScoopInstallation::discover().ok_or_else(|| ProviderError::Unavailable {
                        reason: "Scoop is not installed for this user".to_owned(),
                    })?;
                Ok(Self::Scoop(ScoopProvider::new(
                    SystemCommandRunner,
                    installation,
                )))
            }
        }
    }

    pub(crate) fn capabilities_for(kind: ProviderKind) -> ProviderCapabilities {
        match Self::for_kind(kind) {
            Ok(source) => source.capabilities(),
            Err(_) => ProviderCapabilities::read_only(),
        }
    }
}

impl PackageProvider for Source {
    fn kind(&self) -> ProviderKind {
        match self {
            Self::Winget(provider) => provider.kind(),
            Self::Store(provider) => provider.kind(),
            Self::Scoop(provider) => provider.kind(),
        }
    }

    fn capabilities(&self) -> ProviderCapabilities {
        match self {
            Self::Winget(provider) => provider.capabilities(),
            Self::Store(provider) => provider.capabilities(),
            Self::Scoop(provider) => provider.capabilities(),
        }
    }

    fn health(&self) -> ProviderResult<ProviderHealth> {
        match self {
            Self::Winget(provider) => provider.health(),
            Self::Store(provider) => provider.health(),
            Self::Scoop(provider) => provider.health(),
        }
    }

    fn search(&self, query: &str, limit: usize) -> ProviderResult<Vec<CatalogApp>> {
        match self {
            Self::Winget(provider) => provider.search(query, limit),
            Self::Store(provider) => provider.search(query, limit),
            Self::Scoop(provider) => provider.search(query, limit),
        }
    }

    fn details(&self, package: &PackageRef) -> ProviderResult<CatalogDetails> {
        match self {
            Self::Winget(provider) => provider.details(package),
            Self::Store(provider) => provider.details(package),
            Self::Scoop(provider) => provider.details(package),
        }
    }

    fn updates(&self) -> ProviderResult<Vec<arca_core::AvailableUpdate>> {
        match self {
            Self::Winget(provider) => provider.updates(),
            Self::Store(provider) => provider.updates(),
            Self::Scoop(provider) => provider.updates(),
        }
    }

    fn installed(&self) -> ProviderResult<Vec<InstalledInstance>> {
        match self {
            Self::Winget(provider) => provider.installed(),
            Self::Store(provider) => provider.installed(),
            Self::Scoop(provider) => provider.installed(),
        }
    }

    fn install(
        &self,
        package: &PackageRef,
        version: Option<&str>,
        scope: InstallScope,
    ) -> ProviderResult<()> {
        match self {
            Self::Winget(provider) => provider.install(package, version, scope),
            Self::Store(provider) => provider.install(package, version, scope),
            Self::Scoop(provider) => provider.install(package, version, scope),
        }
    }

    fn update(
        &self,
        package: &PackageRef,
        version: Option<&str>,
        scope: InstallScope,
    ) -> ProviderResult<()> {
        match self {
            Self::Winget(provider) => provider.update(package, version, scope),
            Self::Store(provider) => provider.update(package, version, scope),
            Self::Scoop(provider) => provider.update(package, version, scope),
        }
    }

    fn uninstall(&self, package: &PackageRef, scope: InstallScope) -> ProviderResult<()> {
        match self {
            Self::Winget(provider) => provider.uninstall(package, scope),
            Self::Store(provider) => provider.uninstall(package, scope),
            Self::Scoop(provider) => provider.uninstall(package, scope),
        }
    }
}
