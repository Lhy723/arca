# 0004 — License, third-party notices and release test environment

- Status: Accepted; notices plan pending completion before distribution
- Date: 2026-12-16

## License decision

- Arca is licensed under SPDX `AGPL-3.0-only` (D18; not “or-later”). The exact GNU Affero General Public License v3 text is committed as `LICENSE` (fetched from SPDX license-list-data `text/AGPL-3.0-only.txt`, 235 lines).
- Workspace metadata (`Cargo.toml` → `[workspace.package] license = "AGPL-3.0-only"`), `Cargo.toml` crate manifests and README state the same identifier.

## Third-party licenses and notices plan

- Verified direct dependency metadata so far: `gpui-kit 1.0.0`, `gpui 0.3.0`, `gpui-base 1.0.0`, `gpui-component 1.0.0`, `gpui_platform_windows 0.3.0`, `gpui_renderer_d3d11 0.3.0` are Apache-2.0 (from crates.io metadata / crate manifests).
- Apache-2.0 is compatible with distributing the combined work under AGPL-3.0-only, subject to Apache notice obligations. No third-party source was copied into Arca; Arke and Argus remain architectural/quality references only, not copied code or assets.
- Before any public distribution:
  1. generate a complete third-party inventory from `Cargo.lock` / `cargo metadata` (crate name, version, license, source) and review each license for compatibility;
  2. include required license and NOTICE texts (at minimum Apache-2.0 notices for the GPUI stack and any bundled Lucide icon assets);
  3. record any future vendored patch with exact upstream revision, license, rationale, tests and removal strategy;
  4. state corresponding-source availability for distributed binaries and address AGPL network-interaction obligations if a modified network-accessible version is later offered.
- At M0 this inventory is not complete; the notice bundle is a release gate, not yet a shipped artifact.

## Release test environment

- Verified so far: Windows 11 x64 build 26300.10251, Rust 1.100.1 MSVC, Visual Studio 2022 Community (MSVC x64 toolset, Windows SDK 10.0.26100.0), display 3840×2160 @ 1.75 scale, `winget v1.30.320` (App Installer 1.30.319.0), culture `zh-CN`.
- Not yet available/verified: additional Windows 11 builds (22H2/23H2/24H2, older 11 releases), Windows on ARM, Remote Desktop/VM GPU configurations, a disposable Windows VM for real mutating provider tests, and a GitHub Actions run of the CI workflow.
- Release evidence must state the exact build/OS/provider versions used; Linux/WSL compilation is never proof of Windows GUI, COM, UAC or material behavior.
