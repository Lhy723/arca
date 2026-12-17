# 0011 — Distribution, signing and removal strategy

- Status: Amended by the maintainer's 2026-12-17 decision; the MSIX pipeline stays available, the shipped preview pack is an unsigned portable ZIP plus an optional EXE installer
- Date: 2026-12-16, amended 2026-12-17

## Amendment (2026-12-17, maintainer decision)

Alpha and preview releases ship as an **unsigned x64 EXE installer and a portable ZIP archive through GitHub Releases**, with **SHA-256 checksums published beside them**. The MSIX builder and signer remain in the tree for a later channel, but they are no longer the release artifact. A self-signed certificate must never be imported into a host trust store, and Store submission stays out of scope.

What that changed here:

- `scripts/package-release.ps1` builds `cargo build --release --locked -p arca-app`, stages `Arca.exe`, `LICENSE`, `README.md` and the dependency notices, writes `arca-<version>-x64-portable.zip`, and publishes `SHA256SUMS.txt` over every artifact it produced. When Inno Setup (`ISCC.exe`) is present it also compiles `packaging/arca.iss` into `arca-<version>-x64-setup.exe`; when it is absent it says so and still produces the ZIP, so a release is never blocked on a compiler the release machine lacks.
- Host evidence (2026-12-17): the script produced
  `target/dist/arca-0.1.0-alpha.1-x64-portable.zip` containing `Arca.exe`
  (30 766 080 bytes at the first run), `LICENSE`, `README.md` and
  `third-party-notices.md`. Two runs were recorded: the first pack after the
  review fixes measured 10 642 853 bytes with
  `b1479ba8cbccf7345bc2aa5b73098b3a1a9205733bf1007b98826c6fae585bcd`, and the
  second after the tray, scope, cache-order and search-fallback work measured
  10 646 465 bytes with
  `d58891a60e8030869924f1bb59b05ae2eb52b83b5930b8ee9c6ac72136012f84`; the latter is
  what `SHA256SUMS.txt` currently holds.
- Not produced and explicitly unverified: the EXE installer. This host has no Inno Setup installation, and installing one would be a host configuration change the maintainer has not authorized. `packaging/arca.iss` is deliberately minimal for that reason and is recorded as unbuilt in `docs/verification.md`.
- The MSIX route's remaining gap is unchanged: an unsigned package cannot be installed without the user accepting an integrity warning, and a self-signed certificate would need a trust-store change that this decision forbids. Installing, launching from the package and removing Arca itself therefore stay unverified.

The reasoning below is the original 2026-12-16 record and still explains why a custom bootstrapper or bare zip-only approach was rejected:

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

- Users of a preview build run the unpackaged `Arca.exe` from the ZIP, or the installer when a release machine has Inno Setup; nothing in the app writes machine state outside its own user-data folders.
- The signing identity and the channel are decided (none, GitHub Releases); what is still missing before the item can be ticked is verified behaviour rather than a decision: the EXE installer has never been compiled here, MSIX install/launch/removal has never been exercised, and a clean install-then-remove on a disposable machine has not been recorded. PLAN `Select and verify distribution/installer strategy` therefore stays unchecked with its progress text naming exactly those three gaps.