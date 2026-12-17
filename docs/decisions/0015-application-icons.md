# 0015 — Real application icons and observed display names

Status: accepted, 2026-12-17.

## Context

The Library and Updates lists showed a generic package glyph and the raw package id for every
row (`7zip.7zip`, `ByteDance.Feishu`). Both are artefacts of the package manager's data model, not
of the user's software: Windows already knows the name and the icon of every installed program.

The reference projects solve this differently. Arke reads icons through
`IShellItemImageFactory::GetImage` on a shell item; Argus uses its own theme-tinted glyph set.
AGENTS.md forbids preemptive forks and requires independent implementation of public APIs, so
this decision takes the technique, not the code.

## Decision

1. `InstalledInstance` carries `display_name: Option<String>`, the name the package manager
   reported (`winget list` Name column, `scoop list` Name column). It is metadata, not identity:
   matching, ownership and routing keep using `PackageRef`, and `InstalledInstance::label()`
   falls back to the package id so a row always has something to show.
2. Icons are read from the per-machine and per-user `Uninstall` keys (`DisplayName`,
   `DisplayIcon`) and extracted with `SHDefExtractIconW`, not `IShellItemImageFactory`, because
   an uninstall entry already names a file and an icon index and because the call needs no COM
   apartment, which keeps it usable from a background thread.
3. `crates/arca-app/src/icons.rs` parses `DisplayIcon` conservatively: quoted paths may contain
   commas, an unquoted value may carry a trailing index, a relative or empty value is refused,
   and `%Variables%` are expanded through `ExpandEnvironmentStringsW`. `32bpp` bitmaps are
   converted BGRA→RGBA; older icons fall back to the 1-bit mask for transparency.
4. Extraction runs on the background executor once per folded display name
   (`crates/arca-app/src/icon_cache.rs`), stores the result as a `RenderImage`, and remembers a
   name that produced nothing so a repaint never reopens a file. The registry index is built at
   most once per session.

## Consequences

- Library and Updates rows show the program's own icon and name, and search matches either the
  name or the id.
- Win32 `unsafe` stays in four audited functions, each with a `SAFETY` note, behind safe
  wrappers; the crate still denies `unsafe_code` by default.
- Packaged (MSIX/Store) programs keep their ARP entries but their logos live in the package
  manifest, not in `DisplayIcon`; they fall back to the generic glyph until a packaged-app
  reader (Arke's `packaged.rs` route) is implemented.
- An icon that a program changes on disk after it was cached stays stale until the app restarts.
  This is preferred over re-reading the registry on every inventory refresh.

## Attribution

`crates/arca-app/src/icons.rs` is written against the documented Win32 API. The choice of
`DisplayIcon` plus shell-extraction as the data source follows Arke
(https://github.com/Koimsurai/Arke, AGPL-3.0-only, revision read 2026-12-17); no Arke source is
copied, and Arca remains the owner of this implementation.