# Arca

Arca is a fast, native Windows application store built in Rust with GPUI Kit. The product mission, confirmed decisions (D01–D22), architecture rules and milestone plan live in [`AGENTS.md`](AGENTS.md) and [`PLAN.md`](PLAN.md).

**Status: M1/M2 development build with an early M2A maintenance runtime.** The app is a real client of the WinGet, Microsoft Store and Scoop sources: it searches them concurrently, opens real package metadata, keeps a local inventory, and writes durable maintenance decisions. It is not yet a v0.1 release: real install/update/uninstall operations have not been verified in an isolated environment, there is no tray or Task Scheduler mode yet, and the Microsoft Store contract is search/details only.

## Requirements (verified build/toolchain)

- Windows 11 x64 (verified on Windows 11 build 26300.10251, physical host, scaled 175%)
- Rust 1.100.1 stable, `x86_64-pc-windows-msvc` (GPUI 0.3 requires Rust ≥ 1.100)
- Visual Studio 2022 Build Tools or Community with the **Desktop development with C++** workload and a Windows SDK (verified with VS 2022 Community, Windows SDK 10.0.26100.0)
- No `cmake` is required for the default GPUI D3D11 build
- WinGet (`winget`) and optionally Scoop on `PATH` for live data; the app runs and explains a missing manager

Frozen dependencies are pinned in `Cargo.lock`: `gpui-kit 1.0.0`, `gpui 0.3.0` (`gpui_platform_windows 0.3.0`, `gpui_renderer_d3d11 0.3.0`).

## Build, run and check

```sh
cargo build -p arca-app             # build the desktop app
cargo build -p arca-app --bin arca-worker   # headless maintenance worker
cargo run -p arca-app               # open the native window
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

`cargo build --release -p arca-app` produces `target/release/arca-app.exe` (28.6 MB on the verified host) and renders the same shell as the debug build.

`./scripts/build-msix.ps1` stages that executable with `packaging/AppxManifest.xml` and the tile art, packs `target/msix/Arca.msix` with the SDK's `makeappx` and proves the archive by unpacking it. The package is unsigned: signing needs a certificate whose subject equals the manifest publisher (`CN=Arca Development` by default), so installing it or submitting it to the Store is not validated yet. CI packs and uploads the unsigned artifact to catch manifest or staging breakage.

`cargo run -p xtask -- notices` regenerates `docs/third-party-notices.md` (the transitive dependency inventory with declared license expressions); `--check` fails when it is stale, and CI runs it. The inventory is not a license-text bundle: texts and notices must be collected before distributing binaries.

`arca-worker --dry-run` evaluates the automatic-update policy against `winget upgrade` and appends durable audit records without asking the provider to mutate anything.

CI (`.github/workflows/ci.yml`) runs the four checks on `windows-latest` with Rust 1.100.1. The workflow file is committed but has not been observed running on GitHub Actions.

## What the app does today

- **Discover**: live search across WinGet community, Microsoft Store (`msstore`) and Scoop, merging results only by exact identity; per-source failures are reported instead of being hidden. Bundled curated collections reference exact verified ids and are labelled editorial, never popularity.
- **Detail + consent**: real metadata (`winget show` / `scoop info`), exact source-qualified identity, source preference per app, and a confirmation card that names the exact command flags before any mutation. No mutation is attempted without explicit confirmation.
- **Library**: observed installations from WinGet inventory (`winget list`), ownership evidence, unknown scope kept honest, per-app exclusion toggle for automatic updates.
- **Updates**: `winget upgrade` rows with the policy decision for each one (allowed or the exact skip reason), maintenance window, automatic-installation toggle, dry maintenance pass, and a link to the durable decision log.
- **Tasks**: the last 50 persisted maintenance decisions with state and reason, plus current session action.
- **Settings**: source priority (factory WinGet community > Microsoft Store > Scoop) with immediate persistence, per-app overrides, package-manager health with official recovery steps (never silently installed), interface language (English / 简体中文), simple/advanced presentation, automatic-update policy, offline data controls.
- **Offline**: versioned observation cache for the last ten complete searches and the last inventory; cached data is labelled with its observation age, and partial source failures never overwrite a complete snapshot.

## Source capabilities (verified on the host, read-only)

| Source | Health | Search | Details | Inventory | Updates | Mutations |
|---|---|---|---|---|---|---|
| WinGet community | yes (`v1.30.320`) | yes | yes (incl. installer SHA256) | yes (`winget list`) | yes (`winget upgrade`) | implemented, real runs pending isolated verification |
| Microsoft Store | yes (`msstore`) | yes | yes (`Version: Unknown`) | unsupported by WinGet | unsupported | disabled |
| Scoop | optional | yes (per-bucket) | yes (`scoop info`) | yes (`scoop list`) | unsupported | unsupported |

## Safety and privacy

Automatic installation is off by default, uses a 03:00–05:00 window, and skips unknown ownership, exclusions, unchanged versions, new terms, elevation, interactive installers and running apps. The worker claims a pass with an atomic lock, writes an audit record for every evaluated update, re-evaluates immediately before each mutation and never retries a mutation. No telemetry, account or Arca-operated service exists; preferences live in `%APPDATA%\Arca`, rebuildable observations in `%LOCALAPPDATA%\Arca\cache`, and audit records in `%LOCALAPPDATA%\Arca\logs\operations.jsonl`.

## Known limitations

- Real install/update/uninstall and UAC behavior are not verified: no isolated Windows VM is available, and host mutations require explicit authorization. Mutation code is covered by argument-level and fake-provider tests only.
- Tray background mode and Task Scheduler mode are designed in `docs/decisions/0008-updater-lifecycle.md` but not implemented; nothing runs while the window is closed.
- Microsoft Store support is search/details only until Store inventory and mutation semantics are verified.
- Scoop mutations are unsupported; the adapter is read-only.
- Minimum supported Windows 11 build (Q05) is not resolved; only build 26300 is verified.
- Contrast over translucent materials has not been tuned, and no full accessibility audit has been done; the theme switch keeps GPUI's English accessibility label.
- CI has not been observed running remotely.

## Layout

`crates/xtask` holds repository maintenance commands.

```
crates/arca-app/        GPUI desktop app and arca-worker entry point
  src/shell.rs          navigation, search, detail, consent, library, updates, tasks, settings
  src/i18n.rs           English / Simplified Chinese strings
  src/catalog.rs        provider search and update gathering
  src/sources.rs        source health and capability labels
  src/clock.rs          local minute-of-day for the maintenance window
crates/arca-core/       domain types, provider trait, jobs, policy, identity grouping
crates/arca-providers/  WinGet (community + msstore) and Scoop adapters, captured fixtures
crates/arca-service/    consented operation service with reconciliation
crates/arca-storage/    versioned preferences, observation cache, bundled collections
crates/arca-runtime/    pass claim, audit log, planner, headless maintenance pass
docs/decisions/         architecture decision records
```

## License

Arca is licensed under `AGPL-3.0-only` (D18). The exact license text is in [`LICENSE`](LICENSE). Third-party dependency notices must be completed before distribution; see `docs/decisions/0004-license-and-third-party-notices.md`.