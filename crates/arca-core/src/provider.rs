use crate::package::{
    AvailableUpdate, CatalogApp, CatalogDetails, InstallScope, InstalledInstance, PackageRef,
    ProviderKind,
};

/// Result alias for provider operations.
pub type ProviderResult<T> = Result<T, ProviderError>;

/// What a provider supports. Unsupported actions are never presented as available.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ProviderCapabilities {
    pub probe: bool,
    pub search: bool,
    pub details: bool,
    pub list_installed: bool,
    pub check_updates: bool,
    pub install: bool,
    pub update: bool,
    pub uninstall: bool,
    /// Whether the manager can be asked for one exact version. Scoop cannot:
    /// it installs whatever its bucket's manifest currently lists.
    pub version_pinning: bool,
}

impl ProviderCapabilities {
    /// Capabilities that only observe state; safe for CI and tests.
    pub const fn read_only() -> Self {
        Self {
            probe: true,
            search: true,
            details: true,
            list_installed: true,
            check_updates: true,
            install: false,
            version_pinning: false,
            update: false,
            uninstall: false,
        }
    }
}

/// Provider health. Missing and broken managers are normal states, not errors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderHealth {
    Ready { version: Option<String> },
    Missing { guidance: String },
    Broken { reason: String },
}

/// Typed provider failures. A missing result is distinct from an unusable provider.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    #[error("provider is unavailable: {reason}")]
    Unavailable { reason: String },
    #[error("provider does not support {operation}")]
    Unsupported { operation: &'static str },
    #[error("no package matched the request")]
    NotFound,
    #[error("package identity is ambiguous ({candidates} candidates)")]
    Ambiguous { candidates: usize },
    #[error("provider returned invalid output: {reason}")]
    InvalidOutput { reason: String },
    #[error("permission denied: {reason}")]
    PermissionDenied { reason: String },
    #[error("network failure: {reason}")]
    Network { reason: String },
    #[error("operation timed out")]
    Timeout,
    #[error("operation was canceled")]
    Canceled,
    /// The manager ran to completion and refused the change. Unlike
    /// `Unavailable`, the manager itself is healthy: the refusal is about this
    /// exact request (elevation, policy, a conflict) and is worth reporting as
    /// the manager's own words.
    #[error("the manager refused the operation: {reason}")]
    OperationFailed { reason: String },
}

/// A package provider port.
///
/// Implementations may use platform transports, but must not leak them through
/// this interface. Read methods take `&self`; blocking work happens off the UI
/// thread in the caller.
pub trait PackageProvider {
    fn kind(&self) -> ProviderKind;

    fn capabilities(&self) -> ProviderCapabilities;

    fn health(&self) -> ProviderResult<ProviderHealth>;

    fn search(&self, query: &str, limit: usize) -> ProviderResult<Vec<CatalogApp>>;

    fn details(&self, package: &PackageRef) -> ProviderResult<CatalogDetails>;

    fn installed(&self) -> ProviderResult<Vec<InstalledInstance>>;

    /// Lists observed installations the provider reports as updatable.
    fn updates(&self) -> ProviderResult<Vec<AvailableUpdate>>;

    /// Installs an exact, source-qualified package.
    ///
    /// The caller must already hold explicit consent for this target and
    /// version; the provider never prompts or accepts agreements on its own.
    fn install(
        &self,
        package: &PackageRef,
        version: Option<&str>,
        scope: InstallScope,
    ) -> ProviderResult<()>;

    /// Updates an exact installed instance to `version`, or to the newest
    /// version the source offers when `version` is `None`.
    fn update(
        &self,
        package: &PackageRef,
        version: Option<&str>,
        scope: InstallScope,
    ) -> ProviderResult<()>;

    /// Removes an exact installed instance.
    fn uninstall(&self, package: &PackageRef, scope: InstallScope) -> ProviderResult<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_only_capabilities_never_claim_mutations() {
        let capabilities = ProviderCapabilities::read_only();
        assert!(capabilities.search);
        assert!(capabilities.list_installed);
        assert!(!capabilities.install);
        assert!(!capabilities.update);
        assert!(!capabilities.uninstall);
    }

    #[test]
    fn missing_results_are_distinct_from_provider_failure() {
        assert_ne!(
            ProviderError::NotFound,
            ProviderError::Unavailable {
                reason: "winget not found".to_owned(),
            }
        );
        assert_eq!(
            ProviderError::Unsupported {
                operation: "install"
            }
            .to_string(),
            "provider does not support install"
        );
    }
}
