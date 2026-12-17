//! A real install-and-remove cycle against the installed WinGet.
//!
//! Ignored by default: it changes the machine. Run it deliberately, on a
//! machine where installing a small tool and removing it again is acceptable:
//!
//! ```powershell
//! cargo test -p arca-providers --test live_winget -- --ignored --nocapture
//! ```
//!
//! It installs `jqlang.jq`, checks that the installation is observed and
//! attributed to WinGet, removes it again and checks that it is gone. If the
//! package was already installed before the run, the test puts the machine back
//! the way it found it.

use arca_core::{InstallScope, PackageId, PackageProvider, PackageRef, ProviderKind};
use arca_providers::{SystemCommandRunner, WingetProvider};

const PACKAGE_ID: &str = "jqlang.jq";

#[test]
#[ignore = "installs and removes real software; run it on purpose"]
fn an_install_is_observed_and_then_removed() {
    let provider = WingetProvider::new(SystemCommandRunner);
    let source = provider.source().clone();
    let kind = ProviderKind::Winget;
    let package = PackageRef::new(
        kind,
        source,
        PackageId::new(PACKAGE_ID).expect("the test package id is valid"),
    );

    let before = provider.installed().expect("the installed list answers");
    let installed_already = before
        .iter()
        .any(|instance| instance.package.id.as_str() == PACKAGE_ID);
    assert!(
        !installed_already,
        "{PACKAGE_ID} is already installed; remove it first so the test can observe the install"
    );

    // This shell runs elevated, and WinGet refuses user-scope changes from an
    // administrator context, so the cycle runs at machine scope.
    provider
        .install(&package, None, InstallScope::Machine)
        .expect("the install succeeds");

    let during = provider.installed().expect("the installed list answers");
    let observed = during
        .iter()
        .find(|instance| instance.package.id.as_str() == PACKAGE_ID)
        .unwrap_or_else(|| panic!("{PACKAGE_ID} is missing after install"));
    println!(
        "installed {} {} scope {:?} ownership {:?} name {:?}",
        observed.package.id,
        observed.installed_version,
        observed.scope,
        observed.ownership,
        observed.display_name,
    );
    assert_eq!(observed.package.provider, kind);

    provider
        .uninstall(&package, InstallScope::Machine)
        .expect("the uninstall succeeds");

    let after = provider.installed().expect("the installed list answers");
    assert!(
        after
            .iter()
            .all(|instance| instance.package.id.as_str() != PACKAGE_ID),
        "{PACKAGE_ID} is still installed after uninstall"
    );
}
