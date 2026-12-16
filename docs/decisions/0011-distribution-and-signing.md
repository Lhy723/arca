# 0011 — Distribution, signing and removal strategy

- Status: Proposed; unsigned development packaging implemented, distribution blocked on maintainer decisions
- Date: 2026-12-16

## Decision

Arca v0.1 is distributed as **one unsigned MSIX package built from a locked release build**, with the plain `target\release\arca-app.exe` kept as an unpackaged development artifact. Signing, Store submission and any install flow that would require the user to bypass a Windows integrity warning stay out of scope until a code-signing certificate and an update channel are decided by the maintainer.

- `scripts/build-msix.ps1` stages `target\release\arca-app.exe`, `packaging\AppxManifest.xml` and the tile art, packs `target\msix\Arca.msix` with the Windows SDK `makeappx`, then unpacks the archive to prove it is readable. CI runs the same script on every push.
- The manifest publisher is `CN=Arca Development` by default and overridable per build; a package can only be installed after signing with a certificate whose subject matches that publisher.
- The MSIX identity (`Arca.Store`, x64, min version 10.0.22000.0 as declared in `packaging/AppxManifest.xml`) makes installation and removal a Windows-owned transaction: no custom installer, no registry writes outside the package, no service, no startup entry. A user-removed package takes its app files with it; Arca's own data (`%APPDATA%\Arca`, `%LOCALAPPDATA%\Arca`) is deliberately left in place so preferences, mappings and audit history survive reinstall, and Settings → Reset mappings is the supported way to clear user overrides.
- No automatic self-update of Arca until its signature and trust model are validated (D-plan and `AGENTS.md` §5). Managed software updates are unrelated and stay in scope.

## Why not MSI, zip-only or a custom bootstrapper

- **MSI** would need a second packaging toolchain and custom uninstall/repair logic; MSIX already gives package identity, integrity checking on install, and clean removal.
- **Zip-only** has no identity or removal contract and invites the exact "which copy is running" ambiguity this project avoids.
- **Custom bootstrapper** would download and execute code, which contradicts the no-arbitrary-execution rule; MSIX install is performed by Windows, from a package the user chose.

## Integrity and the unsigned gap

- Windows verifies the package signature, not a developer-published hash; shipping unsigned means SmartScreen and the Store will reject or warn, and this project does not instruct users to bypass those warnings.
- The build is reproducible from `Cargo.lock` (`--locked`), and `cargo run -p xtask -- notices --check` guards the dependency inventory; `docs/third-party-notices.md` is generated but the full license-text bundle is still a release gate (ADR 0004).
- `docs/verification.md` lists MSIX install/remove as blocked until a signed package or an explicitly authorized test machine exists.

## Verification performed

- `scripts/build-msix.ps1` produced a 10.3 MB `target\msix\Arca.msix` from the release build and unpacked it successfully (host, Windows SDK 10.0.26100.0).
- CI (`.github/workflows/ci.yml`) builds the release app and packs the same archive, uploading it as `arca-msix-unsigned`, so manifest or staging breakage fails the build.
- Not verified: install, launch-from-package, and removal of Arca itself; those need a signed package or a machine whose integrity warnings may be accepted with authorization.

## Consequences

- Users of the development build run the unpackaged exe; nothing in the app writes machine state outside its own user-data folders.
- Before v0.1 distribution the maintainer must decide the signing identity, whether to publish MSIX only or MSIX plus portable exe, and the Store-vs-direct channel. Until then, PLAN `Select and verify distribution/installer strategy` stays unchecked.