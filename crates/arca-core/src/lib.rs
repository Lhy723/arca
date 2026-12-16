//! Portable Arca domain model: package identity, provider contracts and jobs.
//!
//! This crate carries no GPUI, shell, filesystem or Windows imports. Providers,
//! the application layer and tests depend on it; it never depends on them.

mod appearance;
mod grouping;
mod job;
mod language;
pub mod mappings;
mod package;
mod provider;
pub mod report;
mod source_policy;
pub mod update_plan;
mod update_policy;
mod window_mode;

pub mod fake;

pub use appearance::Appearance;
pub use grouping::{CanonicalKey, IdentityRegistry, MappingError};
pub use job::{Consent, JobState, OperationKind, OperationRequest};
pub use language::{Language, RELEASE_LANGUAGES};
pub use mappings::MappingError as CommunityMappingError;
pub use mappings::{COMMUNITY_MAPPINGS_VERSION, CommunityMappings, MappingGroup};
pub use package::{
    Architecture, AvailableUpdate, CatalogApp, CatalogDetails, IdentityError, InstallScope,
    InstalledInstance, Ownership, PackageId, PackageRef, ProviderKind, SourceId,
};
pub use provider::{
    PackageProvider, ProviderCapabilities, ProviderError, ProviderHealth, ProviderResult,
};
pub use report::{DiagnosticsReport, JobReport, SourceReport};
pub use source_policy::{ChoiceReason, Selection, SourceKey, select};
pub use update_plan::{CandidateOutcome, UpdateCandidate, UpdatePlan, interactive_required, plan};
pub use update_policy::{
    Decision, MaintenanceWindow, SkipReason, UpdateInteractions, UpdatePolicy, UpdateTarget,
};
pub use window_mode::ClosedWindowMode;
