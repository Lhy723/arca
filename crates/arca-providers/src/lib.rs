//! Package source adapters. Each adapter normalizes one source without erasing
//! its source-specific facts or leaking its transport into the domain model.

pub mod runner;
pub mod scoop;
mod table;
pub mod winget;

pub use runner::{CommandOutput, CommandRequest, CommandRunner, SystemCommandRunner};
pub use scoop::{ScoopInstallation, ScoopProvider};
pub use winget::{WingetProvider, WingetSource};
