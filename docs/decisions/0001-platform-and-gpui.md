# 0001 — Platform, GPUI dependency pin and window materials

- Status: Accepted for M0 (host-verified; other Windows builds unverified)
- Date: 2026-12-16

## Decision

- Pin the GPUI stack to the compatible set `gpui-kit 1.0.0` / `gpui 0.3.0` (transitive `gpui_platform_windows 0.3.0`, `gpui_renderer_d3d11 0.3.0`, `gpui-base 1.0.0`, `gpui-component 1.0.0`) and commit `Cargo.lock`.
- Require Rust 1.100.1 stable MSVC (`x86_64-pc-windows-msvc`) and Visual Studio 2022 C++ build tools. `gpui-pre-macros 0.3.16` uses `str::trim_prefix` (stabilized in Rust 1.100), so older toolchains fail to compile. GPUI Kit 1.0.0 depends on `gpui =0.3.0` exactly; this pair was built and launched on Windows 11 x64.
- First release target remains Windows 11 x64 (D09). The minimum supported build (Q05) stays open.
- Window materials are implemented on top of upstream GPUI without a vendored patch:
  - Solid → `WindowBackgroundAppearance::Opaque` (fallback, opaque theme background).
  - Acrylic → `WindowBackgroundAppearance::Blurred` → `SetWindowCompositionAttribute` with `ACCENT_ENABLE_ACRYLICBLURBEHIND` (upstream requires Windows build ≥ 17763).
  - Mica → `WindowBackgroundAppearance::MicaBackdrop` → `DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW)` (upstream applies it only on build ≥ 22621).
- Each material maps to a surface alpha over the theme tokens (`Material::root_opacity` / `sidebar_opacity` in `crates/arca-app/src/material.rs`), and the root window surface is tinted through the base `Root` style.

## Why the Root override is required

`gpui-component`'s `Root` plugin (`WindowStateHost`) refines the window surface with an opaque `tokens.background`. With that in place, `Blurred`/`MicaBackdrop` are applied at the OS layer but are invisible because the app paints an opaque layer above them. `crates/arca-app/src/shell.rs` (`Shell::apply_surface_tint`) calls `gpui_kit::base::Root::update(window, cx, |root, _, _| root.style().refine(&StyleRefinement::default().bg(tint)))` whenever the material or theme changes. `Root` is created after the view in `open_window`, so the tint is first applied from an event handler, not from `Shell::new`; the initial `Solid` material needs no override because it matches the plugin background.

`Theme::change(mode, None, cx)` reloads the theme configuration and resets token overrides, so the tint is re-applied after every theme change. The sidebar applies its own translucent `tokens.sidebar` background directly.

## Verification (actually observed)

Host: Windows 11 build 26300.10251 (x64), 3840×2160 display at 1.75 scale, Rust 1.100.1, VS 2022 Community, Windows SDK 10.0.26100.0, winget v1.30.320.

- `cargo build -p arca-app` succeeds; `cargo fmt --check`, `cargo check --workspace --all-targets --locked`, `cargo clippy … -D warnings`, `cargo test --workspace --locked` pass locally.
- Window opens with title “Arca”; DirectComposition path active (`WS_EX_NOREDIRECTIONBITMAP`), `GPUI_DISABLE_DIRECT_COMPOSITION=1` also works.
- UI interactions verified through `cua-driver` (screenshots and desktop captures):
  - solid light and dark themes;
  - sidebar collapse/expand, section navigation, search filter (`0007` → 1 of 5000 rows), clear filter, virtual-list scrolling;
  - material selector Solid / Acrylic / Mica.
- Backdrop pattern test (striped checkerboard behind the window):
  - Acrylic light and dark: backdrop visibly blurred through the translucent shell;
  - Mica light and dark: backdrop visibly blurred through the shell;
  - Solid light and dark: fully opaque, no backdrop bleed (fallback validated).
- Desktop pixel sampling confirmed translucency (e.g. Acrylic light sampled values varied inside the window, vs. pure white before the Root fix).

## Limits and open items

- Only the host build (26300) was tested. Windows 11 22H2, 23H2, 24H2, older 11 builds and Windows 10 were not tested. Acrylic/Mica are best-effort: the OS can disable transparency, Remote Desktop sessions differ, and unsupported builds fall back to a non-blurred window — Solid must remain the guaranteed fallback. Q05 (minimum supported build) is not resolved.
- The native title bar stays opaque (non-transparent `TitlebarOptions`).
- Contrast and reduced-motion/accessibility behavior over translucent surfaces have not been audited yet.
- No upstream patch was applied. If a future Windows build requires one, it must follow AGENTS.md §3/§8 (minimal isolated patch, exact upstream revision, license audit, removal strategy).
- Dependency license check is limited to direct metadata verified so far: `gpui-kit`, `gpui`, `gpui_platform_windows`, `gpui_renderer_d3d11`, `gpui-base`, `gpui-component` are Apache-2.0 (see ADR 0004).
