# 0005 — Catalog and cache approach (provisional, M1 input)

- Status: Provisional; structured-interface spike and live Scoop probing are done (see ADR 0003); to be revisited once M1 ships real query shapes
- Date: 2026-12-16

## Measured baseline (read-only, host build 26300.10251, winget v1.30.320, Scoop v0.6.0, culture zh-CN)

| Query | Warm latency |
|---|---|
| `winget search --source winget --id Git.Git --exact` | ~0.18 s |
| `winget show --source winget --id Git.Git --exact` | ~0.18–0.19 s |
| `winget search --source winget --query git` (~447 matches, 451 output lines) | ~0.23–0.25 s |
| `winget list --source winget` (104 lines) | ~3.4 s |
| `winget search --source msstore --query "Windows Terminal"` | ~1.1–1.9 s (one transient failure burst observed) |
| `winget show --source msstore --id 9N0DX20HK701 --exact` | ~1.2–2.1 s |
| `Find-WinGetPackage -Id Git.Git -Source winget -MatchOption Equals` (structured) | ~0.16–0.38 s |
| `Find-WinGetPackage -Query git -Source winget` (structured, 449 results) | ~2.7 s |
| `Get-WinGetPackage` (structured inventory, 240 rows) | ~0.47 s |
| `scoop --version` / `scoop bucket list` | ~1.06 s / ~0.64 s |
| `scoop export` (structured inventory + buckets) | ~0.7–0.8 s |
| `scoop search 7zip` | 10.1 s cold (cache build), 0.82 s warm |
| `scoop info 7zip -v` | ~2.8 s |
| Read 1,756 bucket manifests from disk | 58 ms list, 848 ms full JSON parse |

## Metadata coverage observed

- **WinGet community:** rich. Example `Git.Git` returned version, publisher, publisher/support URLs, moniker, localized description, homepage, license + license URL, copyright, release notes + URL, documentation, localized tags, installer type/URL/SHA256/release date, offline distribution flag.
- **Microsoft Store:** sparse. Example `9N0DX20HK701` returned publisher, description, category, pricing (`Free`), agreements/terms URLs, store product ID; **version is `Unknown`**, no installer hash/URL. Region/culture affects availability.
- **Scoop:** live-verified after an authorized per-user install. JSON manifests carry version, description, homepage, license {identifier, url}, architecture URLs/SHA256/extract_dir, bin/shortcuts/persist, and embedded pre/post_install/uninstaller PowerShell scripts; installed inventory lives on disk under `<root>\apps\<app>\<version>` with `current\manifest.json`/`scoop-manifest.json` and `scoop-install.json`, plus `scoop export` JSON. `scoop info -v` adds website, license, download size and binary/shortcut lists. No app was installed, so inventory row layout with real apps stays source-verified only.

## Decision (provisional)

- **On-demand queries first; no full catalog enumeration.** WinGet's verified interfaces require a search/query or an exact ID; the app should issue debounced, cancellable on-demand queries instead of assuming a complete catalog dump. Never invent Store-wide enumeration endpoints or popularity numbers. Scoop is the exception: its catalog is 1,756 local JSON manifests that parse in under a second, so a bucket scan can build a local index without any network call.
- **Cache strategy:** local, rebuildable, provenance-tagged cache of normalized source results with explicit TTL/freshness states and offline fallback showing the last observation time. Durable storage (SQLite) is justified once catalog/inventory querying and history exist with real shapes; until then provider responses live in memory. User preferences/mappings must live outside the rebuildable source cache.
- **Conservative matching evidence:** identities are always source-qualified (`winget` package ID vs `msstore` product ID vs Scoop bucket+manifest name); names alone never merge offerings. Candidate grouping requires exact IDs plus corroborated publisher/homepage/repository evidence and must stay reversible/local; uncertain candidates stay separate. Store packages with `Version Unknown` cannot be compared by version across sources.
- **Refresh/error model:** report missing providers, per-source failures and no-result separately; msstore transient failures must be classified and surfaced honestly (no silent retry loops that hide failures). Structured WinGet calls distinguish "no results" (empty collection) from CLI text; `scoop list` on an empty inventory prints a warning while the shim still exits `0`, so exit code alone cannot signal emptiness.

## Evidence gaps before finalizing in M1

- COM/WinRT structured interface availability from Rust; whether it exposes richer Store metadata (version/eligibility) than the CLI. PowerShell module access works, direct WinRT type resolution from PS 5.1 failed.
- How `Microsoft.WinGet.Client` ships or is required (documented prerequisite with guided setup, or a bundled audited helper); today it was imported from an extracted nupkg.
- Scoop inventory rows with real installed apps, mutation commands, extra buckets, and console encoding when launched from the Rust process rather than a redirected PS 5.1 pipeline.
- Store inventory/identity correlation (CLI returns nothing, structured `-Source msstore` returns 253 blank-source rows) and Store install/eligibility behavior in an authorized VM.
