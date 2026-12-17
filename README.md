# Arca

Arca is a fast, native Windows application store built in Rust with GPUI Kit. The product mission, confirmed decisions (D01–D22), architecture rules and milestone plan live in [`AGENTS.md`](AGENTS.md) and [`PLAN.md`](PLAN.md). Source capability evidence is in [`docs/SOURCES.md`](docs/SOURCES.md), the security model in [`SECURITY.md`](SECURITY.md), and architecture decisions in [`docs/decisions/`](docs/decisions/).

**Status: M1/M2 development build with an early M2A maintenance runtime.** The app is a real client of the WinGet, Microsoft Store and Scoop sources: it searches them concurrently, opens real package metadata, keeps a local inventory, and writes durable maintenance decisions. It is not yet a v0.1 release: WinGet install/update/uninstall and elevation behavior have not been verified in an isolated environment, unattended updates currently refuse every package because no provider declares its interaction facts, and the Microsoft Store contract is search/details only. One consented Scoop install has been run live on the host; see [`docs/SOURCES.md`](docs/SOURCES.md) for what each capability is based on.

## Screenshots

Real windows from the development build on the verified host (Windows 11 x64, 175% scaling, live WinGet/Store/Scoop data). No mock catalog is used in any of them.

| Discover | Library |
| --- | --- |
| ![Discover with curated collections and source status](docs/screenshots/discover.png) | ![Library listing 102 WinGet-attributed installations](docs/screenshots/library.png) |

| Updates | Tasks |
| --- | --- |
| ![Updates with the current provider state](docs/screenshots/updates.png) | ![Tasks showing durable job history](docs/screenshots/tasks.png) |

![Settings with appearance, window material, source priority, package managers and diagnostics](docs/screenshots/settings.png)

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

`./scripts/package-release.ps1` is what a preview release ships: it builds the release executable, stages `Arca.exe` with `LICENSE`, `README.md` and the dependency notices, writes `arca-<version>-x64-portable.zip` into `target/dist`, compiles `packaging/arca.iss` into an EXE installer when Inno Setup is present, and publishes `SHA256SUMS.txt` over everything it produced. Nothing is signed and nothing is installed by the script. `./scripts/build-msix.ps1` stages that executable with `packaging/AppxManifest.xml` and the tile art, packs `target/msix/Arca.msix` with the SDK's `makeappx` and proves the archive by unpacking it. The package is unsigned: signing needs a certificate whose subject equals the manifest publisher (`CN=Arca Development` by default), so installing it or submitting it to the Store is not validated yet. `./scripts/sign-msix.ps1 -Pfx <key.pfx>` signs an existing package and reports what `signtool verify /pa` says; `-CreateTestCertificate` makes a throwaway key for trying the pipeline without trusting or installing anything. The strategy, the rejected alternatives and the integrity gap are recorded in [`docs/decisions/0011-distribution-and-signing.md`](docs/decisions/0011-distribution-and-signing.md). CI packs and uploads the unsigned artifact to catch manifest or staging breakage.

`cargo run -p xtask -- notices` regenerates `docs/third-party-notices.md` (the transitive dependency inventory with declared license expressions); `--check` fails when it is stale, and CI runs it. The inventory is not a license-text bundle: texts and notices must be collected before distributing binaries.

`arca-worker --dry-run` evaluates the automatic-update policy against `winget upgrade` and appends durable audit records without asking the provider to mutate anything.

There is no dedicated Cargo benchmark target yet. Local timing records are opt-in: setting `ARCA_DIAGNOSTICS=1` makes the app append JSONL timing records (labels and milliseconds only) to `%LOCALAPPDATA%\Arca\logs\diagnostics.jsonl` without changing behavior.

```powershell
$env:ARCA_DIAGNOSTICS = "1"
cargo run --release -p arca-app
```

The recorded baseline on the verified host (release build, Windows 11 build 26300) is a 251 ms first shell, 1.27 s for a `git` search and 1.08 s for a `7zip` search across the three sources; one `vlc` query took 5.13 s and is recorded as a Store-query outlier. These are single observations, not a benchmark suite. Idle working set after those searches was 84.3 MB.

CI (`.github/workflows/ci.yml`) runs the four checks on `windows-latest` with Rust 1.100.1. The workflow file is committed but has not been observed running on GitHub Actions.

## What the app does today

- **Discover**: live search across WinGet community, Microsoft Store (`msstore`) and Scoop, merging results only by exact identity; per-source failures are reported instead of being hidden. Bundled curated collections reference exact verified ids and are labelled editorial, never popularity.
- **Detail + consent**: real metadata (`winget show` / `scoop info`), exact source-qualified identity, source preference per app, and a confirmation card that names the exact source-qualified package before any mutation. WinGet actions preview the exact argument vector that will run (`--source`, `--id`, `--exact`, `--disable-interactivity`, and the agreement flags for install/upgrade); Scoop install is offered without version pinning (refused before running a command); the Store offers an explicit `Open in Microsoft Store` handoff (`ms-windows-store://pdp/?ProductId=<id>`) instead of an install action. No mutation is attempted without explicit confirmation.
- **Library**: observed installations from WinGet inventory (`winget list`), ownership evidence, unknown scope kept honest, filters (All / With updates / Excluded) and a per-app uninstall action.
- **Updates**: `winget upgrade` rows with the policy decision for each one (allowed or the exact skip reason), maintenance window, automatic-installation toggle, dry maintenance pass, per-row `Update now` and `Exclude`/`Include` actions, and a link to the durable decision log.
- **Tasks**: the last 50 persisted maintenance decisions with state and reason, plus current session action.
- **Settings**: source priority (factory WinGet community > Microsoft Store > Scoop) with immediate persistence, per-app overrides, package-manager health with official recovery steps (never silently installed), interface language (English / 简体中文), simple/advanced presentation, automatic-update policy (window shifted by whole hours with `Earlier`/`Later`), identity-mapping viewer and local-mapping reset, appearance (System / Light / Dark), window material (Solid / Acrylic / Mica), closed-window behavior (Foreground / Tray), offline data controls.
- **Identity mappings**: bundled curator-supplied groups in `data/community-mappings.json` plus optional user groups in `%APPDATA%\Arca\mappings.json`; grouping matches exact source-qualified identities only and never display names. See [`docs/decisions/0010-identity-mappings.md`](docs/decisions/0010-identity-mappings.md).
- **Offline**: versioned observation cache for the last ten complete searches and the last inventory; cached data is labelled with its observation age, and partial source failures never overwrite a complete snapshot.

## Source capabilities

The per-capability evidence matrix — read-only host probes, captured-output tests, and live consented runs — is in [`docs/SOURCES.md`](docs/SOURCES.md); the cross-cutting safety matrix (argument handling, identity, consent, cancellation/recovery, persistence, diagnostics) and the list of blocked items are in [`docs/verification.md`](docs/verification.md). `scripts/verify-readonly.ps1` runs every check that is allowed without authorization; the authorized procedure for machine-changing checks is [`docs/runbooks/mutation-verification.md`](docs/runbooks/mutation-verification.md).

| Source | Available in this build | Mutations |
|---|---|---|
| WinGet community (`winget`) | health, search, details (incl. installer SHA256), inventory, update check — read-only host-verified | install/update/uninstall implement the exact argument vector; real runs pending disposable-VM verification |
| Microsoft Store (`msstore`) | health, search, details (version reported as `Unknown`), Store page handoff — read-only host-verified | disabled |
| Scoop | health when installed, search, details, inventory — read-only host-verified; update check unsupported | install verified once in a live consented host run (`brotli` from `main`); update and uninstall intentionally closed until disposable-VM verification |

## Safety and privacy

Automatic installation is off by default, uses a 03:00–05:00 window, and the policy defines skip reasons for unknown ownership, exclusions, unchanged versions, new terms, elevation, interactive installers and running apps. The worker re-reads preferences per pass, claims the pass with an exclusive lock, re-evaluates the policy before each mutation and records a skip when it changed mid-pass, writes an audit record for every decision as it happens, never answers a prompt, and never retries a mutation. See [`SECURITY.md`](SECURITY.md) for the threat model and [`docs/decisions/0008-updater-lifecycle.md`](docs/decisions/0008-updater-lifecycle.md) for the lifecycle design.

No telemetry, account or Arca-operated service exists. All persistence is local:

| Path | Contents | Notes |
|---|---|---|
| `%APPDATA%\Arca\preferences.json` | Versioned preferences (schema v6): source priority, per-app source overrides, automatic-update policy and exclusions, language, appearance, advanced mode, closed-window mode | Atomic replacement; corrupt or newer files are reported and left untouched; older supported schemas load with defaults |
| `%APPDATA%\Arca\mappings.json` | Optional user identity groups (schema v1) | Validated before apply; malformed or invalid files are reported and left byte-identical; reset removes only this file |
| `%LOCALAPPDATA%\Arca\cache\catalog.json` | Rebuildable observation cache (schema v1): last ten complete searches and last inventory with observation timestamps | Corrupt or newer files are reported and preserved; cached data never overrides live provider results |
| `%LOCALAPPDATA%\Arca\logs\operations.jsonl` | Append-only maintenance/mutation audit records (`id`, `kind`, `provider`, `source`, `package`, `version`, `state`, `message`, `at_unix`) | Rotates to `operations.jsonl.1` at 4 MiB, keeping one previous file; the Tasks view reads the current file only |
| `%LOCALAPPDATA%\Arca\locks\update-pass.lock` | Exclusive unattended-pass claim (`pid`, `started_at_unix`) | Shared with foreground mutations; stale claims (older than 30 minutes) may be reclaimed |
| `%LOCALAPPDATA%\Arca\logs\diagnostics.jsonl` | Opt-in timing records (`at_unix`, `label`, `millis`) | Written only when `ARCA_DIAGNOSTICS=1`; rotates to `diagnostics.jsonl.1` at 2 MiB |

## Known limitations

- WinGet install, update and uninstall are verified on one authorized host (this machine, 2026-12-16/17): `jqlang.jq` installed and removed, `7zip.7zip`, `BurntSushi.ripgrep.MSVC` and `ByteDance.Feishu` updated, each confirmed by `winget list`. Elevation behavior is not verified: an elevated refusal is mapped and unit-tested, but no elevated GUI run was repeated, and no isolated Windows VM is available for the wider matrix (ADR 0009).
- Tray mode hides the window to a notification-area icon and keeps the process alive; it never runs an unattended pass itself. Scheduled mode reads and writes Arca's own task through `schtasks` only after the settings card shows the exact command and you confirm it, and the read path is host-verified while creating or deleting a task on this host still needs an authorized VM. Registration points at `arca-app.exe --update-worker`, which runs one headless pass and exits without a window; today that pass records every observed update as waiting, because no provider declares whether an update needs a prompt, new terms, elevation or closing a running app.
- Microsoft Store support is search/details only until Store inventory and mutation semantics are verified.
- Scoop update checking, update and uninstall are unsupported. Install is enabled after one live consented verification (`brotli` from the `main` bucket) and refuses version-pinned requests; update and uninstall stay intentionally closed until disposable-VM verification.
- Minimum supported Windows 11 build (Q05) is not resolved; only build 26300 is verified.
- Acrylic and Mica are requested from upstream GPUI and depend on its Windows build support; Solid is the default, always-available fallback. Desktop-capture pixels prove both translucent materials composite the desktop, but contrast over busy backgrounds, inactive-window appearance and a full accessibility audit are still open; the theme switch exposes a translated accessibility label.
- Maintenance-window editing shifts by whole hours only; arbitrary minute editing is not exposed.
- CI has not been observed running remotely.

## Layout

`crates/xtask` holds repository maintenance commands.

```
crates/arca-app/        GPUI desktop app; `arca-app.exe --update-worker` runs one headless pass
  src/shell.rs          navigation, search, detail, consent, library, updates, tasks, settings
  src/i18n.rs           English / Simplified Chinese strings
  src/catalog.rs        provider search and update gathering
  src/sources.rs        source health and capability labels
  src/clock.rs          local minute-of-day for the maintenance window
  src/material.rs       Solid / Acrylic / Mica window materials with solid fallback
  src/tray.rs           opt-in notification-area icon for closed-window tray mode
crates/arca-core/       domain types, provider trait, jobs, policy, identity grouping
crates/arca-providers/  WinGet (community + msstore) and Scoop adapters, captured fixtures
crates/arca-service/    consented operation service with reconciliation
crates/arca-storage/    versioned preferences, local mappings, observation cache, bundled collections
crates/arca-runtime/    pass claim, audit log, planner, headless maintenance pass, Task Scheduler effects
docs/decisions/         architecture decision records
docs/SOURCES.md         source capability matrix and verification evidence
```

[`CONTRIBUTING.md`](CONTRIBUTING.md) lists the build/check commands and ground rules; [`SECURITY.md`](SECURITY.md) covers the threat model, private-reporting placeholder and local logging behavior; [`docs/decisions/0010-identity-mappings.md`](docs/decisions/0010-identity-mappings.md) records the identity-mapping decision.

## License

Arca is licensed under `AGPL-3.0-only` (D18). The exact license text is in [`LICENSE`](LICENSE). Third-party dependency notices must be completed before distribution; see `docs/decisions/0004-license-and-third-party-notices.md`. Security reports are handled privately; see [`SECURITY.md`](SECURITY.md) for the reporting channel placeholder and the threat model.