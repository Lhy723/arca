//! Application service layer.
//!
//! Owns operation validation, consent checks, job outcomes and reconciliation
//! against observed installed state. Providers execute; this crate decides
//! whether an operation may run and whether its result can be trusted.

mod operation;

pub use operation::{JobOutcome, OperationService, ServiceError};
