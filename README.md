# Arca

Arca is a fast, native Windows application store built in Rust with GPUI Kit. The product mission, confirmed decisions (D01–D22), architecture rules and milestone plan live in [`AGENTS.md`](AGENTS.md) and [`PLAN.md`](PLAN.md).

**Status: M0 feasibility foundation.** The only code in the repository is an M0 feasibility shell: it proves the GPUI Kit window, theme switching, sidebar, search input, virtual list and window materials (Solid / Acrylic / Mica) work on real Windows. Every list row is synthetic fixture data — the shell is not connected to any package manager and contains no catalog data. No provider, job or installation logic exists yet.

## Requirements (verified build/toolchain)

- Windows 11 x64 (verified on Windows 11 build 26300.10251)
- Rust 1.100.1 stable, `x86_64-pc-windows-msvc` (GPUI 0.3 requires Rust ≥ 1.100)
- Visual Studio 2022 Build Tools or Community with the **Desktop development with C++** workload and a Windows SDK (verified with VS 2022 Community, Windows SDK 10.0.26100.0)
- No `cmake` is required for the default GPUI D3D11 build

Frozen dependencies are pinned in `Cargo.lock`: `gpui-kit 1.0.0`, `gpui 0.3.0` (`gpui_platform_windows 0.3.0`, `gpui_renderer_d3d11 0.3.0`).

## Build, run and check

```sh
cargo build -p arca-app          # build the feasibility shell
cargo run -p arca-app            # open the native window
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

CI (`.github/workflows/ci.yml`) runs the same four checks on `windows-latest` with Rust 1.100.1. The workflow file is committed but has not yet run on GitHub Actions.

## What the M0 shell demonstrates

- Native GPUI Kit `Root` window with `gpui-kit` base/components and the full Lucide icon catalog; only the icons actually used are bundled (`crates/arca-app/src/assets.rs`).
- `Sidebar` navigation (`Discover`, `Library`, `Updates`, `Tasks`, `Settings`), collapsible to an icon rail.
- `Input` search field filtering a virtualized list of 5,000 fixed-height synthetic rows (`v_virtual_list`); status line states the row count and that rows are fixtures.
- Light/dark theme switching via `Theme::change`.
- Window materials: **Solid** (opaque theme background, always-available fallback), **Acrylic** (`WindowBackgroundAppearance::Blurred`) and **Mica** (`WindowBackgroundAppearance::MicaBackdrop`). All three were visually verified on the host build using a striped backdrop behind the window. No vendored GPUI patch was needed; the component root plugin's opaque background is overridden through `Root::update` (see `docs/decisions/0001-platform-and-gpui.md`).

Known limitations: the native title bar is not transparent; minimum supported Windows 11 build (Q05) is not yet resolved; contrast over translucent materials has not been tuned; no accessibility audit beyond basic labels; CI has not run remotely yet.

## Layout

```
crates/arca-app/          M0 feasibility app (single crate for now; see ADR 0002)
  src/main.rs             entry point and window options
  src/shell.rs            sidebar, search, virtual list, theme and material controls
  src/material.rs         Solid / Acrylic / Mica mapping and surface opacities
  src/fixture.rs          synthetic virtual-list rows + filter logic (tested)
  src/assets.rs           app asset source (component icons + extra Lucide icons)
docs/decisions/           architecture decision records
```

## License

Arca is licensed under `AGPL-3.0-only` (D18). The exact license text is in [`LICENSE`](LICENSE). Third-party dependency notices must be completed before distribution; see `docs/decisions/0004-license-and-third-party-notices.md`.
