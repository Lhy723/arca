# 0014 — Per-user process ownership, and versions are never ordered

Status: accepted 2026-12-17.

## Two questions

1. `ARCA-CONC-002`: the update-pass claim lives in the user's own profile, so two
   Windows accounts signed in at once can each run a pass. Is that acceptable, or
   must the claim be machine-wide?
2. `CoverageMap`: nothing in the codebase orders version strings. Is that a gap?

## Decision 1: the claim stays per user

The claim file is `%LOCALAPPDATA%\Arca\locks\update-pass.lock`, opened with an
exclusive `share_mode(0)` handle (ADR 0008). A machine-wide claim would have to
live outside the profile — `%PROGRAMDATA%\Arca` — and creating it needs
administrator rights on a default Windows installation.

Arca runs as a normal user by design (AGENTS.md §5). Requiring elevation for the
*lock* would mean either asking for it silently or refusing to run a maintenance
pass at all for a standard user, and both are worse than the overlap it prevents.
So the claim stays per user, and a second account can run its own pass.

What keeps that overlap honest:

- Every mutation re-reads the installed state and the offered version immediately
  before running (`crates/arca-runtime/src/worker.rs`, `recheck`). A package that
  changed under the pass is refused with a recorded reason, not updated twice.
- An ambiguous installation — two installations matching the same package id — is
  refused rather than guessed between (`OperationError::Ambiguous`).
- Scope now travels with the request, so a machine-scope package is addressed as
  such instead of silently resolving to a user-scope sibling.
- A manager that refuses (elevation, new terms, entitlement) fails the pass for
  that entry and records it; nothing is retried automatically.
- Audit records, preferences and the cache stay per user, so two accounts never
  write each other's files.

The remaining exposure: two administrators signed in at once could both apply a
machine-scope update to the same package. The provider serialises or refuses one
of them; Arca does not add a second, cross-session lock. If that ever becomes a
real complaint, the fix is a machine-wide claim created by an explicitly
authorized installer step, not by a background pass — the decision would belong in
a new ADR.

## Decision 2: Arca never orders versions

Versions are opaque, source-qualified strings. Arca compares them only for
equality, and only against the version it pinned in the request.

Reason: WinGet, Scoop and the Store each define "newest" differently, and Windows
software is full of versions that are not SemVer (`26.06`, `1.0.0.1041`,
`2.56.1.2`, `0.9b`). Ordering them locally would let Arca invent a comparison the
source never made — the class of bug that installs an older build over a newer one
while reporting success.

Consequences:

- "There is an update" is always the source's claim, never Arca's arithmetic.
- A pinned update that installs the version that was already there is a failure,
  not a success (`crates/arca-service/src/operation.rs`).
- A source that cannot report whether a newer version exists reports no updates:
  Scoop's `scoop status` is switched off for exactly this reason (see
  `docs/SOURCES.md`).
- There is nothing to unit-test about ordering, because no ordering exists; the
  equality rules are covered by
  `operation.rs::the_consented_scope_reaches_the_provider` and the reconciliation
  tests.