//! Package source adapters. Each adapter normalizes one source without erasing
//! its source-specific facts or leaking its transport into the domain model.

pub mod runner;
pub mod scoop;
mod table;
pub mod winget;

pub use runner::{CommandOutput, CommandRequest, CommandRunner, SystemCommandRunner};
pub use scoop::{ScoopInstallation, ScoopProvider};
pub use winget::{WingetProvider, WingetSource};

use arca_core::{
    OperationKind, OperationRequest, ProviderCapabilities, ProviderError, ProviderKind,
    ProviderResult,
};

#[cfg(test)]
use arca_core::{InstallScope, PackageId, PackageRef, SourceId};

/// The command Arca would run for a request, exactly as the consent card shows it.
///
/// Every provider builds its own argument vector, so the card cannot promise one
/// manager's command while another manager runs. A source that refuses the
/// request (an unsupported pin, an unusable identifier) reports that refusal here
/// instead of pretending a command exists.
pub fn preview_command(request: &OperationRequest) -> ProviderResult<String> {
    let capabilities = declared_capabilities(request.target.provider);
    let offered = match request.kind {
        OperationKind::Install => capabilities.install,
        OperationKind::Update => capabilities.update,
        OperationKind::Uninstall => capabilities.uninstall,
    };
    if !offered {
        return Err(ProviderError::Unsupported {
            operation: match request.kind {
                OperationKind::Install => "install",
                OperationKind::Update => "update",
                OperationKind::Uninstall => "uninstall",
            },
        });
    }
    match request.target.provider {
        ProviderKind::Winget | ProviderKind::MsStore => Ok(format!(
            "winget {}",
            winget::exact_arguments(
                request.kind,
                &request.target,
                request.version.as_deref(),
                request.scope
            )?
            .join(" ")
        )),
        ProviderKind::Scoop => Ok(format!(
            "scoop {}",
            scoop::exact_arguments(
                request.kind,
                &request.target,
                request.version.as_deref(),
                request.scope
            )?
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
            version_pinning: true,
            ..ProviderCapabilities::read_only()
        },
        ProviderKind::MsStore => ProviderCapabilities {
            // Installing is the operation the store interface documents and the
            // WinGet transport already performs; inventory stays out because
            // `winget list --source msstore` reports nothing on the verified
            // host, which is also why updates and removals cannot be offered.
            install: true,
            // The Store decides the version; a pinned or scoped Store request
            // is refused by the winget transport instead of being pretended.
            version_pinning: false,
            list_installed: false,
            check_updates: false,
            ..ProviderCapabilities::read_only()
        },
        ProviderKind::Scoop => ProviderCapabilities {
            check_updates: false,
            install: true,
            update: false,
            uninstall: true,
            // `scoop install` takes no version: the bucket's manifest decides.
            version_pinning: false,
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
        assert!(declared_capabilities(ProviderKind::MsStore).install);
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

    /// A manager that cannot take a version must be asked for none, so the
    /// consent card can still show the command it will run.
    #[test]
    fn only_winget_community_pins_a_version() {
        assert!(declared_capabilities(ProviderKind::Winget).version_pinning);
        assert!(!declared_capabilities(ProviderKind::MsStore).version_pinning);
        assert!(!declared_capabilities(ProviderKind::Scoop).version_pinning);

        // The declaration and the transport must agree: a Store pin the UI
        // would send must not be refused later at the preview.
        let mut store_pinned = request(ProviderKind::MsStore, "msstore", "9NBLGGH4NNS1");
        store_pinned.version = Some("1.0".to_owned());
        assert!(preview_command(&store_pinned).is_err());

        let unpinned = request(ProviderKind::Scoop, "main", "7zip");
        assert_eq!(
            preview_command(&unpinned).expect("scoop preview"),
            "scoop install main/7zip"
        );
        let mut pinned = request(ProviderKind::Winget, "winget", "7zip.7zip");
        pinned.version = Some("26.06".to_owned());
        assert!(
            preview_command(&pinned)
                .expect("winget preview")
                .contains("--version 26.06")
        );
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
    fn an_operation_the_source_does_not_offer_prints_no_command() {
        let mut scoop_update = request(ProviderKind::Scoop, "main", "brotli");
        scoop_update.kind = OperationKind::Update;
        assert!(matches!(
            preview_command(&scoop_update),
            Err(ProviderError::Unsupported { .. })
        ));

        let mut store_uninstall = request(ProviderKind::MsStore, "msstore", "9NBLGGH4NNS1");
        store_uninstall.kind = OperationKind::Uninstall;
        assert!(matches!(
            preview_command(&store_uninstall),
            Err(ProviderError::Unsupported { .. })
        ));
    }

    #[test]
    fn a_pinned_store_request_is_refused_instead_of_pretended() {
        let mut request = request(ProviderKind::MsStore, "msstore", "9NBLGGH4NNS1");
        request.version = Some("1.0.0".to_owned());
        assert!(matches!(
            preview_command(&request),
            Err(ProviderError::Unsupported { .. })
        ));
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
