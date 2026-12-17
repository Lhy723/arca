# Arca

A native Windows application store for WinGet, Scoop and the Microsoft Store — one window to
find, install, update and remove software without learning three package managers.

![Arca's Discover view with curated collections and live source status](docs/screenshots/discover.png)

[![CI](https://github.com/Lhy723/arca/actions/workflows/ci.yml/badge.svg)](https://github.com/Lhy723/arca/actions/workflows/ci.yml)
[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-blue)](LICENSE)
![Platform: Windows 11 x64](https://img.shields.io/badge/platform-Windows%2011%20x64-0078d4)
![Rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange)

Arca is written in Rust against [GPUI](https://crates.io/crates/gpui) and
[GPUI Kit](https://github.com/longbridge/gpui-kit). It runs as a normal user, drives the package
managers you already have, keeps every piece of state on your machine, and never sends anything
to a server: there is no account, no telemetry and no Arca-operated catalog.

## What you get

- **One search across three sources.** WinGet community, the Microsoft Store and Scoop are
  queried concurrently. Results merge only when two sources carry the same exact package
  identity, and a source that fails reports why instead of disappearing.
- **A real detail page before anything happens.** Metadata, installer hashes where the source
  provides them, the exact source-qualified package id, and a confirmation card that shows the
  command Arca will run. Nothing mutates without that confirmation.
- **Your installed software, as it actually is.** Inventory comes from the package managers
  themselves, with the ownership evidence Arca has for each row; unknown scope stays unknown.
- **Updates you can see the reasoning for.** Every update gets a policy decision — allowed, or
  the exact reason it was skipped — inside a maintenance window you set.
- **Optional unattended updates.** Off by default. When enabled, Arca either keeps running in
  the notification area or registers its own Task Scheduler job, and both share one audited
  queue. Updates that need a prompt, new terms, elevation or a closed app are skipped and
  reported, never forced.
- **A calm native interface.** Light, dark and system themes, keyboard navigation, and Windows
  Acrylic or Mica with a solid-colour fallback. English and Simplified Chinese.

## Status

Early development build. WinGet community, Store and Scoop search and details were verified
against a real Windows 11 host; WinGet install/update/uninstall and one Scoop install/removal
have been exercised on one authorized machine. The Microsoft Store adapter offers install
through `winget --source msstore`; because the Store cannot report its installed packages here,
Arca settles such a job as unverified instead of claiming success, and Store update and removal
are not offered. The per-source capability matrix, with the evidence behind every row, is in
[docs/SOURCES.md](docs/SOURCES.md); known gaps are listed in
[docs/verification.md](docs/verification.md).

Arca is not a finished product: treat it as a preview, and keep a backup of anything you would
mind reinstalling.

## Build and run

Requirements: Windows 11 x64, [Rust 1.100+](https://rustup.rs) with the MSVC toolchain, and
Visual Studio 2022 Build Tools with the *Desktop development with C++* workload and a Windows
SDK. WinGet ships with Windows 11; Scoop is optional.

```sh
cargo run -p arca-app                        # the desktop app
cargo build --release -p arca-app            # target/release/arca-app.exe
cargo run -p arca-app --bin arca-worker -- --dry-run   # evaluate the update policy, mutate nothing
```

The four checks CI runs:

```sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

`./scripts/package-release.ps1` produces a portable ZIP and, when Inno Setup is installed, an
EXE installer, both with a checksum file; `./scripts/build-msix.ps1` packs an unsigned MSIX.
Neither is signed.

## The rest of the app

| Library | Updates |
| --- | --- |
| ![Installed packages with their owning manager](docs/screenshots/library.png) | ![Updates with the policy decision for each row](docs/screenshots/updates.png) |

| Tasks | Settings |
| --- | --- |
| ![The durable record of maintenance decisions](docs/screenshots/tasks.png) | ![Source priority, managers, appearance and updates](docs/screenshots/settings.png) |

## How it is put together

```
crates/arca-app/        GPUI desktop app and the headless maintenance worker
crates/arca-core/       domain types, provider contract, job state machine, update policy
crates/arca-providers/  WinGet (community + Store) and Scoop adapters
crates/arca-service/    consented operations and reconciliation
crates/arca-storage/    versioned preferences, local caches, identity mappings
crates/arca-runtime/    pass locking, audit log, maintenance pass, Task Scheduler effects
crates/xtask/           repository maintenance commands
```

Views render state and emit actions; processes, files and package managers live behind
providers and platform ports, so the domain is testable without Windows. Design decisions are
recorded as ADRs in [docs/decisions/](docs/decisions/), the product plan in
[PLAN.md](PLAN.md), and the rules this repository is developed under in [AGENTS.md](AGENTS.md).

## Privacy

Everything Arca stores is local: preferences in `%APPDATA%\Arca`, caches and audit logs in
`%LOCALAPPDATA%\Arca`. Diagnostics timing records are opt-in with `ARCA_DIAGNOSTICS=1` and
contain labels and milliseconds only. See [SECURITY.md](SECURITY.md) for the threat model and
[docs/SOURCES.md](docs/SOURCES.md) for exactly which upstream interface each capability uses.

## Contributing

Issues and pull requests are welcome — start with [CONTRIBUTING.md](CONTRIBUTING.md). The
repository keeps a strict bar on consent, trust and verification claims, so please read it before
changing anything that runs on a user's machine.

## License

AGPL-3.0-only. Arca takes design cues from [Arke](https://github.com/Koimsurai/Arke) and
[Argus](https://github.com/Ray-lea/Argus), both AGPL-3.0 projects, but is an independent
implementation with its own visual identity: no source is copied, and the Win32 techniques it
shares with them are written against the Windows API and documented in
[docs/decisions/](docs/decisions/).