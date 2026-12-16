# 0010 — Exact source-qualified identity mappings

- Status: implemented, 2026-12-16
- Scope: M2 cross-source grouping and local overrides
- Code: `crates/arca-core/src/mappings.rs`, `crates/arca-core/src/grouping.rs`,
  `crates/arca-storage/src/mappings.rs`, `data/community-mappings.json`

## Context

Arca searches WinGet community, Microsoft Store (`winget msstore`) and Scoop
concurrently and shows their offerings together. The same application often
has a different identifier, version string and even a different display name in
each source (for example `Git.Git` in WinGet community and `git` in Scoop's
`main` bucket), while unrelated packages can share a name. Identity grouping
must make cross-source apps convenient without ever merging offerings by
display name, guessing from metadata, or routing a mutation to a different
source than the user selected.

D11 requires curator-supplied community mappings that ship with the app and
user-defined local mappings, with no hosted mapping service. This record fixes
how those mappings are structured, applied and overridden.

## Decision

### Source-qualified members

Every mapping member is an exact, source-qualified package identity
(`PackageRef`): provider (`winget`, `scoop`, or the Store alias
`msstore`/`store`), source, and id. Sources and ids pass the same validation as
any other package reference. Display names are labels only and take no part in
matching: `Grouping` tests verify that differing names can group when their
exact identities map, while identical names or identical ids in another source
or bucket stay separate.

A mapping group has a non-empty trimmed `label`, a non-empty `provenance`
string, and at least two members. Duplicate members are rejected within a
group and across groups; the error names both conflicting group labels. The
mapping document is versioned (`version: 1`); unsupported versions, malformed
JSON, trailing characters, non-integer/negative numbers, nesting deeper than
64 levels and control characters are rejected.

### Bundled and local documents

- **Bundled**: `data/community-mappings.json` is compiled into the binary with
  `include_str!` and parsed once (lazy static). Its note states that every
  member is an exact source-qualified id verified against the upstream source
  and that display names never group packages. At this revision it contains
  two `maintainer-curated` groups:
  - `Git`: `winget`:`winget`:`Git.Git` and `scoop`:`main`:`git`
  - `7-Zip`: `winget`:`winget`:`7zip.7zip` and `scoop`:`main`:`7zip`
- **Local**: user overrides live in `%APPDATA%\Arca\mappings.json` (with
  `USERPROFILE`/`HOME` fallbacks; schema version 1) using the same JSON shape
  and the same validation as the bundled file. A missing file means no user
  groups. Loading or saving validates before applying or writing; saving uses
  atomic replacement. A malformed or invalid local file is reported as corrupt
  and left byte-identical rather than rewritten or discarded. Resetting local
  mappings removes that file (idempotently) and restores bundled grouping; the
  shell then reloads from the bundled set.

### Canonical key: first member wins

For each group, the canonical identity key is the group's **first member**,
formatted exactly as:

```text
<provider>:<source>:<id>
```

For example, the bundled `Git` group uses `winget:winget:Git.Git`. Keys are
bounded to 600 bytes and contain no whitespace or control characters.

The first member is deliberately the key for app-level state. Per-app source
overrides (stored in preferences) are keyed by the group's canonical key; an
app's effective override key is the registry's canonical key if the package is
grouped, otherwise `provider|source|id`. A group's label is presentation only; changing
it does not change the canonical key or orphan per-app overrides. Reordering
members or changing the first member does change the canonical key, because the
key names a concrete source-qualified package, not an abstract group id.

A package can map to at most one canonical key. Attempting to register a
bundled member under a second conflicting canonical key fails with a conflict
error naming the package and both keys.

### Applying bundled and user groups

The shell loads the bundled registry and applies bundled groups first
(`overrides = false`), then applies validated local groups with
`overrides = true`. The precedence rules are:

1. Local groups **replace every bundled group they touch**. When a user group
   contains a member that belongs to a bundled group, every bundled canonical
   key containing any of the user group's members is removed before the user
   group is registered. Members left out of the user group lose their bundled
   association and are no longer merged with the rest: the user's group is a
   deliberate replacement, not additive merging.
2. For each member of a user group, any existing override registration for the
   same package is replaced, then the member is registered under the user
   group's canonical key. The group's label supplies the display name.
3. Packages not present in any mapping pass through ungrouped.

When offerings are grouped, the canonical key joins matching packages across
sources. The first occurrence keeps its metadata and position in result order,
exact duplicate references are deduplicated, and the mapping label is applied
as the grouped app's display name. Grouping is local, reversible (reset the
local file to return to bundled grouping), and never rewrites the underlying
source-qualified `PackageRef`s.

### Routing stays source-exact

Grouping is a presentation/identity layer only. Selecting a source for an app
uses explicit action selection first, then the per-app override keyed by the
canonical key, then global source priority. A missing or unavailable chosen
source produces a source-choice result rather than silently substituting
another source. A grouped app's offering from source A remains an A package:
install/update/uninstall requests carry the exact member `PackageRef`, and
the service rejects any request whose target provider differs from the
provider handling it. Grouping never causes a WinGet inventory row to satisfy a
Scoop request or vice versa.

## Consequences

- Curated mappings are reviewable JSON in the repository, bundled into the
  binary without a network dependency; user mappings are a small local JSON
  file that is easy to back up or delete.
- Cross-source grouping is deterministic and testable from exact ids alone.
  Tests cover bundled contents, malformed/duplicate/single-member rejection,
  exact-identity-not-name grouping, local override replacement
  (`local_groups_override_bundled_members`), stable merged order and reset.
- Users can split or regroup any bundled entry locally by writing a group with
  the same member; because checks are strict, mistakes are reported and the
  file is preserved rather than partially applied.
- The canonical key couples per-app state to the first member. Future mapping
  edits that change the first member must account for existing per-app
  overrides stored under the old key; label-only edits are safe.
- The bundled file is data, not trust: a bad bundled group fails validation,
  and local files cannot inject arbitrary identities because provider, source
  and id are validated references.
- Grouping remains per-app presentation, so changing or removing a mapping
  never changes installed software, source routing or update policy decisions.

## Alternatives rejected

- **Display-name matching (case-folded or normalized)**: names are localized,
  unstable across sources and collisions occur between unrelated software.
  Matching by name would silently merge offerings and route operations to the
  wrong package. The grouping tests explicitly keep identical names apart and
  merge differently named exact identities.
- **Heuristic metadata matching (publisher, homepage, repository)**: evidence
  is sparse (Store omits installer/version data) and heuristic merges are hard
  to explain or reverse. Arca requires exact source-qualified members and
  leaves uncertain candidates separate.
- **Hosted or remote mapping service**: a network mapping dependency conflicts
  with Arca's local-first model, adds an availability/privacy/supply-chain
  surface, and would make grouping non-deterministic offline. The bundled JSON
  in the binary plus local user overrides covers both curation and user
  corrections without any service.

## Verification

- `arca-core::mappings` tests: bundled parse, duplicate-member rejection,
  single-member rejection, invalid provider/source/id rejection, malformed and
  trailing input rejection, exact-identity grouping (not names), local group
  replacement of bundled groups, unmatched passthrough, carried metadata with
  deduplicated references, and `override_key_for(scoop git) ==
  "winget:winget:Git.Git"`.
- `arca-core::grouping` tests: registry-approved grouping, names never group,
  conflicting canonical members rejected, local override replaces bundled and
  leaves omitted members ungrouped, stable order, override key lookup, reset.
- `arca-storage::mappings` tests: local round trip, malformed file kept
  byte-identical, invalid file rejected before write, exact member persistence,
  idempotent reset.
- Shell loads bundled and local mappings on startup and after search/reset,
  surfaces load failures as warnings, and displays bundled/local mapping rows
  with a local reset action.
