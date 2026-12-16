//! Package source adapters. Each adapter normalizes one source without erasing
//! its source-specific facts or leaking its transport into the domain model.

pub mod runner;
pub mod scoop;
mod table;
pub mod winget;

pub use runner::{CommandOutput, CommandRequest, CommandRunner, SystemCommandRunner};
pub use scoop::{ScoopInstallation, ScoopProvider};
pub use winget::{WingetProvider, WingetSource};

use arca_core::{OperationRequest, ProviderCapabilities, ProviderKind, ProviderResult};

#[cfg(test)]
use arca_core::{InstallScope, OperationKind, PackageId, PackageRef, ProviderError, SourceId};

/// The command Arca would run for a request, exactly as the consent card shows it.
///
/// Every provider builds its own argument vector, so the card cannot promise one
/// manager's command while another manager runs. A source that refuses the
/// request (an unsupported pin, an unusable identifier) reports that refusal here
/// instead of pretending a command exists.
pub fn preview_command(request: &OperationRequest) -> ProviderResult<String> {
    match request.target.provider {
        ProviderKind::Winget | ProviderKind::MsStore => Ok(format!(
            "winget {}",
            winget::exact_arguments(request.kind, &request.target, request.version.as_deref())?
                .join(" ")
        )),
        ProviderKind::Scoop => Ok(format!(
            "scoop {}",
            scoop::exact_arguments(request.kind, &request.target, request.version.as_deref())?
                .join(" ")
        )),
    }
}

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
            uninstall: true,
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
        assert!(declared_capabilities(ProviderKind::Scoop).uninstall);
        assert!(!declared_capabilities(ProviderKind::MsStore).list_installed);
        assert!(declared_capabilities(ProviderKind::Scoop).install);
    }

    fn package(provider: ProviderKind, source: &str, id: &str) -> PackageRef {
        PackageRef::new(
            provider,
            SourceId::new(source).expect("static source id"),
            PackageId::new(id).expect("static package id"),
        )
    }

    fn request(provider: ProviderKind, source: &str, id: &str) -> OperationRequest {
        OperationRequest {
            kind: OperationKind::Install,
            target: package(provider, source, id),
            version: None,
            scope: InstallScope::Unknown,
        }
    }

    #[test]
    fn the_preview_names_the_manager_that_will_run() {
        let winget = preview_command(&request(ProviderKind::Winget, "winget", "Git.Git"))
            .expect("winget preview");
        assert!(winget.starts_with("winget install --source winget --id Git.Git --exact"));

        let scoop = preview_command(&request(ProviderKind::Scoop, "main", "brotli"))
            .expect("scoop preview");
        assert_eq!(scoop, "scoop install main/brotli");

        let store = preview_command(&request(ProviderKind::MsStore, "msstore", "9NBLGGH4NNS1"))
            .expect("store preview");
        assert!(store.starts_with("winget install --source msstore"));
    }

    #[test]
    fn a_pinned_scoop_request_is_refused_instead_of_unpinned() {
        let mut request = request(ProviderKind::Scoop, "main", "brotli");
        request.version = Some("1.1.0".to_owned());
        assert!(matches!(
            preview_command(&request),
            Err(ProviderError::Unsupported { .. })
        ));
    }
}
