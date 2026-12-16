//! Package source adapters. Each adapter normalizes one source without erasing
//! its source-specific facts or leaking its transport into the domain model.

pub mod runner;
pub mod scoop;
mod table;
pub mod winget;

pub use runner::{CommandOutput, CommandRequest, CommandRunner, SystemCommandRunner};
pub use scoop::{ScoopInstallation, ScoopProvider};
pub use winget::{WingetProvider, WingetSource};

use arca_core::{ProviderCapabilities, ProviderKind};

/// What a source can do without touching the machine.
///
/// Constructors and adapters build their own capabilities from this one
/// declaration, so the UI can ask cheaply whether an operation is offered at
/// all instead of duplicating the policy.
pub fn declared_capabilities(kind: ProviderKind) -> ProviderCapabilities {
    match kind {
        ProviderKind::Winget => ProviderCapabilities {
            install: true,
            update: true,
            uninstall: true,
            ..ProviderCapabilities::read_only()
        },
        ProviderKind::MsStore => ProviderCapabilities {
            list_installed: false,
            check_updates: false,
            ..ProviderCapabilities::read_only()
        },
        ProviderKind::Scoop => ProviderCapabilities {
            check_updates: false,
            install: true,
            update: false,
            uninstall: false,
            ..ProviderCapabilities::read_only()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The UI hides an operation from this declaration, so it must never claim
    /// more than the adapters can do.
    #[test]
    fn only_winget_community_declares_uninstall() {
        assert!(declared_capabilities(ProviderKind::Winget).uninstall);
        assert!(!declared_capabilities(ProviderKind::MsStore).uninstall);
        assert!(!declared_capabilities(ProviderKind::Scoop).uninstall);
        assert!(!declared_capabilities(ProviderKind::MsStore).list_installed);
        assert!(declared_capabilities(ProviderKind::Scoop).install);
    }
}
