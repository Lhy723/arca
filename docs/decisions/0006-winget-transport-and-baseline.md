# 0006 — M1 WinGet transport, Windows baseline, and host-state record

- Status: Accepted for M1 (transport); Windows baseline provisional; verification owed
- Date: 2026-12-16

## Context

M0 verified two WinGet access paths and left one decision open: how M1 should talk to WinGet. It also left Q05 (minimum supported Windows 11 build) unresolved and changed the developer host (Scoop installed per-user, module loaded from a temp folder). This ADR closes the transport decision, records a provisional baseline, and records the host changes so they are not forgotten.

## Decision — WinGet transport

**Use `winget.exe` as the only default WinGet transport in M1.** The official `Microsoft.WinGet.Client` PowerShell module is not a shipping dependency and direct WinRT/COM binding is deferred.

Why, from M0 measurements:

| Evidence | CLI | `Microsoft.WinGet.Client` module |
|---|---|---|
| Catalog search (query) | ~0.23–0.25 s | ~2.7 s (449 objects) |
| Exact search | ~0.18 s | ~0.16–0.38 s |
| Details (publisher, description, license, installer URL/SHA256) | Full via `winget show` | **Not exposed** — objects carry only Id, Name, Version, AvailableVersions, Source, IsUpdateAvailable |
| Installed inventory | 104 rows ~3.4 s | 240 rows ~0.47 s (89 `winget` + 151 blank-source ARP) |
| Availability | Ships with App Installer | Not installed by default; M0 imported it from an extracted PSGallery nupkg |
| Store inventory | Returns nothing (known upstream limitation) | `-Source msstore` returned 253 blank-source rows — inconsistent with CLI |

Rules that come with this decision:

1. Pin arguments: `--disable-interactivity`, `--source <id>`, and `--output-locale en-US` (host is `zh-CN`; CLI text is localized and redirected output came back as CP936/gb2312).
2. Parse only documented, labeled CLI structures (`search`/`list` table columns, `show` field labels), behind a tested adapter with fixtures per App Installer version. Never rely on an undocumented `--json` flag.
3. Map exit codes explicitly. Only two are classified so far: `0` success and `-1978335212` no package found; one transient msstore failure (`-1978335230`) was observed and must be retried/quarantined rather than misreported.
4. Never pass `--accept-source-agreements` or accept terms/agreements on the user's behalf.
5. Re-open this decision only on a documented trigger: CLI parsing breaks across supported App Installer versions/locales, inventory latency becomes user-visible after caching, or a required field (e.g. Store identity correlation) cannot be obtained from CLI plus platform APIs. Direct COM/WinRT binding and the official module stay evaluated options behind that trigger.
6. Store inventory should also be observed through the Windows package-management APIs (`Get-AppxPackage` / `PackageManager`, read-only) because `winget list --source msstore` is a known upstream gap ([winget-cli#1562](https://github.com/microsoft/winget-cli/issues/1562), [#5744](https://github.com/microsoft/winget-cli/issues/5744), [#4445](https://github.com/microsoft/winget-cli/issues/4445)). Correlating Appx package family names to Store product IDs remains unverified and is an M1/M2 task.

## Decision — Windows baseline (provisional)

- Target remains **Windows 11 x64**; ARM64 stays out of the first release.
- Provisional minimum build: **22000 (Windows 11 21H2)** with Solid background guaranteed. Upstream GPUI applies Acrylic (`Blurred`) when the build supports the accent API (>= 17763 observed in `gpui_platform_windows`) and Mica only for >= 22621 (`DWMSBT_MAINWINDOW`). Arca therefore plans Solid + Acrylic on 22000–22620, Solid + Acrylic + Mica from 22621.
- **Unverified:** only build 26300 was tested. Verification matrix still owed: 22000, 22621/22631, 26100+, Remote Desktop sessions, Windows "transparency effects" off, contrast with light/dark themes and non-default wallpapers, and no-GPU/fallback rendering. Until that matrix exists, Q05 stays open and the M0 gate stays unverified for that item.

## Maintainer decision — no VM available (2026-12-16)

- The maintainer stated that no Windows VM exists and VM verification is not to be performed.
- Consequence: the VM-dependent items stay **unverified and recorded as accepted risk for development only** — Q05 build matrix, guided-setup VM runs, M0/M1 mutation gates, store entitlement/install semantics. They are not silently checked off and remain release gates.
- Development continues with read-only code and fixtures on the host; mutation-capable code paths may be written but must not be exercised on the host.

## Host-state record (developer machine, authorized)

- 2026-12-16, after explicit user authorization (`我授权`): Scoop `v0.6.0` installed per-user from the official installer to `C:\Users\87390\scoop`; one `HKCU` `PATH` entry (`...\scoop\shims`) added by the installer. No admin elevation, no machine-wide setting, no execution-policy change (CurrentUser was already `RemoteSigned`).
- Rollback: delete `C:\Users\87390\scoop` and remove the `shims` entry from the user `PATH` (or `scoop uninstall scoop`).
- `Microsoft.WinGet.Client` 1.30.320 was **not installed**: its nupkg was downloaded to `.tmp/setup/wgclient` and imported from there. Nothing was added to the user's module path.
- `.tmp/setup/` and `.tmp/spikes/` hold probe scripts/logs and are git-ignored.

## Consequences

- M1 can start on the WinGet slice without a PowerShell module prerequisite; the adapter contract is CLI-based and fully fixture-testable.
- In CLI mode, M1 must demonstrate stable parsing of localized-host output by forcing `en-US` and validating each field; any drift fails loudly instead of guessing.
- Store support remains limited to what WinGet exposes; inventory correlation is explicitly out of M1 scope unless the Appx-based route is proven in the VM.
- The Windows build matrix and the Scoop VM re-verification are the two remaining M0 verification debts.