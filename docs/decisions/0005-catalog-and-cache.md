# 0005 — Catalog and cache approach (provisional, M1 input)

- Status: Provisional; to be revisited after M1 COM/CLI structured-interface spike and Scoop VM probing
- Date: 2026-12-16

## Measured baseline (read-only, host build 26300.10251, winget v1.30.320, culture zh-CN)

| Query | Warm latency |
|---|---|
| `winget search --source winget --id Git.Git --exact` | ~0.18 s |
| `winget show --source winget --id Git.Git --exact` | ~0.18–0.19 s |
| `winget search --source winget --query git` (~447 matches, 451 output lines) | ~0.23–0.25 s |
| `winget list --source winget` (104 lines) | ~3.4 s |
| `winget search --source msstore --query "Windows Terminal"` | ~1.1–1.9 s (one transient failure burst observed) |
| `winget show --source msstore --id 9N0DX20HK701 --exact` | ~1.2–2.1 s |

Scoop was not installed; no Scoop timings could be measured.

## Metadata coverage observed

- **WinGet community:** rich. Example `Git.Git` returned version, publisher, publisher/support URLs, moniker, localized description, homepage, license + license URL, copyright, release notes + URL, documentation, localized tags, installer type/URL/SHA256/release date, offline distribution flag.
- **Microsoft Store:** sparse. Example `9N0DX20HK701` returned publisher, description, category, pricing (`Free`), agreements/terms URLs, store product ID; **version is `Unknown`**, no installer hash/URL. Region/culture affects availability.
- **Scoop:** desk-verified from official Scoop source and a Main bucket manifest (`7zip.json`): JSON manifests carry version, description, homepage, license {identifier, url}, architecture URLs/SHA256/extract_dir, bin/shortcuts/persist, and embedded pre/post_install/uninstaller PowerShell scripts; installed inventory lives on disk under `<root>\apps\<app>\<version>` with `current\manifest.json`/`scoop-manifest.json` and `scoop-install.json`, plus `scoop export` JSON. Live behavior and timings are unobserved until a VM with Scoop is available.

## Decision (provisional)

- **On-demand queries first; no full catalog enumeration.** Verified CLI forms require a search query; the app should issue debounced, cancellable on-demand queries instead of assuming a complete catalog dump. Never invent Store-wide enumeration endpoints or popularity numbers.
- **Cache strategy:** local, rebuildable, provenance-tagged cache of normalized source results with explicit TTL/freshness states and offline fallback showing the last observation time. Durable storage (SQLite) is justified once catalog/inventory querying and history exist with real shapes; until then provider responses live in memory. User preferences/mappings must live outside the rebuildable source cache.
- **Conservative matching evidence:** identities are always source-qualified (`winget` package ID vs `msstore` product ID vs Scoop bucket+manifest name); names alone never merge offerings. Candidate grouping requires exact IDs plus corroborated publisher/homepage/repository evidence and must stay reversible/local; uncertain candidates stay separate. Store packages with `Version Unknown` cannot be compared by version across sources.
- **Refresh/error model:** report missing providers, per-source failures and no-result separately; msstore transient failures must be classified and surfaced honestly (no silent retry loops that hide failures).

## Evidence gaps before finalizing in M1

- COM/WinRT structured interface availability from Rust; whether it exposes richer Store metadata (version/eligibility) than the CLI.
- Scoop live manifest reading, inventory commands and timings in an authorized VM (only desk spike from official source exists; see ADR 0003).
- Real catalog size/latency for a structured API (if it supports enumeration) versus on-demand search.
