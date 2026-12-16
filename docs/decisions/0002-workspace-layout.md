# 0002 — Workspace layout for M0

- Status: Accepted for M0
- Date: 2026-12-16

## Context

PLAN.md suggests a small Cargo workspace (`arca-core`, `arca-providers`, `arca-app` and possibly more) while AGENTS.md says to “Use a small Cargo workspace and evolve it when real boundaries justify additional crates” and the kickoff says to create the smallest buildable workspace and “avoid empty speculative crates”.

## Decision

- Create one workspace with a single member crate, `crates/arca-app`, containing the M0 feasibility shell.
- Workspace-level package metadata fixes version `0.0.0`, edition 2024, `rust-version = "1.100"`, license `AGPL-3.0-only`, `publish = false`.
- Workspace lints: `unsafe_code = "deny"`, `missing_debug_implementations = "warn"`, Clippy `all = "deny"`. No lint suppressions were added.
- Do not create `arca-core`, `arca-providers`, `arca-platform` or `arca-ui` crates until M1+ code establishes real boundaries and independent tests. The first expected split is a portable core/provider crate when WinGet domain types and adapters exist (M1), followed by platform helpers only when they are reused.

## Consequences

- M0 has no empty or placeholder crates and the whole workspace builds quickly.
- `shell.rs`, `material.rs`, `fixture.rs` and `assets.rs` are private modules inside the binary crate; synthetic fixture rows are clearly named as fixtures and are not catalog data.
- Moving modules into separate crates later is a straightforward mechanical change; no workspace structure decision is locked beyond M0.
