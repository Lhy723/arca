# 0013 — Minimum supported Windows build

Status: accepted 2026-12-17 (maintainer: `min_build = 26100`, provisional). The
decision distinguishes a *target* from a *verified* range: 26100 is what the
product targets, and only 26300 has been run.

## The question

Q05 in `PLAN.md`: which Windows 11 builds does v0.1 support, and how does the app
behave on builds outside that set? AGENTS.md already fixes the first release to
"Windows 11 x64 only" and forbids implying that every Windows 11 build works.

## What is measured so far

- The only machine Arca has run on is Windows 11 build 26300.10251 (Rust
  1.100.1 MSVC, winget 1.30.320, Scoop 0.6.0, 175% DPI). Every live result in
  `docs/verification.md` — install, update, uninstall, tray close, Acrylic and
  Mica materials, the accessibility tree — comes from that build.
- Windows 11 releases in general availability: 24H2 (build 26100) since
  2024-10-01 and 25H2 (build 26200) since 2025-09-30, per
  [Windows 11 release information](https://learn.microsoft.com/windows/release-health/windows11-release-information).
- No Windows-10-only API is used. The Win32 surface is `Command` execution, the
  notification-area window, `GetLocalTime` and `RtlGetVersion`; the UI stack is
  GPUI's DirectComposition/D3D11 backend with DWM materials, which 24H2 and later
  provide.
- Since this change the diagnostics report carries the real build
  (`crates/arca-app/src/windows_version.rs`, read through ntdll's `RtlGetVersion`
  because `GetVersionExW` reports 6.2 without an application manifest), so a run
  on any other build produces the number needed to fill the matrix.

## Proposal

Minimum supported build: **26100** (Windows 11 24H2), with 26100 and 26200/26300
as the tested or intended rows of the matrix. Rationale: 24H2 is the oldest
release still receiving updates, it is the first build where the material and
virtualisation behaviour Arca depends on was verified by Microsoft's own DWM
changes, and it keeps the Store (`msstore`) source inside its supported client.
Windows 10 and Windows 11 23H2 and earlier would be explicitly unsupported.

## What is deliberately not done yet

- No runtime refusal: Arca runs on any Windows build today and reports the build
  in diagnostics. Adding a block or a warning banner is a product decision that
  belongs with the choice above; doing it first would encode a guess.
- No matrix run: one host cannot prove a second build. The rows stay unticked
  until a disposable VM or a second machine exists (`docs/release-blockers.md`
  §4).

## Decision needed

Either confirm 26100, or name a different minimum. When confirmed, this ADR moves
to accepted, `PLAN.md` Q05 is answered, `README.md` states the minimum, and the
warning banner for older builds becomes a small, testable follow-up.