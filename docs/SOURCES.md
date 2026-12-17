# Source capabilities and verification

This document records what Arca can do with each package source, how that
behavior was verified, and which mutations are intentionally closed. It is a
status snapshot of the code and evidence available on 2026-12-17, not a roadmap.

Verified probe baseline: Windows 11 build 26300.10251 x64, UI culture zh-CN,
`winget` v1.30.320 (App Installer 1.30.319.0), and a per-user Scoop v0.6.0
installation (`main` bucket). Read-only probes and
fixture tests are separate kinds of evidence: a probe proves that real CLI
output was observed and parsed on the host, while a fixture test proves that a
captured output (or hand-built edge case) is handled deterministically without
launching the provider.

## Capability matrix

Legend:

- **Verified — probe + fixtures**: implemented and exercised by read-only host
  probes against the real CLI, with captured-output/unit tests covering parsing
  and failure paths.
- **Verified once — live consented run**: performed once through Arca with
  explicit user confirmation; not a repeatable test matrix.
- **Unsupported**: the adapter does not advertise or expose the capability, or
  the underlying source cannot provide it.
- **Implemented, unverified**: code and argument/service tests exist, but no
  real run has succeeded on this host or in an isolated environment.

| Source | Search | Details | Installed inventory | Update check | Install | Update | Uninstall |
|---|---|---|---|---|---|---|---|
| WinGet community (`winget`) | Verified — probe + fixtures | Verified — probe + fixtures (incl. installer SHA256) | Verified — probe + fixtures | Verified — probe + fixtures | Verified once — live consented runs (jq install, 2026-12-17) | Verified once — live consented runs (7zip, ripgrep, Feishu, 2026-12-17) | Verified once — live consented run (jq, 2026-12-17) |
| Microsoft Store (`winget msstore`) | Verified — probe + fixtures | Verified — probe + fixtures (version reported as `Unknown`; pricing, category and terms URL) | Unsupported — capability disabled | Unsupported — capability disabled | Implemented, unverified (documented `winget install --source msstore` vector; outcome settles as unverified because inventory is unobservable; account, region and terms rules are the source's to decide) | Unsupported — capability disabled | Unsupported — capability disabled |
| Scoop | Verified — probe + fixtures (per-bucket tables) | Verified — probe + fixtures (`scoop info`, bucket checked) | Verified — probe + fixtures (`scoop list`; includes the one installed app below) | Unsupported — `scoop status` not verified | Verified once — live consented runs (`brotli` from `main`, 2026-12-17) | Unsupported — `scoop status` is not trusted, so no update is offered | Verified once — live consented run (`brotli`, 2026-12-17) |

## Evidence by source

### WinGet community

Adapter: `crates/arca-providers/src/winget.rs` (`WingetProvider::new`, source
`winget`). All source queries pass `--disable-interactivity` and
`--output-locale en-US`; every invocation is a fixed argument vector.

- **Health**: `winget --version`. Missing CLI maps to a `Missing` health state
  with App Installer guidance; a failing or versionless response maps to
  `Broken`. Host probe observed `v1.30.320`.
- **Search**: `winget search --source <source> --query <query>`. Fixed-width
  `Name / Id / Version` table parsed by header columns. Empty results are
  recognized from exit code `0x8A15_0014` or the literal message `No package
  found matching input criteria.` Fixtures: `search-git-exact.txt`,
  `search-git-query.txt`, `search-none.txt` under
  `crates/arca-providers/tests/fixtures/winget/`. Host probe observed a `git`
  search (~447 matches recorded in ADR 0005).
- **Details**: `winget show --source <source> --id <id> --exact`. The `Found
  `<name> [id]` header must match the requested id; fields parsed are Version,
  Publisher, Description, Homepage, License, `Store Product Id`, `Installer
  SHA256`, and from the Store `Agreements:` block `Pricing`, `Category` and
  `Terms of Transaction`. Fixtures: `show-git.txt`, `show-git.err`. Host probe on `Git.Git`
  exposed the installer SHA256 `4666c08263a3d9e2b2631cc27a4b4b4fac67ce9815470b8fe10219dc09bd8b1f`
  in advanced mode (PLAN M2). The M0 probe observed Git.Git metadata including
  version, publisher, moniker, description, homepage, license, installer
  type/URL/SHA256 and release date (ADR 0005).
- **Installed inventory**: `winget list --disable-interactivity --output-locale
  en-US`; only rows whose `Source` equals the provider's source (`winget
  community`) are attributed. Scope is kept `Unknown` because the table does
  not provide it reliably; ownership is recorded as observed for this provider.
  Fixtures: `list-git.txt`, `list-git-exact.txt`. Host evidence: 102
  WinGet-attributed installations listed in the Library; the M2 gate records
  read-only inventory of 102 installs.
- **Update check**: `winget upgrade --disable-interactivity --output-locale
  en-US`; rows are kept only for the provider's source, and a row whose
  available version equals the installed version is dropped. Fixtures:
  `upgrade-list.txt`. Host evidence: 51 update rows observed after the real
  `winget upgrade` list (PLAN M2 filters/policy notes).
- **Install / Update / Uninstall**: the provider advertises all three and all
  three have run through Arca once each, with the host's installed state checked
  afterwards: `jqlang.jq` installed 1.8.2 and later removed, `7zip.7zip`
  26.03→26.06, `BurntSushi.ripgrep.MSVC` 15.2.0→16.0.0 and `ByteDance.Feishu`
  8.11.6→8.11.12 updated (all on 2026-12-17, each confirmed with
  `winget list --id <id> --exact`). The argument vector is pinned by tests too
  (`--source <source> --id <id> --exact --disable-interactivity`; install and
  upgrade add `--accept-package-agreements --accept-source-agreements`,
  uninstall does not; optional `--version` only after validation).
  Still unverified: elevation/UAC behaviour beyond the documented refusal, an
  interactive installer, a running app that must be closed first, and any
  repeated matrix on a disposable VM — none exists here, and sweeping host
  mutations need explicit authorization. ADR 0009 records a blocked attempt:
  `Arcabit.RollbackTest` stopped at an interactive WiX MSI prompt, no dialog was
  answered, no residue remained.
- **Rejected input / failure handling**: a package id that does not belong to
  the requested provider is rejected before execution; a details response for
  a different package id is rejected; non-zero exits other than the no-match
  code map to provider errors; `PermissionDenied` is distinguished from a
  missing program.

### Microsoft Store via `winget msstore`

Adapter: `crates/arca-providers/src/winget.rs` (`WingetProvider::msstore`,
source `msstore`). Search, details and `install` are enabled on the strength of
the documented `winget install --source msstore --id <product id>` interface,
while `list_installed`, `check_updates`, `update`, `uninstall` and
`version_pinning` stay `false`. `installed()`, `updates()`, updates and
uninstalls return `ProviderError::Unsupported` without launching the CLI
(unit-tested), and a version-pinned or scoped Store request is refused by the
transport rather than pretended. Because the Store inventory cannot be observed
on the verified host (`winget list --source msstore` reports nothing and exits
0), an installed Store package is neither listed nor reconciled by Arca — that
limitation is shown rather than hidden, and a Store install that reports success
settles as `unverified` rather than as a claimed success (ADR 0016).

- **Search**: `winget search --source msstore --query <query>`. Fixture:
  `msstore-search-whatsapp.txt` (WhatsApp, id `9NKSQGP7F2NH`). Host probe
  observed working Store search; results depend on region/culture (Spotify was
  absent under zh-CN in ADR 0003).
- **Details**: `winget show --source msstore --id <id> --exact`. Fixture:
  `msstore-show-whatsapp.txt`; metadata includes publisher, description,
  license/agreements, pricing, installer type `msstore`, and `Store Product Id`;
  there is no installer URL/hash. `Version: Unknown` is treated as no version
  (`None`), never as a literal version. Host probe on `9N0DX20HK701` observed
  publisher, description, category, pricing, agreements, and product id; the UI
  labels the version as unknown. The `Agreements:` block is parsed into
  `CatalogDetails` (`pricing`, `category`, `terms_url`); the detail pane shows
  Pricing and Category, and a `Store terms` button opens the reported
  `Terms of Transaction` URL when it is an http(s) address.
- **Store page handoff**: for `msstore` details, the shell exposes `Open in
  Microsoft Store` only when the parsed product id is 1–32 ASCII alphanumeric
  characters and opens `ms-windows-store://pdp/?ProductId=<id>`. Host probe
  opened `WinStore.App` from WhatsApp details; nothing was installed.
- **Installed inventory / Update check**: unsupported. The `winget list
  --source msstore` probe returned nothing despite Store-signed Appx packages
  being present (known upstream gap, ADR 0003); the adapter does not attempt an
  Appx fallback. Store versions reported as `Unknown` cannot be compared
  against installed state or other sources.
- **Install**: advertised on the documented vector `winget install --source
  msstore --id <id> --exact --disable-interactivity --output-locale en-US
  --accept-package-agreements --accept-source-agreements` (the same
  `exact_arguments` builder as WinGet community, pinned by argument tests). A
  version-pinned or `--scope`-carrying Store request is refused instead of
  pretended. Because the Store cannot list its installations here,
  `OperationService` skips pre/post observation for it and reports a provider
  success as `JobState::Unverified` — never `Succeeded` from exit code alone and
  never `Failed` for want of inventory (ADR 0016, test
  `a_source_without_inventory_gets_an_unverified_outcome_after_success`). A
  Store mutation failure keeps winget's own text and appends "(the Microsoft
  Store decides availability by account, region and terms; check those in the
  Store app, then try again)" (test
  `a_store_mutation_failure_keeps_the_store_rules_with_the_reason`). No live
  Store install has been run on this host; `update`, `uninstall` and
  `check_updates` stay unsupported and are tested to return `Unsupported`
  without launching the CLI.

### Scoop

Adapter: `crates/arca-providers/src/scoop.rs`. Discovery checks
`%SCOOP%` or `%USERPROFILE%\scoop` for
`apps\scoop\current\bin\scoop.ps1` and the system PowerShell at
`%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe`; both must be
files, otherwise the source is reported missing. Commands run PowerShell with
`-NoProfile -NonInteractive -Command` and a fixed UTF-8 bridge script; dynamic
values (`ARCA_SCOOP_SCRIPT`, `ARCA_SCOOP_COMMAND`, `ARCA_SCOOP_ARGUMENT`) are
passed only through environment variables, never interpolated into the script.

- **Health**: `scoop --version`; missing installation is reported by discovery,
  while a failing command surfaces the failure. Host probe observed Scoop
  v0.6.0 (ADR 0003).
- **Search**: `scoop search <query>` parses every `Name / Version / Source`
  table across buckets; one package row carries its bucket as `Source`.
  Empty-result phrases (`no matches found`, `no results found`) yield an empty
  list. Tests cover multi-bucket table parsing; host probe validated per-bucket
  searching against the 1,756-manifest `main` bucket (ADR 0005).
- **Details**: `scoop info <id>` parses Name, Version, Bucket, Description,
  Website and License; Name is required, and a `Bucket` field that does not
  equal the requested package source (bucket) is rejected as invalid output.
  Publisher, installer SHA256 and Store product id are not reported. Host probe
  `scoop info 7zip -v` and manifest scans observed those fields (ADR 0005).
- **Installed inventory**: `scoop list` parses `Name / Version / Source`;
  the empty-inventory warning (`There aren't any apps installed.`) is treated as
  an empty list even though the command exits `0`. Rows are scope `User` with
  observed ownership by Scoop. Host probe verified `scoop list` on the empty
  inventory; after the live install below, real `scoop list` output for the
  `main` bucket was observed.
- **Update check**: unsupported (`check_updates: false`; `updates()` returns
  `Unsupported`). `scoop status` needs a network bucket refresh and its update
  table has not been captured or verified.
- **Install**: enabled (`install: true`); verified by live consented runs
  through Arca on 2026-12-17 (`scoop install main/brotli`, then `scoop list`
  showing `brotli 1.2.1 main`). No version pinning is supported: a pinned Scoop
  operation is refused with `Unsupported` before any command runs, because the
  command line cannot honor a pin.
- **Uninstall**: enabled and verified live on 2026-12-17 (`scoop uninstall
  brotli` through Arca; the row left the list and `where brotli` found nothing).
- **Update**: still closed (`update: false`). `scoop status` was observed
  claiming "Everything is ok" while a generated 1.1.0 manifest shadowed a bucket
  entry of 1.2.1, so its answer would tell a user there is no update for a
  package that has one; the module documents this rather than parsing it.

## Version semantics

- Version strings are untrusted display data, not ordering keys. The update
  policy and reconciliation compare versions only for equality; there is no
  cross-source version ordering, "newer than" comparison, or downgrade logic.
- WinGet `Unknown` versions and versions truncated with `…` are discarded rather
  than stored as literal versions. Update rows whose available version equals
  the installed version are omitted.
- Versions passed to WinGet `--version` are validated first: trimmed, non-empty,
  at most 128 bytes, and free of whitespace and control characters. Scoop
  refuses any version-pinned operation.
- Microsoft Store versions are typically `Unknown`; they cannot be compared or
  used for update decisions. Store offerings are never used to decide a WinGet
  or Scoop mutation.
- Installed scope on WinGet rows is kept `Unknown`; Scoop rows are `User`.
  Ownership is recorded as observed by the provider that listed the instance,
  and update routing requires exact `(provider, source, id)` identity plus
  observed ownership by the same provider.

## Locale and table-truncation caveats

- Both WinGet and Scoop output are parsed as fixed-width console tables. The
  parser computes boundaries in display columns (CJK-safe) and locates columns
  from English header labels, allowing optional extra columns. It relies on
  those headers being in English.
- WinGet is always invoked with `--output-locale en-US` and
  `--disable-interactivity`; output parsing still reads documented English
  labels and markers (for example `No package found matching input criteria.`,
  `Found <name> [id]`, `Version:`, `Installer SHA256:`). A CLI that changes
  these labels or messages fails with a typed provider/invalid-output error
  rather than guessing.
- WinGet shortens cells that do not fit the console width with `…` (the
  truncation marker). Rows with a truncated id are skipped in search/list/
  upgrade; a truncated version is dropped; a blank or truncated update row is
  skipped. Details fields are read line-wise rather than from a table.
- Scoop output runs through a fixed PowerShell bridge that forces
  `[Console]::OutputEncoding` to UTF-8 (`UTF8Encoding(false)`) so non-ASCII names
  survive redirection. The adapter has no output-locale flag and parses English
  table headers and field labels (`Name`, `Version`, `Source`, `Bucket`,
  `Description`, `Website`, `License`) plus the English empty-inventory/search
  phrases. Non-English Scoop messages or a changed header set yield a typed
  invalid-output error.
- Search results are capped at 200 per source in the catalog layer. Cached
  observations store only complete searches (up to ten, normalized by trimmed
  lowercase query) and the last inventory; partial source failures never
  overwrite a complete snapshot.

## Verification commands

The evidence above comes from read-only host probes recorded in ADR 0003,
ADR 0005, ADR 0009 and PLAN.md, captured-output tests in
`crates/arca-providers/tests/winget_parse.rs` and the provider modules, and
service/policy tests in `arca-core`, `arca-service`, `arca-storage` and
`arca-runtime`. To re-run the automated evidence without touching the host:

```sh
cargo test -p arca-providers
cargo test -p arca-core
cargo test -p arca-service
cargo test -p arca-storage
cargo test -p arca-runtime
```

No live WinGet install/update/uninstall, UAC interaction, interactive installer,
or disposable-VM Scoop update/uninstall has been verified. See
[`SECURITY.md`](../SECURITY.md) for the mutation consent model and
[`docs/decisions/0009-host-mutation-test-protocol.md`](decisions/0009-host-mutation-test-protocol.md)
for the host-mutation test protocol.
