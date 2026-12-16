# 0003 — Source integration routes and M0 read-only spike results

- Status: Proposed for M1 (WinGet route provisional pending a structured-interface spike; Scoop live behavior unverified — desk spike from official source done; msstore gaps recorded)
- Date: 2026-12-16

## Probe environment

Windows 11 build 26300.10251 x64, UI culture `zh-CN`, home region China (`Get-WinHomeLocation` CountryCode empty/GeoName blank in probe), Windows Package Manager `winget v1.30.320` (App Installer `Microsoft.DesktopAppInstaller 1.30.319.0`). All probes were read-only; no `--accept-source-agreements`, no `--accept-package-agreements`, no installs/updates/removals, no manager installed on the host.

## Observed output characteristics

- CLI text is localized: with `zh-CN` culture, field labels stayed English but descriptions/tags were localized (e.g. Git description and tags in Chinese). `winget` has `--locale` / `--output-locale` options and `--disable-interactivity`; its help for `search`, `show`, `list` exposes **no JSON/output format flag**.
- Exit codes observed: `0` success; `-1978335212` for “No package found matching input criteria.” (`search` and `show`); `-1978335230` on one transient `msstore` search failure (three consecutive runs of `winget search --source msstore --query "Windows Terminal" --disable-interactivity` failed in ~92 ms, immediate retries and later runs succeeded in ~1.0–1.9 s; error text was not captured, so retry/error classification is not defined yet). Do not trust exit-code names until mapped against winget-cli documentation/tests.
- `winget` settings/admin status shown by `winget --info`: LocalManifestFiles Disabled, BypassCertificatePinningForMicrosoftStore Disabled, InstallerHashOverride Disabled, LocalArchiveMalwareScanOverride Disabled, ProxyCommandLineOptions Disabled, ConfigurationProcessorPath Disabled, DefaultProxy Disabled.

## WinGet community source (`winget`)

- Configured sources (`winget source list`): `msstore` (`https://storeedgefd.dsx.mp.microsoft.com/v9.0`, explicit=false), `winget` (`https://cdn.winget.microsoft.com/cache`, explicit=false), `winget-font` (fonts, explicit=true).
- Exact search `winget search --source winget --id Git.Git --exact --disable-interactivity`: `Git / Git.Git / 2.56.1.2`, ~180 ms (warm).
- Details `winget show --source winget --id Git.Git --exact --disable-interactivity`: Name, Id, Version (2.56.1.2), Publisher, Publisher Url, Publisher Support Url, Moniker, Description (localized), Homepage, License (GPL-2.0), License Url, Copyright, Release Notes, Release Notes Url, Documentation, Tags (localized), Installer (type `inno`, URL, SHA256 `4666c08263a3d9e2b2631cc27a4b4b4fac67ce9815470b8fe10219dc09bd8b1f`, Release Date 2026-11-30, Offline Distribution Supported true). ~180–194 ms (warm).
- Query search `winget search --source winget --query git --disable-interactivity`: 451 output lines (~447 matches) in ~230–250 ms with a `Match` column (`Tag: git` etc.). No-argument `winget search --source winget` prints “No package selection argument was provided” — no full catalog enumeration was observed through this CLI form.
- Inventory `winget list --source winget --disable-interactivity`: 104 lines (installed packages with `Available` update column), ~3.4 s; `winget list --source winget --id Git.Git --exact` → `Git / Git.Git / 2.55.0.2 / 2.56.1.2`, ~0.5 s.
- No-match behavior: `search`/`show` with an unknown exact ID exit `-1978335212` and print “No package found matching input criteria.”
- COM/PowerShell route: the `Microsoft.WinGet.Client` PowerShell module is **not installed** on the host; attempting to resolve the WinRT type `Microsoft.Management.Deployment.PackageManager` directly from PowerShell 5.1 failed (“type not found”). COM/WinRT structured access is therefore **unverified** in M0.

## Scoop

- Detection on host: `scoop` not on PATH, `%USERPROFILE%\scoop` directory absent, `SCOOP` environment variable empty → missing manager is the observed state.
- Missing-provider handling (planned): report unavailable with an honest state, never install silently; offer official guided setup with explicit consent showing prerequisites, exact commands, execution-policy change, install location and recovery; re-probe after setup. Live setup mutations are confined to an authorized disposable VM.
- Official documentation reviewed (`https://github.com/ScoopInstaller/Scoop` README): installs per-user to `C:\Users\<user>\scoop` via a regular non-admin PowerShell: `Set-ExecutionPolicy -ExecutionPolicy RemoteSigned -Scope CurrentUser` followed by `Invoke-RestMethod -Uri https://get.scoop.sh | Invoke-Expression`. Known buckets include `main` (default), `extras`, `games`, `nerd-fonts`, `nirsoft`, `sysinternals`, `java`, `nonportable`, `php`, `versions`.
- **Desk spike from official source (not live execution; Scoop `master` scripts fetched 2026-12-16):** `libexec/scoop-list.ps1`, `scoop-export.ps1`, `scoop-bucket.ps1`, `scoop-info.ps1`, `scoop-prefix.ps1`, `lib/{core,buckets,manifest,versions}.ps1`, and `ScoopInstaller/Main` `bucket/7zip.json` (version 26.06).
  - Roots and layout (`lib/core.ps1:1375-1385`, `lib/buckets.ps1:1,104-119`): user root = `SCOOP` env → config `root_path` → portable layout → `%USERPROFILE%\scoop`; global root = `SCOOP_GLOBAL` → config `global_path` → `%ProgramData%\scoop`; buckets live in `<root>\buckets\<name>` with manifests in `<root>\buckets\<name>\bucket\*.json` (recursive lookup by `<app>.json`); apps live in `<root>\apps\<app>\<version>\`.
  - Inventory is readable from disk without running the CLI: installed apps = directories under `<root>\apps` (user and global), excluding `scoop`; current version from `<app>\current\scoop-manifest.json` (or `manifest.json`) `version`, falling back to version-directory ordering; install metadata in `<version dir>\scoop-install.json` (legacy `install.json`) with `bucket`, `architecture`, `hold`, `url`; bucket list = `list_buckets` rows of Name, Source (git remote URL or path), Updated (last commit ISO date or mtime), Manifests (recursive `*.json` count).
  - CLI surface (`libexec/scoop-list.ps1`, `scoop-export.ps1`, `scoop-bucket.ps1`): `scoop list [query]` warns "There aren't any apps installed." and exits 1 when empty; otherwise prints `Installed apps:` (+ ` matching '<query>'`) and rows of Name, Version, Source (bucket name, `<auto-generated>` for a user manifest under `<root>\workspace`, or URL), Updated, Info (`Install failed`, `Deprecated package`, `Global install`, `Held package`, non-default architecture). `scoop export [-c]` prints pretty JSON `{ buckets: list_buckets, apps: [list rows] }` (plus config with `-c`) — the structured route. `scoop bucket list` prints bucket names (warn + exit 2 when empty); `scoop bucket known` lists known buckets; `scoop info <app>` shows details (`-v` adds paths/URLs); `scoop prefix <app>` prints the app dir.
  - Manifest schema (`ScoopInstaller/Main` `7zip.json`): version, description, homepage, license {identifier, url}, notes[], architecture {64bit, 32bit, arm64 → url, hash (sha256), extract_dir}, bin[] (exe or [exe, alias]), shortcuts[], persist[], checkver/autoupdate, and embedded **pre_install / post_install / uninstaller{script} PowerShell scripts**.
- Source trust: Scoop manifests can execute PowerShell/installers; only well-known official buckets should be eligible by default, and adding a bucket or executing an unverified manifest requires a clear user-controlled trust decision. Prefer reading installed/current manifests and bucket JSON files plus `scoop export`; never execute manifest scripts directly. No bucket/manifest/inventory command was executed because Scoop is not installed on the host and host installation is prohibited during M0.
- **Unverified (live):** detection with Scoop installed, bucket enumeration, on-disk manifest reading, `scoop list`/`scoop export` output encoding, command exit codes.

## Microsoft Store source (`msstore`)

- Source discovery: configured in `winget source list` as `msstore` (non-explicit).
- Name/ID search works through the WinGet CLI:
  - `winget search --source msstore --query "Windows Terminal" --disable-interactivity` → `Windows Terminal 9N0DX20HK701 Unknown`, `Windows Terminal Preview 9N8G5RFZ9XK3 Unknown` (~1.1–1.9 s; one transient failure noted above).
  - `winget search --source msstore --query "Microsoft To Do"` → `Microsoft To Do: Lists, Tasks & Reminders 9NBLGGH5R558 Unknown`.
  - `winget search --source msstore --query 9NBLGGH4NNS1` → `App Installer 9NBLGGH4NNS1 Unknown`.
  - `winget search --source msstore --query Spotify` → “No package found matching input criteria.” (`-1978335212`) in ~0.9 s — likely region/availability dependent (host culture `zh-CN`).
- Details `winget show --source msstore --id 9N0DX20HK701 --exact --disable-interactivity` (~1.2–2.1 s): Publisher `Microsoft Corporation`, Publisher Url/Support Url, Description, `License: ms-windows-store://pdp/?ProductId=9N0DX20HK701`, Privacy Url, Copyright, `Agreements: Category: Developer tools; Pricing: Free; Free Trial: No; Terms of Transaction: https://aka.ms/microsoft-store-terms-of-transaction; Seizure Warning: …; Store License Terms: https://aka.ms/microsoft-store-license`, `Installer: Installer Type: msstore; Store Product Id: 9N0DX20HK701; Offline Distribution Supported: true`. **Version is `Unknown`** (even in `show`); no installer URL/hash is exposed.
- Inventory: `winget list --source msstore --disable-interactivity` returned “No installed package found matching input criteria.” (rc 0) although 85 Store-signed Appx packages are present on the host (`Get-AppxPackage | Where-Object SignatureKind -eq Store`). Inventory/identity correlation for Store apps is therefore **not demonstrated**; no installed Store app was observed through this command.
- Terms/account/region: no agreement prompt appeared during these read-only calls (host source agreement state is unknown and `--accept-source-agreements` was not passed). Region-dependent results were observed (Spotify absent under `zh-CN`). Install/update/uninstall semantics, entitlement/account prompts, free vs paid behavior and paid/licensed handling were **not tested** (mutations are out of bounds on the host).

## Capability matrix (observed in M0)

| Capability | WinGet community | Scoop | Microsoft Store (`msstore` via winget) |
|---|---|---|---|
| Manager/source detected | Yes, winget v1.30.320 + source `winget` | Missing on host; detection paths desk-verified from source (`scoop` on PATH, `%USERPROFILE%\scoop`) | Source configured; read-only queries work |
| Source enumeration | Yes (3 sources) | Desk-verified: `<root>\buckets\<name>\bucket\*.json`; live unknown | Yes (via winget sources) |
| Exact package search | Yes, ~0.6 s cold / ~0.18 s warm | Desk-verified: manifest filename lookup (`<app>.json`); live unknown | Yes by name/product ID; version `Unknown` ~1–2 s |
| Query search | Yes, ~0.25 s, returns all matches | Desk-verified: `scoop list [query]` / JSON manifest scan; live unknown | Yes (region-dependent availability) |
| Details | Rich: version, publisher, description, license, tags, installer URL/SHA256/type/date, release notes | Desk-verified: JSON manifest fields (version, license, arch URL/SHA256, scripts); live unknown | Publisher, description, category, pricing (`Free`), terms links, Product ID; no version/installer hash |
| Inventory | Yes: 104 entries, ~3.4 s, with available update | Desk-verified: `<root>\apps\<app>\<version>\` + `scoop-install.json`, `current\manifest.json`; live unknown | Command succeeds but returned no installed packages despite Store-signed apps present → correlation unverified |
| Install / update / uninstall | Not tested (read-only) | Not tested (read-only; not installed) | Not tested |
| Structured API | CLI verified; COM/WinRT + PowerShell module unverified/absent | Local JSON manifests + `scoop export` JSON (desk-verified); live unknown | same WinGet transport; Store-specific limitations unverified |

## Chosen integration route (proposed for M1)

- **WinGet transport:** start M1 with a small feasibility spike for the official WinGet COM/WinRT API (`Microsoft.Management.Deployment`) or the official `Microsoft.WinGet.Client` PowerShell module through a fixed, audited script with safe parameter passing. The CLI is a **narrowly scoped fallback only** — it lacks a structured output mode in the verified version and prints localized text, so any CLI adapter must force a stable locale (`--output-locale`), pass `--disable-interactivity`, mask/localize nothing ad hoc, isolate parsing behind a tested adapter, map exit codes explicitly and never depend on an undocumented `--json` flag. Whichever interface is validated first must be covered by fixture tests and verified against App Installer 1.30.319.0.
- **Microsoft Store:** use the same WinGet transport, exposing Store-specific unsupported states (unknown version, no installer metadata, region/entitlement/account restrictions). The approved contract is eligible free-app discovery/install/update/uninstall; M0 observed only read-only discovery/details, so inventory correlation and mutation support remain gaps to validate in an authorized VM. Do not build a Store-wide catalog enumeration endpoint; searches must be on demand.
- **Scoop:** read local bucket manifests (JSON) and installed metadata (`apps\<app>\<version>\scoop-install.json`, `current\manifest.json`) directly, and use `scoop export` JSON when the CLI is needed; validate all of it in an authorized VM with Scoop installed before shipping (the desk spike is source-verified only). Missing-manager handling is a first-class state; no silent installation, no `scoop install`, no bucket add without explicit trust decision.

## Unsafe and elevation boundaries

- No `unsafe` code in the application (`unsafe_code = "deny"`); no elevation; read-only probes ran as a normal user.
- Never pass untrusted identifiers through a shell; use validated argument vectors or fixed audited scripts with safe parameter passing.
- All real mutating tests (install/update/uninstall, manager setup) require an authorized disposable Windows VM; none were performed in M0.
