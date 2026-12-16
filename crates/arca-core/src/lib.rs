//! Portable Arca domain model: package identity, provider contracts and jobs.
//!
//! This crate carries no GPUI, shell, filesystem or Windows imports. Providers,
//! the application layer and tests depend on it; it never depends on them.

mod job;
mod package;
mod provider;

pub mod fake;

pub use job::{Consent, JobState, OperationKind, OperationRequest};
pub use package::{
    Architecture, CatalogApp, CatalogDetails, IdentityError, InstallScope, InstalledInstance,
    Ownership, PackageId, PackageRef, ProviderKind, SourceId,
};
pub use provider::{
    PackageProvider, ProviderCapabilities, ProviderError, ProviderHealth, ProviderResult,
};
