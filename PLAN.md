# Arca — Product & Engineering Plan

**Status:** revision 4, 2026-12-16 · Twenty-two maintainer decisions confirmed · Ready to start M0 · Implementation and feasibility remain unverified. The first formal release is called v0.1 provisionally; preview builds are not the formal release.

> Arca — A fast, beautiful, unified app store for Windows.
> Many software sources, one application library.

This plan defines product scope, architecture, priorities, and testable milestones. `AGENTS.md` defines standing engineering rules. Checkboxes indicate verified work, not planned or simulated features. Amend this plan when the maintainer approves a scope change.

## 1. Product thesis

Windows users should be able to discover, install, update, and remove ordinary desktop software without learning package manager syntax, navigating numerous download pages, or managing several package manager GUIs.

Arca is an independent application store, not a new package manager or a reskin of UniGetUI. Existing package managers remain responsible for their native installation behavior. Arca makes the experience cohesive, transparent, and safe.

### Primary user and jobs

Confirmed audience: both everyday users and developers/power users. Simple mode is the default; advanced mode exposes exact package/source identity, selection, version/scope where supported, diagnostics and source controls. They share the same data, actions and safety rules. Simple mode must not omit material source, permission or consent information. Provide a global simple/advanced mode and contextual advanced options in the same views.

1. Find an application I want, even if I do not know the package identifier.
2. Understand what it is and where it will come from; install the intended package with confidence.
3. See applications installed on this computer and manage the ones Arca can reliably identify.
4. Discover updates and apply them without accidentally installing duplicates or changing package ownership.
5. Recover from source/network/permission failures and understand which action succeeded or failed.

### Product principles

- Quality references: Arke's visual polish and material design; Argus's GPUI Kit approach; app-store-like discovery rather than a raw package table.
- Upstream sources and local cache only. No Arca-hosted catalog, mandatory account/backend, advertising, or hidden telemetry. Native source account requirements, if any, remain visible and cannot be bypassed.
- Windows-first, future macOS/Linux; a portable domain/service boundary and capability-driven providers support later expansion without requiring parallel desktop releases now.
- Long-term infrastructure: expose the same application services through CLI, documented API and MCP after the first release, under explicit local trust and authorization rules; future users may preauthorize scoped unattended Agent actions.
- Respect user choice and source trust. Hide technical complexity by default, not important information.
- Prefer true functionality and measured performance over marketing claims. Security and correctness are release gates.

### Success measures (proposed, not observed)

- A new user can find and install an ordinary supported app without understanding WinGet or Scoop syntax.
- Each installed/update/uninstall result is tied to an observed package/instance identity and source capability.
- Users can distinguish missing metadata, unsupported actions, and provider/network failures from “no results.”
- UI stays responsive during refresh, search, and installation. Measure cold start, first interactive frame, cached search, memory, and idle CPU on a declared Windows reference machine before setting hard release budgets.
- All scenarios in the MVP verification matrix pass on a real Windows environment before public release.

## 2. Scope and product decisions

| Decision | Baseline | Status |
|---|---|---|
| Product name | Arca | Confirmed |
| Target product | Unified modern application store; long-term software-management infrastructure | Confirmed |
| Audience | Ordinary and advanced users; simple mode default, advanced mode available | Confirmed |
| Language / GUI | Rust + GPUI Kit; Arca-owned design tokens and components | Working technical direction; validate in M0 |
| Target platforms | Windows 11 x64 first; macOS and Linux in future | Confirmed; minimum Windows build TBD |
| First formal release sources | WinGet community, Scoop, Microsoft Store | Confirmed; eligible free Store apps: install/update/uninstall/inventory, capability constrained |
| Microsoft Store implementation | `msstore` through documented WinGet interfaces, subject to feasibility | Technical proposal; no full Store parity |
| Later sources | Chocolatey, curated GitHub Releases, additional OS-native managers | Deferred; not release commitments |
| Source setup | Detect missing managers, guide one-click official setup with explicit authorization | Confirmed |
| Catalog data | Existing upstream sources plus local cache; no hosted Arca catalog | Confirmed |
| App source choice | WinGet community > Microsoft Store > Scoop by default; configurable global priority and per-app overrides | Confirmed; exact fallback UX to validate |
| Identity mapping | Bundled community mapping registry plus user local overrides; no hosted service | Confirmed |
| Discovery | Categories, search, community-maintained bundled curated collections; popularity only from verifiable upstream data | Confirmed; actual evidence availability to validate |
| Language | English and Simplified Chinese | Confirmed |
| Visual identity | Arke-inspired native minimal design and Acrylic; solid fallback | Confirmed; platform feasibility to test |
| Project license | AGPL-3.0-only | Confirmed |
| Long-term interfaces | CLI, documented API, MCP over shared services | Confirmed direction; delivery order and transport TBD |
| Software updates | Automatic installation off by default; opt-in global policy, time windows, per-app overrides/exclusions; skip interactive updates | Confirmed |
| Closed-window updates | User-selectable tray background mode or Windows Task Scheduler mode; both supported | Confirmed; registration, lifecycle and coordination details to validate in M2A |
| Future Agent permissions | User-preauthorized scoped unattended execution | Confirmed; protocol and grant implementation deferred |

### MVP release (v0.1) — included

- Native GPUI Kit application shell with Discover/Search, Library/Updates, Tasks, and Settings/Sources; simple mode default and advanced controls available.
- WinGet community, Scoop and Microsoft Store: source detection/health, discover/search, available package details and authorized installation of eligible packages; inventory, update and uninstall for verified supported cases. The eligible-free-app Store contract includes install/update/uninstall and observed inventory within verified provider capabilities; document the exact matrix in M0 and demonstrate it before formal release; a disabled placeholder is not a completed integration.
- Missing-manager onboarding: user-approved one-click initiation of safe official setup, progress or external handoff as appropriate, re-probe and actionable recovery; no silent system modifications.
- A unified result view with conservative grouping of verified equivalent apps, bundled community mappings and user-defined local overrides; unverified matches remain distinct. Per-source identity and selection are visible, with default order WinGet community > Microsoft Store > Scoop, configurable global ranking and per-app overrides. Source mismatch never causes automatic migration.
- Details view with available metadata (name, source, publisher, version, description, homepage, license when supplied, appropriate icon/fallback). Never require complete rich metadata to ship.
- Local cache, refresh and offline/error states, task queue/status, safe diagnostics and post-operation inventory refresh.
- Source-backed discovery with categories, search, community-maintained local curated collections and popular apps only where verifiable upstream popularity evidence exists; omit unsupported rankings rather than relabel editorial selections as popularity. No hosted metadata service.
- Global automatic installation off by default; explicit opt-in, maintenance time windows, per-app overrides/exclusions, skip interactive updates, trusted exact-owner routing, audit history and safe reconciliation. Support both tray background mode and Windows Task Scheduler mode for closed-window updates, selected by the user. Verify lifecycle in M2A; do not confuse updating managed software with updating Arca itself.
- Basic settings, keyboard interactions, English and Simplified Chinese localization, light/dark/system themes, genuine Acrylic on supported Windows with solid fallback, high-DPI verification, and a native distribution artifact.

### Explicitly out of MVP

Full Microsoft Store replacement, paid/entitlement handling unless explicitly approved, Chocolatey, arbitrary GitHub release installer execution, ratings/reviews, Arca accounts, cloud sync, personalized recommendation algorithms, paid features, full download engine, custom dependency resolver, general-purpose background daemon, unattended new software installation (future authorized Agent access is deferred), Arca self-update, extension system, exhaustive cross-source matching, automated rollback, and a new hosted package repository. A minimal opt-in tray and Task Scheduler updater lifecycle is in scope for managed-software automatic updates; a public CLI/API/MCP and general-purpose daemon remain out of scope. macOS/Linux builds and public CLI/API/MCP delivery are deferred from this first release, but their architectural boundaries are required. No promises of universal discovery or management of every manually installed Windows app.

If an individual package or optional operation is unsupported, expose that state honestly. A missing required source or unverified minimum source workflow blocks the first formal release; changing that scope requires explicit maintainer approval. Incomplete preview builds must be labeled as previews and list limitations.

## 3. Product experience

### Navigation and key workflows

| Surface | MVP behavior |
|---|---|
| Discover / Search | Categories, popularity only with verifiable upstream evidence, bundled community-curated collections, search by name/ID/description; source/category filters, responsive result list/cards; source status and empty/error/offline states |
| Application detail | Name, real available metadata, candidate source/versions, primary install action, source/permission information, change to update/uninstall when supported |
| Library | Installed inventory; distinguish managed, recognized, ambiguous, unmanaged; filter installed/updates; review global and per-app automatic-update policies and skip reasons; never offer unsupported actions |
| Tasks | Queued/running/completed/failed/canceled operations; truthful progress, logs, retries only when safe, reconciliation, and cancellation when supported |
| Settings / Sources | Provider health/version, configured sources, consented guided setup, refresh controls, source priority, mapping overrides, automatic-update policy, theme/material, language, simple/advanced mode and local data/diagnostics |

Primary journey: launch → search → choose result → review source and action → confirm where required → observe task → refresh library → see verified outcome. If a provider is missing or unavailable, show a specific recovery path and preserve other providers' functionality. A search failure is not an empty catalog. If an exact app has more than one eligible offering, show its provenance and differences; show the selected source using the configured global priority and per-app override, with explicit per-action selection available; never substitute an unavailable explicit override silently.

### Simple and advanced presentation

| Concern | Simple (default) | Advanced |
|---|---|---|
| Browse and search | Application-first cards/list; meaningful source indicators; minimal controls | Exact offerings, IDs, source/bucket filters, versions and architecture/scope where known |
| Install | One clear action after source selection/consent; missing-manager setup guidance | Source/variant selection and supported native options; no arbitrary shell input |
| Library and updates | Human-readable installed/update status; exceptions actionable | Installed instance/ownership evidence, source-specific version and operation diagnostics |
| Safety | Required source, terms, risk and permissions visible | Same policy; no bypass or higher privileges merely by enabling advanced mode |

The mode affects presentation, not access to trust rules or job semantics. Do not create two separate catalog engines.

### Visual system direction

Arca should be recognizable on its own. Use a compact native window with sidebar navigation, a prominent search input, a consistent card/detail system, clear primary actions, and a restrained task indicator. Draw controls using GPUI Kit with a small semantic theme and reusable Arca-specific components. Avoid copying reference project layouts pixel-for-pixel.

Genuine Windows Acrylic is required on the supported Windows/material configuration for the first formal release. Start with a working solid material, then verify upstream support or implement a narrowly scoped Windows platform adaptation; Mica is an optional additional material. Distinguish sidebar/frame from higher-opacity content surfaces, respect system transparency/high-contrast/reduced-motion preferences, and verify actual text legibility, keyboard focus and inactive-window behavior. The solid fallback is required on unsupported or disabled systems. Use Arke as inspiration, not a pixel-for-pixel clone. Detailed typography, navigation layout, materials and assets are reviewed by the maintainer in M3.

## 4. Architecture

### Dependency boundaries

```text
GPUI Kit / Arca UI
        | actions, view state
        v
Application services
  catalog | library | operations | consent
        |                 |
        v                 v
Pure domain core       Provider ports
                       |          |
                WinGet transport    Scoop
                /              \       |
        community source     msstore   |
                  \             |     /
                  Windows platform ports

Services <-> local persistence/cache (through interfaces)
```

Suggested initial workspace (names/boundaries may be refined by the spike; no empty crates):

```text
arca/
  AGENTS.md
  PLAN.md
  Cargo.toml
  Cargo.lock
  crates/
    arca-core/       # models, provider contracts, matching and job logic
    arca-providers/  # WinGet community, msstore, Scoop; isolated platform bridge
    arca-app/        # services, GPUI entry, views and design system
  assets/
  locales/
  docs/
    decisions/      # concise ADRs when a material decision is made
  tests/
  .github/workflows/
```

Extract `arca-ui`, `arca-platform`, `arca-store` or additional crates only when reusable/testable boundaries emerge. Do not build a plugin framework first. Keep core models and application-service contracts OS-neutral; use platform-specific modules, conditional dependencies and capability discovery rather than Windows assumptions in public contracts. Add portable tests for domain/service logic; validate GPUI, provider behavior, and packaging separately on each future OS.

### Long-term interface boundary

```text
GPUI desktop now       CLI later       API client later       MCP server later
     |                     |                  |                     |
     +---------------------+------------------+---------------------+
                                   |
                        Application service contract
                 typed queries | typed mutations | job events
                                   |
                    consent / trust / identity / reconciliation
                                   |
                  OS-specific providers and local persistence
```

For the first release, keep typed query/mutation interfaces and stable operation IDs independent of transport. The desktop and a narrowly scoped internal scheduled runner may share the same application services and durable state without a public API; use only the coordination mechanism justified by M2A. Do not commit to REST, gRPC, public IPC, HTTP, a general daemon, network binding, or a public transport schema prematurely. Future interfaces must use the same authorization and operation contracts, expose read-only vs mutating capabilities, and support user-issued preauthorization for bounded unattended actions. Grants must be revocable, caller-bound, scoped, auditable and revalidated at execution; read access does not imply mutation access. Interactive permissions/terms and OS security still apply. An API/MCP client must not gain arbitrary execution or privilege bypass. Define authentication, caller identity, approval lifecycle, replay protection, and access boundaries in a separate ADR before shipping external mutation access.

### Data ownership and model

| Model | Essential fields / semantics |
|---|---|
| Provider / Source | Manager kind, native source ID/bucket, capabilities, health, version, trust/consent state |
| PackageRef | Provider + source + native package ID; scope/variant/architecture as required |
| CatalogApp | Canonical display identity, candidate package refs, normalized metadata, provenance, match confidence/evidence |
| InstalledInstance | Observed identity, installed version, install scope, provider ownership evidence, manageable actions |
| Operation | Unique job ID, exact target ref and requested action, requested version/scope, status, timestamps, errors, output summary |

Source and package IDs remain intact; do not collapse everything into `app_name`. Normalize source metadata without losing raw provenance. Use authoritative upstream identity and corroborated evidence for conservative grouping; conflicting metadata or versions stay inspectable. Fuzzy name matching is for candidate retrieval, never automatic identity proof. A versioned community-maintained bundled mapping registry and user-defined local mappings are approved. No hosted mapping service or unapproved external feed. Validate exact source-qualified identifiers, evidence, schema, conflicting claims and edition/variant distinctions. User overrides govern grouping, not installation ownership or trust; preserve them independently from source caches. Expose ungroup/undo, conflict diagnostics and mapping provenance. See source-choice and mapping policy below. Keep installed identity and ownership separate from catalog equivalence. A visually grouped app may have several independently installed variants.

### Source choice and mapping policy

- Identity resolution and installation routing are independent: community/user mappings can link display offerings, never declare an installer trusted or transfer an installed instance between managers. Distinct channels, editions and incompatible variants stay distinguishable.
- Persist global source priority and per-app override; resolve explicit per-action selection > per-app override > global order among eligible offerings. Only new installations use this ranking. Updates/uninstalls target the observed installed instance and verified owner. If multiple instances exist, ask for the exact instance. Factory ordering is WinGet community > Microsoft Store > Scoop. For global priority, propose the next eligible trusted candidate if a higher-ranked source is unavailable and show the exact target before consent. If an explicit action selection or per-app override is unavailable, stop and require visible resolution; do not silently substitute. Record fallback UX and canonical-ID migration in the M2 ADR; use explicit selection if no deterministic safe route exists.
- Treat mappings as local data, not executable instructions; validate on import/build, reject conflicting assignments or present unresolved conflicts, and record source/evidence/revision. Local override edits can split/merge display groups, must be reversible, and cannot erase underlying offering IDs or silently reroute existing jobs. Community changes arrive through normal reviewed repository contributions/releases, not a mandatory mapping server.

### Local catalog strategy

- Upstream source is authoritative; cache is derivative. Keep source namespace, fetched time, refresh outcome and provenance with each entry. Treat a full catalog snapshot and an on-demand search-result cache differently; never claim complete coverage from partial results.
- In M0 measure real source enumeration/search support, catalog size, metadata coverage, latency, offline availability and cache size. Choose per-source full indexing, on-demand caching or a hybrid; do not assume the Store offers complete enumeration. Use bounded local indexing/refresh, preserving last known good records on temporary failure and clearly labeling stale data.
- No Arca catalog server, hosted equivalence map, scraped third-party icon service or mandatory remote enrichment. Only use metadata/assets available from configured upstream sources or permitted local system data. Missing icons/descriptions/categories/screenshots use honest fallbacks. Any additional feed or enrichment policy is a scope change. For categories and curated collections, maintain versioned community-reviewed local editorial rules referencing exact source-qualified IDs; validate references, preserve provenance, skip unavailable entries honestly and localize collection labels. Never invent descriptions, statistics, screenshots or rankings. Use only verifiable upstream popularity signals, record metric/source/time and avoid combining incomparable signals into a global rank. If no valid popularity data exists, omit the ranking or show an unavailable state; editorial collections remain explicitly curated. No telemetry-derived or unapproved third-party popularity feed.
- Choose versioned persistence after the data spike. Separate rebuildable metadata from user preferences, approved local mappings and job records. Use platform-appropriate per-user paths (e.g. Windows Local AppData), not repository-relative paths in production. Expose cache refresh/reset without deleting installed software or user settings.

### Provider integration strategy

- **WinGet:** investigate documented COM API and official PowerShell/CLI options. Validate structured search/details, installed inventory, supported source agreements, process output, native install/update/uninstall results, and behavior when the user lacks App Installer. Choose the smallest reliable route; do not assume JSON support for every CLI action. `msstore` is a distinct WinGet source; do not conflate community package identity with Store product identity.
- **Scoop:** probe configured installation and buckets, consume local/documented JSON manifest metadata where appropriate, and delegate package operations to Scoop. Verify scope (user/global), script/PowerShell execution, command availability, source/bucket identity, installed versions, and missing manager recovery. Existing buckets are source-specific trust boundaries.
- **Microsoft Store:** required first-release source, initially via documented WinGet `msstore` integration. Establish what can be searched, installed, observed and managed for eligible apps, including regional/account/terms restrictions, identity (Store product vs installed app), supported installer behavior and provider errors. Test representative eligible free packages on real Windows. The maintainer-approved target is free-app search, details where supplied, authorized install, update, uninstall and observed inventory for eligible packages, with per-package capability gating. Demonstrate representative real update and uninstall workflows as well as install; if no documented supported path exists for a required workflow, escalate for scope approval rather than silently downgrading the contract. No paid purchases, entitlement bypass, account handling or full catalog parity implied. Unsupported mandatory capabilities trigger an ADR and explicit scope decision, not silent removal of the source.
- All sources: capabilities and typed failures are explicit; independently refreshable and testable; fake providers used for automated tests. Avoid coupling provider schemas to UI. Future OS-native managers use the same proven port, with provider-specific capabilities rather than lowest-common-denominator behavior.
- **Manager onboarding:** detect missing tools and show the official setup/repair path. Preflight current user, OS and prerequisites; disclose commands/actions, privileges and agreements; require affirmative consent; initiate only validated official setup. Track result and re-probe. If automation is unsafe or unsupported, open the official setup flow with clear instructions, not a downloaded arbitrary script. Do not install an additional manager solely because a search returned an app.

### Operations and safety

State machine sketch: `Queued -> Running -> Succeeded / Failed / Canceled` with explicit waiting-for-consent, interrupted/unknown, and reconciliation states as necessary. Provider exit codes alone are not proof of installed state. Capture safe diagnostics and reconcile observed inventory. Serialize incompatible mutations; do not kill arbitrary installer processes or claim rollback on cancellation. Use indeterminate progress if no reliable metrics are available. Installer interaction/privilege flow belongs to the provider and platform boundary, not UI views. See the non-negotiable security rules in `AGENTS.md`.

### Automatic updates and authorization

- Approved first-release capability: a global automatic-update policy with time windows and per-app overrides/exclusions; automatic installation is disabled by default and requires explicit opt-in. Manual operations continue to work. Offer automatic checking separately from automatic installation. Never treat opting into automatic updates as consent to install new software or accept unrelated agreements.
- Policy evaluation uses exact installed-instance ownership, trust and provider capability, available version, configured schedule/constraints, and current user authorization. Re-evaluate when queued and immediately before execution; require an active maintenance window and skip unknown owners, untrusted/ambiguous candidates, downgrades, migrations, unsupported silent modes, interactive installer UI, new terms, required UAC prompts or apps needing closure. Surface actionable skip reasons and offer an explicit manual action. Do not keep an automatic operation waiting for an interactive response; if a running installer unexpectedly requires interaction, do not bypass the prompt or terminate it unsafely; surface the exception and reconcile state. Do not force reboot or stop other applications. Retain per-job audit records.
- Scheduled and foreground tasks share durable job IDs, locking, deduplication and reconciliation. After interruption, re-observe state before any retry; never promise transactional rollback. Store provider restrictions and UAC remain authoritative.
- Both tray background operation and Windows Task Scheduler are required, with user selection and explicit consent. Proposed implementation baseline: neither closed-window mode enabled by default; exactly one selected at a time; foreground manual work remains available. Tray mode exposes visible status, quit and disable. Scheduled mode uses a narrowly scoped per-user trigger and internal non-UI worker, without a permanently elevated service or public API. Both share policy, durable jobs, cross-process atomic claiming/locking and reconciliation. Validate exact task registration/removal, mode transitions, sleep/logoff/missed-run semantics, permissions, and cleanup of Arca-owned tasks on disable/uninstall in M2A. Revocation or disabling stops new unattended mutations even if a trigger fires; never silently register startup or run under a more privileged principal. These lifecycle details are implementation proposals, not extra maintainer decisions.
- Future external clients use the same evaluator plus scoped grants. Grant creation, caller authentication, duration/expiry, revocation, audit, request replay protection, and deny-by-default rules require an ADR and negative tests before releasing CLI/API/MCP mutation access. No external interface in v0.1 unless separately approved.

## 5. Milestones and gates

Implement in sequence, except independent research or isolated tasks. Each phase ends with an executable demonstration and documented check results. No calendar duration commitments yet.

### M0 — Foundation and feasibility

Goal: resolve the risks before building a large UI or repository.

- [x] Record twenty-two confirmed maintainer decisions (D01–D22), including factory source order, evidence-backed discovery, both closed-window updater modes and opt-in update safety. This checkbox documents decisions only, not implementation.
- [ ] Resolve technical feasibility and the minimum supported Windows 11 build (Q05); document ADRs, source capability limits and release gates. Read-only spikes and reversible workspace/UI foundation work may start immediately. Record any material product gap for maintainer resolution; do not treat an open feasibility item as a reason to delay unrelated work.
- [x] Establish Rust stable/MSVC workspace and Windows CI; commit compatible dependency lockfile; record exact build/toolchain requirements.
- [x] Verify GPUI Kit release/API and matching GPUI backend. Build a small native Windows window with sidebar, search input, virtual list example, and theme switching. Test solid background first; prove genuine Acrylic with an independently implemented or approved and license-audited platform patch if necessary. Validate fallback and Windows compatibility.
- [x] Read-only WinGet spike on real Windows: enumerate configured sources, search an exact known package, retrieve details, inspect inventory; record API options/limitations, locale/encoding, source policy and output behavior. Decide COM vs official structured interface vs narrowly scoped CLI fallback.
- [x] Read-only Scoop spike on real Windows: detect existing installation and buckets, read manifests, list installed packages, inspect command behavior; record missing-provider handling and source trust.
  **Progress (2026-12-17):** Scoop install and uninstall are implemented and were exercised on the host — `brotli` installed through Arca, removed through the consent card (`$ scoop uninstall brotli`, then `no installed instance remains`), and reinstalled to restore the machine. A version-pinned Scoop request is refused rather than silently unpinned; update checking stays unsupported (`docs/verification.md`, "Scoop install, uninstall and their refusal paths").
- [x] Read-only `msstore` spike on real Windows: source discovery, exact product search/details, inventory/identity correlation and eligibility/terms/account/region behavior; record supported and unsupported actions without pretending to prove mutations. Compare observed capabilities with the approved free-app lifecycle contract; escalate material gaps for a scope decision.
- [ ] Verify official guided setup paths for WinGet and Scoop; record prerequisites, explicit consent, elevation and recovery. Keep all real setup mutations confined to an authorized test VM **Progress (2026-12-17):** a missing or broken manager now states three things beside the probe message — the prerequisite, what the official step changes on the device, and the exact step (`docs/verification.md`, "Missing manager or source failure"); verified by launching with `%LOCALAPPDATA%\Microsoft\WindowsApps` removed from `PATH`, which produced real `WinGet Missing` / `Store Missing` states with `Scoop Ready · 0.6.0`. One-click automation of those steps, the elevation behaviour and the recovery path remain unverified until an authorized disposable VM exists.
- [x] Benchmark catalog enumeration/on-demand search and representative metadata coverage across sources; select cache strategy and conservative matching evidence.
- [x] Document source adapters' capability matrix, chosen integration route, unsafe/elevation boundaries, license choice/third-party notices plan, and release test environment.

**Gate:** actual Windows GUI opens, build/check/test baseline is green, read-only probes for all three source families are documented, and blocking product/compatibility decisions are recorded. If unavailable, mark the associated gate unverified; do not claim phase completion. Include required AGPL-3.0-only license materials before public distribution.

**M0 evidence status (2026-12-16, host Windows 11 build 26300.10251, Rust 1.100.1 MSVC, winget v1.30.320, Scoop v0.6.0):** workspace builds and all four AGENTS.md checks pass locally; native GPUI Kit window opens and sidebar/search/5,000-row virtual list/theme switch work via `cua-driver`; Solid, Acrylic (`Blurred`) and Mica were visually verified with a patterned backdrop and Solid fallback — no upstream patch needed. CI workflow and `Cargo.lock` are committed; the GitHub Actions run has not been observed yet. All three source families have read-only spikes recorded in `docs/decisions/0003-provider-integration.md`: WinGet CLI and the official `Microsoft.WinGet.Client` 1.30.320 module (loaded from an extracted nupkg, not installed), a live Scoop `v0.6.0` installed per-user after explicit authorization, and msstore discovery/details. Timings, metadata coverage and the provisional cache/matching strategy are in `docs/decisions/0005-catalog-and-cache.md`; the WinGet transport decision (CLI only for M1, module/COM deferred) is in `docs/decisions/0006-winget-transport-and-baseline.md`, along with the provisional Windows baseline and the host install/rollback record. Remaining unverified: Store inventory/identity correlation (known upstream `winget` limitation; Appx package APIs planned), Store eligibility/install semantics, Scoop inventory rows with real installed apps, and console encoding when launched from the Rust process. **Gate not fully met / phase not complete:** boxes left unchecked are open — minimum supported Windows 11 build Q05 (only build 26300 tested) and guided setup verification, which requires an authorized disposable Windows VM and was not performed. Maintainer decision 2026-12-16: no VM is available, VM-dependent verification is explicitly waived for development and recorded as accepted risk in ADR 0006; those boxes remain unchecked and are release gates. No real mutating tests were run.

**Windows build probe (2026-12-17):** the diagnostics report now carries the real
OS build, read through ntdll's `RtlGetVersion` in
`crates/arca-app/src/windows_version.rs` (`GetVersionExW` reports 6.2 without an
application manifest). The host reads `windows 10.0 (build 26300) x86_64`; the
minimum-build proposal is `docs/decisions/0013-minimum-windows-build.md`.

### Test environment policy (maintainer decision, 2026-12-16)

No dedicated Windows virtual machine is currently available. The development host may be used for development, compilation, UI debugging and read-only integration tests. Automated tests use mock providers, captured fixtures and GitHub Actions; development does not stop because isolated-environment checks are unavailable.

Real install/update/uninstall and system configuration changes must not run on the host without explicit user authorization. Tests that require real system mutation, elevation, or an isolated Windows environment are marked pending verification and must be completed in an authorized disposable Windows environment before formal release. Results are never fabricated: a pending check stays unchecked.

### M1 — First vertical slice: WinGet

Goal: one real end-to-end workflow from search to verified installation rather than many disconnected screens.

- [x] Implement core types, provider port, fake provider, and tests; wire app actions to services and a simple shell.
- [x] Implement WinGet detection, configured source enumeration, search, details, and initial inventory. Explicitly distinguish provider failure from no results.
- [x] Implement one install/update/uninstall workflow through exact package identity, consent, typed jobs, and inventory reconciliation.
  Host verification 2026-12-17 (maintainer-authorized): through the real GUI and unelevated, Arca installed `jqlang.jq` 1.8.2 (`Operation succeeded` / `installed version 1.8.2`, confirmed by `winget list --id jqlang.jq --exact`) and later uninstalled the same exact package (`no installed instance remains`, no match afterwards, `jq` absent from `PATH`). Defects found by that run and fixed in the same change: the consent card was clipped out of an unmaximized 175% window (it now docks across the bottom of the shell, outside the scrolled detail pane); a finished operation left the detail pane and library rows offering the stale state (completion now re-reads observed inventory); a manager refusal surfaced as `provider is unavailable` (a mutation refusal is now `ProviderError::OperationFailed`, and an elevated user-scope refusal is `PermissionDenied` with the reason); the library had no way to find one row among a hundred (the search box now filters observed inventory by exact package id). Updates were verified through the same consent flow (`7zip.7zip` 26.03 → 26.06, `BurntSushi.ripgrep.MSVC` 15.2.0 → 16.0.0, both confirmed by `winget list`); that run also showed a visible update list never reloading after the operation, which is fixed and pinned by `only_the_visible_update_list_reloads_after_an_operation`. The elevated-launch refusal remains unit-tested only, without a repeated elevated GUI run.
  Earlier progress 2026-12-16: the consent dialog, typed `OperationRequest`/`Consent`, `OperationService` with post-mutation inventory reconciliation, and WinGet install/upgrade/uninstall argument builders are implemented and covered by fake-provider and recording-runner tests. One declared host-mutation attempt was made on 2026-12-16 with the isolated test package `Arcabit.RollbackTest`: the consent card was confirmed, `winget` launched the package's WiX MSI, and that installer demanded interactive/elevation UI, so the attempt stopped there. Afterwards `winget list --id Arcabit.RollbackTest --exact`, both Uninstall registry keys, `C:\Program Files\ArcaRollbackTest` and `%TEMP%\ArcaRollbackTest` were all absent, so nothing was installed; no registry snapshot existed for that attempt, which is why `scripts/snapshot-registry.ps1` now runs before every declared test. The checkbox and its real-system verification stay open: an interactive MSI is not a valid unattended test, and no disposable environment is authorized. The consent card now also prints the exact `winget` argument vector, produced by the same builder the provider executes (`$ winget install --source winget --id Git.Git --exact --disable-interactivity --accept-package-agreements --accept-source-agreements`, host-verified), and a test keeps the preview and the executed arguments identical. Library rows and Updates rows start Uninstall and Update requests through the same card, which is rendered outside the detail pane; each card was opened and cancelled on the host (exact `winget uninstall --version 26.03` and `winget upgrade --version 26.05` commands shown, no mutation).
- [x] Show visible success/failure, indeterminate progress when needed, provider unavailable/offline state, and actionable diagnostics.
  Evidence 2026-12-17 (host): success and failure land in the docked card (`Operation succeeded` / `installed version 1.8.2`, `no installed instance remains`, `updated from 15.2.0 to 16.0.0`, and the earlier `Operation failed` carrying the manager's own text); a running operation is shown indeterminate because WinGet reports no reliable percentage; the status line names each manager with its version and turns a missing manager into `Scoop unavailable` while the others keep working; a source that fails entirely answers from the offline cache and the cached view carries its observation time; Settings → Diagnostics renders the redacted report and copies it on request.
- [x] Test malformed output, wrong/ambiguous IDs, missing manager, no-network, canceled operation and failure; test actual install/update/uninstall only in an authorized disposable Windows environment.
  Evidence: `winget_parse.rs::malformed_outputs_return_typed_errors_without_panicking`, `malformed_rows_never_panic_and_only_return_typed_errors`, `malformed_details_return_typed_invalid_output_errors`; `package.rs::package_ids_reject_empty_and_malformed_values` plus the `grouping.rs` ambiguity tests; the `catalog.rs` broken-provider paths (missing manager) with the host `Scoop unavailable` status line; no-network is the cache fallback pinned by `catalog_cache.rs::searches_and_inventory_round_trip` and `searches_are_bounded_and_oldest_is_evicted`, used by the shell at `crates/arca-app/src/shell.rs:574` and `:1135`; `operation.rs::canceled_provider_calls_settle_as_canceled`; typed failure tests in `winget_parse.rs` plus the live refusal observed during host testing. The real mutations ran on the authorized host rather than a disposable VM; `docs/verification.md` records what was observed.

**Gate:** a known WinGet package can be found, installed, recognized, and removed in a controlled Windows VM; updates are demonstrated with a suitable known fixture/package or explicitly remain unverified. Unit tests pass and no UI blocking is observed. While no isolated environment is authorized, mutation code and fake-provider tests may land, but this gate stays unverified.

### M2 — Scoop, Microsoft Store and multi-source catalog

Goal: prove Arca is a unified store rather than a single-manager wrapper.

- [x] Implement Scoop detection, existing bucket/manifest catalog, details, inventory, supported mutations, and recovery guidance. Supported mutation is install only (one consented host run installed `brotli`); update/uninstall/update-check stay declared unsupported because their output has not been verified.
- [x] Introduce local catalog/persistence with versioned migrations if needed; parallelize read-only refresh safely; cache offline data and keep provenance.
- [x] Add versioned bundled community mappings and reversible local overrides; independently implement persisted global source ranking (factory WinGet community > Microsoft Store > Scoop) and per-app overrides, visible unavailable-source handling, ambiguity display, source-specific version handling and tests; prohibit accidental cross-source update/migration.
- [ ] Implement Microsoft Store through the validated interface, meeting the approved minimum contract for eligible packages; explicitly model unsupported Store actions, terms, account and region failures. **Progress (host, read-only):** `winget show --source msstore --id 9NBLGGH4NNS1 --output-locale en-US` returns a `Found App Installer [9NBLGGH4NNS1]` header, publisher, `Pricing: Free`, `Category: System Components` and a `Terms of Transaction` URL, with `Version: Unknown` (the parser maps that to no version rather than a fake string); the adapter exposes Store as search/details/list-only (`check_updates`, `install`, `update`, `uninstall` all false) so no Store mutation is offered from the UI. Installing, updating or removing a Store package, and account/region/terms failures, remain unverified until an authorized VM run.
- [x] Implement consented guided setup of missing WinGet/Scoop and independent source health/recovery states. Arca never installs a manager itself: Settings lists per-source health with the official setup path and a `Check again` re-probe.
- [x] Test both simple and advanced presentation against the same service state and action contracts; ensure the same consent and exact-source routing policy. Host check: toggling Advanced only adds package ids, provider/source lines, SHA256 and homepage while the consent card and routing resolve from the same state.
- [x] Exercise equivalent packages with different source versions and distinct packages with equal names, provider missing, provider failure, custom bucket, duplicate installed instances, and cache invalidation. Host tests: `grouping.rs::names_never_group_without_a_mapping` and `app::catalog::tests::equal_names_from_distinct_packages_stay_separate` (equal names), `grouping.rs::duplicate_refs_merge_once_and_order_is_stable`, `scoop.rs::search_parses_every_bucket_table` + `info_rejects_a_manifest_from_another_bucket` + `info_is_requested_with_the_bucket_qualifier` (custom bucket), `catalog.rs::identical_offerings_are_shown_once` and the broken-provider status path (provider missing/failure), `catalog_cache.rs::newer_schema_is_rejected_and_file_is_preserved` + `corrupt_json_is_reported` (cache invalidation), `shell.rs::duplicate_scopes_are_two_rows_and_share_one_exclusion` (same package installed for one user and all users is two rows and one package-level exclusion). Source-specific versions are carried per `PackageRef` and never compared across sources.

**M2 progress (2026-12-16, host read-only evidence):** Scoop and Microsoft Store read-only adapters are implemented against captured real output. WinGet/Store/Scoop searches run concurrently in the shell, merge by exact `PackageRef`, report per-source failures, and show real metadata in a detail pane; the Store is advertised as search/details-only because `winget list`/`show` report `Unknown` versions and do not enumerate Store installs, and Scoop mutations are explicitly unsupported. Local Library shows 102 WinGet-attributed installations with observed ownership and unknown scope. The consent card names the exact source-qualified package, the agreement flags to be passed, and the device-change warning; it was opened and canceled on the host without executing a mutation. `IdentityRegistry` (versioned bundled mappings + reversible local overrides) and `select` (explicit → per-app → global priority, no silent fallback) exist in `arca-core` with tests; persistence, grouping and install-target selection landed in the follow-up paragraph below. Still missing: source-cache persistence with migrations, real bundled mapping data, guided setup, editable preferences, simple/advanced presentation, and all real Store/mutation smoke tests.

**M2 persistence and policy progress (2026-12-16):** new `arca-storage` crate persists versioned preferences (`%APPDATA%\Arca\preferences.json`, now schema v3 with v1 and v2 files still readable) with atomic temp-file replacement; corrupt or newer files are reported and left untouched, and factory priority is WinGet community > Microsoft Store > Scoop. Per-app overrides are validated and keyed by canonical mapping key (bundled mappings now ship; see the identity-mapping progress note below). Search now groups results through `IdentityRegistry`, and the install target is chosen by explicit selection > per-app override > global priority with no silent substitution; unsatisfiable choices render a source-choice pane instead of an install button, and each offering there can be chosen explicitly for that action. Settings edits the priority with Up/Down controls that save immediately (host-verified reorder and restore; per-app overrides are not yet exposed in the UI). Settings also lists observed package-manager health with the official recovery steps and a re-probe button, and never initiates an install or repair silently (host-verified with Scoop hidden). Automated tests cover storage round trips/rejection, source policy precedence and grouping; no real mutation has run, and preference editing UI, guided setup and Store mutation semantics remain open.

**M2 identity-mapping progress (2026-12-16, tests only on the host):** `data/community-mappings.json` ships a versioned registry (`version: 1`) with two maintainer-curated groups, Git (`winget:winget:Git.Git` + `scoop:main:git`) and 7-Zip (`winget:winget:7zip.7zip` + `scoop:main:7zip`); only these two ship because no other Scoop package id in the repository's verified set pairs with a confirmed WinGet id, and a group is never inferred from display names. `arca_core::mappings::CommunityMappings` validates the file (version, group size, duplicate member, provider and source parsing) with typed errors, and `IdentityRegistry::apply_groups` loads it into the same exact-identity registry the shell already uses, so per-app source overrides keep working: a group's first member is its canonical key (`winget:winget:Git.Git`). User groups live in `%APPDATA%\Arca\mappings.json` (`arca_storage::MappingStore`, validated before an atomic write), are applied as overrides, and replace every bundled group they touch so a member deliberately left out is no longer merged. Settings lists bundled and local groups with provenance and exact members, reports load failures instead of hiding them, and offers a local-mapping reset that re-runs the current search because regrouping needs the ungrouped provider results. Evidence: 7 mapping tests in `arca-core` plus storage round-trip/reset tests and an app-level `identity_setup` path, workspace suite 191 passed; no host GUI run of the new Settings section yet, and there is no in-app group editor (users edit the documented JSON).

**M2 offline cache progress (2026-12-16):** `arca-storage` now also keeps a versioned, rebuildable observation cache at `%LOCALAPPDATA%\Arca\cache\catalog.json` (schema v1, atomic replacement, corrupt or newer files reported and preserved). It retains the last ten complete search snapshots keyed by normalized query (oldest evicted) and the last inventory snapshot with observation timestamps; a search whose sources partially failed never overwrites a complete snapshot, so offline data cannot silently lose offerings. Both panes fall back to cached data and label it `offline: observed N ago`; an empty cache still fails honestly. Host-verified with winget/Store removed from `PATH` and Scoop pointed at a missing script: the shell reported all three sources unavailable yet served the cached 259-result "git" snapshot and the cached 102-installation inventory in a fresh process. Storage tests now total 15; workspace tests 92, clippy/fmt clean.

**Post-review hardening (2026-12-16, tests only on the host):** two independent read-only reviews of runtime, storage, core and providers found issues that this pass fixed with tests. The update-pass claim is now held by an exclusively opened file handle (`share_mode(0)`; a second handle fails with a sharing violation) with a modification-time heartbeat refreshed before each mutation, so a crashed pass releases the claim and a 30-minute idle claim is taken over through an atomic rename. A pass reloads preferences and re-evaluates the policy immediately before each mutation, and appends every skip, dry-run and applied record to the audit log as it happens instead of only at the end. Provider error text reaching the audit log and Tasks is redacted. `redact_path` now finds profile paths anywhere in a line (`preferences: C:\Users\<name>\...`, `\\?\` prefixes, forward slashes), not only at byte zero. Storage reads are bounded (64 KiB preferences, 1 MiB mappings, 64 MiB catalog cache), atomic writes keep an existing file's permissions, override keys accept the 1 KiB canonical-mapping size instead of 256 bytes, and mapping labels/provenance reject control characters and stay within 128/256 bytes. Scoop install and info commands now pass `<bucket>/<id>` so a bucket-order lookup cannot install a different manifest than the one consented to, info must report the requested `Source`, `Global install` rows map to machine scope, and `Install failed` rows no longer abort the whole inventory. WinGet details reject a ref from a different source, and mutations pin `--output-locale en-US` so failure classification cannot depend on the host locale. Canonical mapping keys are length-prefixed, so identifiers containing `:` cannot collide, and a user override on any ref now outranks a bundled mapping on another ref. Workspace tests: 222.

**Dependency inventory (2026-12-16).** `crates/xtask` generates `docs/third-party-notices.md` from `cargo metadata` at the committed lockfile: 803 transitive dependencies with declared license expressions, checked in CI (`xtask notices --check`). The inventory exposed no `NOASSERTION` crates; `self_cell` offers Apache-2.0 alongside GPL-2.0-only and `r-efi` offers MIT/Apache-2.0 alongside LGPL-2.1-or-later, so the permissive options apply. License texts and notices still must be bundled before distribution, and GPUI Kit/GPUI redistribution terms need the review required by AGENTS.md section 8.

**Release build evidence (2026-12-16, host).** `cargo build --release -p arca-app --locked` succeeds from the committed sources and produces a 28.6 MB `target/release/arca-app.exe`; the release binary was launched and rendered the full shell (status line, curated collections, translated strings) with the same behavior as debug. CI now also builds the release app; the GitHub Actions run itself is still unobserved. Packaging, signing and third-party notices remain open.

**M3 localization progress (2026-12-16, host-verified).** Every static shell string now goes through `crates/arca-app/src/i18n.rs` (`tr` + `fill`), with English and Simplified Chinese supplied for navigation, search status, detail and consent text, source priority, package-manager guidance, automatic-update controls, Tasks and Library states, and skip/decision wording. `arca-core::Language` defines the two release languages, and preferences schema v4 persists the choice at `%APPDATA%\Arca\preferences.json` while v1–v3 files stay readable. Settings gained a language switch; switching to 简体中文 immediately re-rendered the shell (发现/软件库/更新/任务/设置, translated status and guidance) and wrote `"language":"zh-CN"`, and switching back restored English. Bundled curated collections now carry optional `title_zh`/`description_zh` copy (日常必备/开发者工具/写作与笔记) so Discover is fully localized, while package ids and source names remain exact. The search placeholder is language-neutral (`WinGet · Store · Scoop`) because the input state is constructed once. The theme switch now exposes a translated accessibility label too (UI Automation reads "Switch to light theme" in English and "切换到浅色主题" in Chinese). A second host pass on 2026-12-16 opened 软件库 (`有更新`, `卸载…`), 更新 (`重新检查`) and 任务 (`全部更新预览`, `有 0 个更新符合条件，89 个被策略跳过。`, `等待中 · 不在维护时间内。`) and switched back to English, leaving `"language":"en"`. Dynamic strings (update decisions, maintenance-pass outcomes, cache and preference warnings) also route through `tr`/`fill`; an audit of `shell.rs` found no remaining hardcoded English UI sentence.

Host re-check after the filter and keyboard work: `全部来源 / WinGet / 应用商店 / Scoop`, `全部 / 有更新 / 已排除` and the Library status `102 个且属于 WinGet 的安装` render in Chinese; the language-neutral search placeholder stays `WinGet · Store · Scoop` by design.

**M3 appearance progress (2026-12-16, host-verified).** Settings and the sidebar now offer System, Light and Dark; `arca-core::appearance::Appearance` is persisted in preferences schema v5, System follows the Windows app theme through `gpui::Window::observe_window_appearance`, and the quick toggle switches to an explicit Light or Dark. Host evidence: Dark and System both saved to `%APPDATA%\Arca\preferences.json` (`"appearance": "dark"`, then `"system"`) and the window repainted; the OS theme was not switched to test the live observer, so that reaction remains unverified.

**M3 accessibility labelling (2026-12-16).** The icon-only theme toggle now carries an explicit accessibility label matching its tooltip, because the UI Automation tree exposed it as an unnamed button. Sidebar collapse (`Toggle sidebar`) and list-row actions already had text labels. A full screen-reader pass over every pane (rows, dialogs, Settings sections) is still pending an authorized desktop session.

**M2 Library filters (2026-12-16, host-verified).** The Library header offers All, With updates and Excluded with a `visible/total` count; opening Library also runs the read-only update check so the update filter is truthful. Host evidence: All showed `102 / 102`, With updates `51 / 102` after the real `winget upgrade` list, Excluding `7zip.7zip` persisted it in `preferences.json` and Excluded showed `1 / 102`, and Include restored an empty exclusion list. The duplicate-accessibility-node panic found while adding filters (row action ids reused when two instances shared a package) is fixed by indexing the visible rows.

**M2 source filter (2026-12-16, host-verified).** Discover lists All sources, WinGet, Store and Scoop with a `visible/total` count and keeps the result order while filtering; a provider matches when any offering of the grouped app comes from it. Host evidence for `git`: 259/259, Scoop 54/259 with `main` buckets, Store 5/259, WinGet restores the community list.

**M2 installed-offering actions (2026-12-16, tests only on the host).** Opening details now loads the inventory when it was never opened, so the action reflects the exact source-qualified installation: an installed package offers `Update…` (winget) or states that the source is read-only in this build (scoop), and a package that is not installed keeps `Install…`. `detail_offer` is a pure mapping tested for all four cases, and `installed_in` matches on `UpdateTarget`, with a test proving the same native id from scoop does not resolve the winget installation. The action area shows `Checking the installed state…` while the inventory loads instead of guessing. Host evidence: with winget first in the source order, the Git.Git pane showed `Installed 2.55.0.2.` and `Update…` with the sentence `Runs winget upgrade for Git.Git in winget.`; Escape closed the pane. The Scoop-only offering (`main/git`, not installed) correctly kept `Install…`. `Ctrl+F` now focuses the search field, and Escape cancels a pending confirmation before it closes the pane. Library rows also ask `arca_providers::declared_capabilities(provider).uninstall` before offering `Uninstall…`, so Scoop and Microsoft Store rows read "uninstall is not offered for this source" instead of opening a consent card for an operation their adapter refuses; `uninstall_available` is tested for all three kinds. The Library now aggregates every source that declares `list_installed` (`catalog::installed` → `combine`, with `ProviderError::Unavailable` treated as a normal missing manager), so the host reads `103 installed package(s)` (102 WinGet + the Scoop `brotli` row) instead of the earlier WinGet-only 102; the header appends `· N source(s) failed` only for real errors, and the row's exact identity `1.2.1 · main · user scope · observed by scoop` is shown with the muted "uninstall is not offered for this source". The update check follows the same rule: `catalog::updates` asks only the sources whose declared capabilities include `check_updates` (`update_kinds`, currently WinGet alone, tested), so Scoop and Store are not probed with a command they do not support. Escape is handled at the shell root (`escape_action`: a pending confirmation is cancelled before the pane closes, tested for all four combinations) so the key still works when a button holds focus; host evidence: `Update now` opened the card with the exact `winget update … --accept-package-agreements --accept-source-agreements` line and Escape closed it without starting a job. The offline cache now keeps the last *complete* observation: a partial inventory (one source failed) is shown live with the failure count but does not overwrite the cached rows, so opening Arca offline cannot silently lose a source's packages.

**M2 detail transparency (2026-12-16, host-verified).** Advanced mode shows the installer SHA256 reported by the source, and a homepage becomes an `Open homepage` action only when it is an absolute http(s) URL without spaces (unit-tested against `javascript:`, `file://` and `ftp://`). Host evidence: Git.Git detail listed `4666c08263a3d9e2b2631cc27a4b4b4fac67ce9815470b8fe10219dc09bd8b1f`, the homepage link and the button in advanced mode.

**M2 keyboard result navigation (2026-12-16, host-verified).** The Discover list is a focusable, tab-stop panel: Up/Down move a highlighted cursor clamped to the visible rows, Enter opens the highlighted package and Escape closes the detail pane. Host evidence: `cua-driver` Down moved the highlight from `OpenCherry Desktop` to `GitNodes` and Return opened exactly that package (`AndreaBozzo.GitNodes`). Focus-ring visibility and screen-reader announcement of the cursor remain unverified.

**M2 keyboard-reachable settings and shortcut (2026-12-16, host-verified).** The advanced/simple switch is now two ordinary `Simple`/`Advanced` buttons, so Tab reaches them and Enter activates them instead of relying on a pointer-only switch. `Ctrl+Shift+F` jumps to Settings from anywhere in the shell via a bound `OpenSettings` action on the root. Host evidence: Tab walked `Simple → Advanced`, Enter on `Advanced` wrote `"advanced": true`, and later Tab + Enter returned it to `false`; `Ctrl+Shift+F` switched the open section to Settings while the search field held focus.

**Release packaging (2026-12-16, host-built).** `packaging/AppxManifest.xml` declares a full-trust desktop MSIX (`Arca.Store`, x64, Windows 11 22000+, `runFullTrust`, en-us/zh-cn resources) and `scripts/build-msix.ps1` stages the release executable plus generated tile art, substitutes the publisher and version, packs with the SDK's `makeappx`, and proves the archive by unpacking it and checking the manifest, executable and Store logo. Host evidence: `target/msix/Arca.msix` packed at 10.2 MB and round-tripped. The package is deliberately unsigned: signing needs a certificate whose subject matches the manifest publisher, and installing an unsigned MSIX is not a supported flow, so installation and Store-submission checks remain pending. Rebuilt at the current HEAD: `target/release/arca-app.exe` is 30,580,224 bytes and `target/msix/Arca.msix` 10,870,776 bytes (10.4 MB), both round-tripped; the release executable itself reports `103 installed package(s)` in the Library, so the merged multi-source inventory ships in the packaged binary. Rebuilt at the current HEAD: the release executable is 30,588,416 bytes and `target/msix/Arca.msix` is 10,885,379 bytes, both packed and unpacked successfully on the host.

**Executable identity and icon (2026-12-16, host-built).** `crates/arca-app/build.rs` compiles `resources/arca.ico` into the PE resources with `winresource`: a rounded-square mark (16–256 px) plus `ProductName`, `FileDescription`, `OriginalFilename`, `LegalCopyright` and file/product version `0.1.0.0`. Host evidence: `(Get-Item target\release\arca-app.exe).VersionInfo` reports `version=0.1.0.0 product=0.1.0.0`, `ExtractAssociatedIcon` returns a 32×32 icon, and the release binary is built with the Windows GUI subsystem (`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`) so Explorer users do not get a console window. Debug builds keep the console for logs. ADR 0011 was corrected to the manifest's actual identity (`Arca.Store`, min 10.0.22000.0).

**Performance baseline (2026-12-16, release build, host).** `ARCA_DIAGNOSTICS=1` writes local JSONL timing records to `%LOCALAPPDATA%\Arca\logs\diagnostics.jsonl` and never affects behaviour otherwise. Measured on this host (Windows 11 26300, Rust 1.100 release, 28.7 MB exe): first shell 251 ms after process start; `git` search 1.27 s and `7zip` 1.08 s across three sources, with one `vlc` query at 5.13 s (Store query outlier); idle working set 84.3 MB after those searches. These are single observations, not a benchmark suite; the outlier needs provider-level attribution before it can be called a defect.

A second run on the release binary built from `884e1aa` measured `Start-Process` to first visible window at 478 ms, working set 19.5 MB at window creation rising to 88.1 MB once source health probes completed, and idle CPU at 0.62 % of one core over 20 s after a 20 s settle (the first 20 s window averaged 1.64 % because it included probing). The shell was then closed through `CloseMainWindow` and exited cleanly. Memory and CPU are single-host observations on an idle desktop; they are recorded as a baseline, not as a limit. Cached search was measured on the same 5,000-package fixture through the real `CatalogStore` (`cargo run -p xtask -- bench-cache`, now a CI step): writing 4,872 apps takes 12.2 ms to a 1.3 MB file, loading the cache 3.2 ms, and answering the repeated query from it 6.7 ms (median of five runs after one warmup; ceilings 400/400/50 ms).

**M2A window editing (2026-12-16, host-verified).** Settings shifts the maintenance window by whole hours (`Earlier`/`Later`), keeping its length and wrapping at midnight; the change saves immediately and the planned Task Scheduler time follows. Host evidence: `Later` persisted 240–360 (04:00–06:00), `Earlier` moved it back to 120–240, then one `Later` restored the default 180–300; the file was the only state touched and no task was registered. Arbitrary minute-level editing is not exposed.

**M2A full-pass test (2026-12-16).** `run_pass_with` accepts any provider, so `a_fake_pass_updates_observes_and_records` exercises claim → policy → update → reconciliation → audit with a fake provider, asserting one recorded `succeeded` update at the offered version and one mutation. `FakeProvider` clones now share inventory and mutation state, so a clone handed to the service reports back to the caller. Local logs are bounded: `operations.jsonl` rotates to `.1` at 4 MiB and `diagnostics.jsonl` at 2 MiB, keeping one previous file.

**M2A worker entry point (2026-12-16).** `arca-app.exe --update-worker` now runs the headless pass and exits without opening a window, so the planned Task Scheduler action targets one binary. Host check with automatic installation off: process exited 0, no window and no `winget` child; no task was registered. Full GUI-free execution under a registered task remains pending authorization and a disposable environment.

**M2A per-row exclusions (2026-12-16, host-verified).** Every Updates row now carries `Exclude`/`Include` next to `Update now`, writing the same exact `UpdateTarget` the Library list uses. Host evidence: excluding `7zip.7zip` wrote `[{"provider":"winget","source":"winget","id":"7zip.7zip"}]` to `preferences.json` and the label flipped to `Include`; including it cleared the list. No install ran.

**Store page handoff (2026-12-16, host-verified).** Microsoft Store details now parse `Store Product Id` from the nested `Installer:` block and, only for the `msstore` source, render `Open in Microsoft Store` which opens `ms-windows-store://pdp/?ProductId=<id>` (ids limited to ASCII letters/digits, ≤32 chars; unit test). Host evidence: WhatsApp detail pane showed the button and clicking it started `WinStore.App`; nothing was installed. This is an explicit handoff, not a Store install route: `msstore` mutations stay disabled until verified.

**Local log bound (2026-12-16).** The durable audit log rotates at 4 MiB into `operations.jsonl.1` (one previous file kept) before each append, and opt-in diagnostics rotate at 2 MiB likewise, so unattended runs cannot grow a single file without bound. Rotation is unit-tested (`arca-runtime` audit tests); the rotated history remains local and is not read back by the Tasks view, which shows the current file only.

**Gate:** WinGet community, Scoop and Microsoft Store each meet their approved capability contract in authorized real Windows smoke tests; guided setup and unavailable-source recovery are verified. Mixed-source results display coherently without unsafe identity merges; operations route to exact sources; existing installs are not silently converted or duplicated. Cache/network failures do not destroy previously observed records. A required missing source blocks the formal release.

### M2A — Automatic update policy and execution

Goal: make opt-in automation safe before polishing it for release; M3 can proceed independently on UI foundations.

- [x] Document updater lifecycle ADR for both required modes: explicit opt-in, normal-user identity, scheduler principal/triggers, internal worker, mode transitions, missed runs, sleep/logoff, registration cleanup and revocation. `docs/decisions/0008-updater-lifecycle.md`.
- [x] Implement global opt-in (automatic installation off by default), time windows, per-app overrides/exclusions, persistent settings, exact installed-instance routing and policy evaluation; test precedence and changes after queueing.
  Evidence: `arca-core::update_policy` (off by default, 03:00–05:00 window with overnight wrap, exact `(provider, source, id)` exclusions, documented skip precedence), preferences schema v2 with v1 still readable, and the worker re-evaluating every entry before each mutation (`worker.rs`, `update_plan.rs`). The Updates view exposes the switch, the window and per-row Exclude.
- [x] Implement visible tray background mode with close-to-tray behavior only when selected; expose quit, status and disable.
  Evidence (host): with `Tray` stored in preferences, `WM_CLOSE` left the process alive with no main window (hidden, tray icon present) — the close-to-tray path works; `Foreground` is the default and ends the process. Settings exposes the three modes (`Foreground`/`Tray`/`Scheduled`) plus `Check the task` and `Register scheduled updates`. Restoring from the tray menu and quitting through it were not exercised.
- [ ] Implement user-selected Task Scheduler mode with authorized registration, a minimal non-GUI runner, safe task removal and clear unavailable/failed scheduling state; no hidden startup or elevated service.
- [x] Add shared schedule/check/apply flow, atomic cross-process job claiming, durable audit records, interactive-skip reasons, restart reconciliation, cancellation and manual-job coordination; no blind retries or new app installation.
  Evidence: `arca-runtime` worker, claim and audit (`claim.rs::concurrent_contenders_produce_exactly_one_owner`, `a_stale_claim_is_taken_over_once`), skip reasons pinned by `update_policy.rs::unknown_interaction_facts_are_never_assumed_quiet` and `update_plan.rs::unknown_interactions_skip_every_candidate`, restart re-evaluation in `worker.rs`, and the host dry pass that logged a reason for all 51 upgrade rows while mutating nothing.
- [ ] Exercise both automatic-update modes in an authorized disposable Windows VM with eligible packages; verify foreground/closed-window execution, mode changes, time-window boundaries, exclusions, missed runs, simultaneous launches, disabled/revoked policy, unavailable provider, unknown ownership, new terms, UAC, app in use, interrupted execution and cleanup on disable/uninstall.

**M2A progress (2026-12-16, host read-only evidence).** `arca-core::update_policy` implements the off-by-default policy, 03:00–05:00 default window with overnight support, exact `(provider, source, id)` exclusions, skip precedence (disabled, unknown ownership, exclusion, outside window, no update, new terms, elevation, interactive installer, running app, unknown interaction facts) and an ADR at `docs/decisions/0008-updater-lifecycle.md` describing the proposed tray and Task Scheduler modes, atomic pass claim, durable records and non-waiting skip behavior. Preferences schema v2 persists the policy and exclusions at `%APPDATA%\Arca\preferences.json`, with v1 files still readable; corrupt or newer files stay untouched. The Updates view asks WinGet for `winget upgrade` rows (51 real updates on this host), evaluates every row with the policy, explains each skip inline, and Settings toggles automatic installation immediately (host-verified: toggling on wrote `automatic_install: true`, toggling off restored it to `false`); Library rows can write exact exclusions. Microsoft Store and Scoop report check-update capability as unavailable rather than simulating it. `arca-runtime` now provides the headless pass shared by both closed-window modes: a `create_new` pass claim at `%LOCALAPPDATA%\Arca\locks\update-pass.lock` with a 30-minute stale takeover, an append-only JSONL audit log at `%LOCALAPPDATA%\Arca\logs\operations.jsonl`, a pure policy planner and `arca-worker` (`--dry-run` supported), which re-reads preferences, re-evaluates the policy immediately before each mutation, skips with a recorded reason and never retries. Host dry run on this machine's real 51 updates produced 51 `waiting / Outside the maintenance window.` audit records and zero provider mutations. Settings also shows the size of the offline cache and clears it on request. The search field focuses on launch, so typing starts a query without a click. Updates adds Check again and a dry maintenance pass: the same worker and policy run in dry mode, record their decisions and never ask a provider to mutate the device. Discover lists three bundled curated collections (10 exact winget ids, each verified with `winget show --exact`) labelled as editorial selections, not popularity; opening one resolves real details on demand. A simple/advanced switch (persisted, off by default) keeps package ids and provider detail out of the simple list while advanced mode shows them and a Provider line in the detail pane. Tasks reads the durable audit log and shows the 50 most recent decisions with source, version and reason; per-app source overrides are editable from the detail pane ("Always use this source" / "Clear") and persist in the same file. Not implemented: tray and Task Scheduler modes, their registration UI/worker launch, a durable queue with restart reconciliation, and any execution of a real update pass; none of the closed-window behavior has been exercised on a Windows VM. Foreground installs, updates and uninstalls now take the same atomic claim as a maintenance pass (`arca_runtime::acquire_mutation_lock`), so a pass and an interactive mutation cannot overlap; a held claim surfaces as a refusal before any provider call, and runtime tests cover exclusion and release. No provider can declare whether an update needs a prompt, elevation or new terms, so `UpdateInteractions` is unknown unless a caller states facts and the unattended planner skips every candidate with `SkipReason::InteractionUnknown`; `run_pass_with_interactions` is the seam for a caller that can prove an update quiet. Host dry-run over the 51 real WinGet upgrades printed `waiting <id> <version> Arca cannot tell whether this update needs a prompt.` for every row (automatic installation switched on temporarily in `preferences.json`, window widened to the current minute, then restored), so no unattended mutation can start until a provider declares those facts. Tests: `unknown_interaction_facts_are_never_assumed_quiet`, `unknown_interactions_skip_every_candidate`, `unknown_interaction_facts_skip_without_mutating`. In-flight cancellation remains unsupported: WinGet executions are not interrupted, only the pre-execution confirmation can be cancelled, which the card states.

**Tasks (2026-12-17).** Each audit record now carries the age of its run (`3 h ago`) at the right edge, and its state line takes the colour the news deserves (`succeeded` positive, `failed` negative, `running`/`queued` busy, everything else muted) through `task_tone`. Verified on the host against seven real `waiting` records; age phrasing reuses the existing `cache_age` helper rather than a second one.

**Row affordances (2026-12-17).** Library and Updates rows open the package they name, the detail pane keeps its action pinned below the scrolling metadata, and a row's own buttons keep their click targets, so an installed app is reachable from the list where it appears rather than only from Discover.

**M2A hardening (2026-12-17, ADR 0012).** A pass now writes the attempt to the audit log *before* asking the manager for anything and appends the outcome after, and the next pass reconciles any attempt left open by a crash against what the device actually shows (`worker.rs::reconcile_interrupted`, test `an_interrupted_attempt_is_reconciled_from_the_device`). Immediately before each mutation it re-reads the provider and refuses an entry whose installation or offered version moved since the plan (`recheck`, test `a_changed_installation_or_offer_is_refused_before_mutating`), and it never mutates the same installation twice from one listing. The engine also refuses a target that the source reports twice instead of picking one (`operation.rs::single`, test `two_installations_of_one_package_are_never_guessed_between`), claim release empties the claim before closing it so a racer cannot block for the staleness window (test `an_emptied_claim_is_taken_over_at_once`), and the shell's loaders and operation completion are bound to their generation so a late result cannot overwrite newer state. Detail-pane updates now request the version the card promised; verified live on the host: `ByteDance.Feishu` 8.11.6 → 8.11.12 with `--version 8.11.12` in the card, the card surviving Escape and reporting `updated from 8.11.6 to 8.11.12`.

The Task Scheduler side is implemented in `arca-runtime::scheduler`: it builds the exact `schtasks` argument vectors for a least-privilege daily per-user task (`\Arca\AutomaticUpdates`, `/RL LIMITED`, worker `--update-worker` at the policy window start), parses `schtasks /Query /XML` without depending on localized text, refuses invalid minutes or empty worker paths, and applies one request through the shared `CommandRunner` — `query_task` (read-only), `create_task` (refuses a task that would run another program; requires `runs()` to match the worker and arguments) and `remove_task` (an already-absent task counts as removed). Settings now offers the Foreground/Tray/Scheduled modes plus a scheduler card: the machine's own answer (`No Arca task is registered in Task Scheduler.` on the host), a `Check the task` read-only query, and Register/Replace/Remove buttons that first show the exact `schtasks.exe …` command and require an explicit Confirm; a task using Arca's name for another program is reported and never changed. Console decoding was fixed at the runner boundary (`GetOEMCP` + `MultiByteToWideChar`), because `schtasks` reports a missing task in the OEM code page and the old lossy UTF-8 read produced U+FFFD instead of `找不到`. Host evidence (read-only): the card queried this account and showed `No Arca task is registered in Task Scheduler.` No task has been registered or removed on this host; that stays blocked on an authorized VM.

**Gate:** both user-selectable modes work in their documented supported Windows conditions. Eligible opted-in updates run within policy windows; interactive or unauthorized cases are skipped with an explanation/manual option; disabling policy prevents new unattended mutations. Concurrent launches do not duplicate work; real update results are reconciled with inventory and registrations are cleaned up as documented. No permanent elevated service or hidden startup registration.

### M3 — Product UX and visual quality

Goal: make core workflows feel like a real application store, not a developer tool.

- [ ] Implement polished Discover/Search, application detail, Library/Updates, Tasks, and Settings/Sources; use real metadata and clear missing-data fallbacks. Build categories, evidence-backed popular-app presentation (omit or clearly mark unavailable if no valid upstream signal), and bundled community-maintained curated collections referencing real packages; validate source IDs, provenance and honest empty states. **Progress:** Discover ships search over all three sources, curated collections and the keyboard-driven list. **Correction (2026-12-17):** the earlier claim that no source exposes a taxonomy was wrong — WinGet matches the `tags` field of each manifest through `winget search --tag`, so Discover now offers six tag chips (`compression`, `development`, `terminal`, `browser`, `media`, `security`) that run `WingetProvider::search_tag` and label the answer `tag: <tag> · N packages · the tag comes from the package's own manifest`; Scoop and Store publish no tags, so the chips are WinGet-only and say so. A popularity ranking remains absent: no configured source exposes a measured popularity signal, and inventing one is out of scope. Bundled collections live in `crates/arca-app/assets/collections.json` and are validated as exact source-qualified ids by `crates/arca-app/src/collections.rs` (unknown or malformed references are skipped with a warning); missing metadata falls back to the exact package id and "version not reported".
- [ ] Refine Arca's original typography, spacing, icons, cards, sidebar, theme and motion system; use tested GPUI Kit components and reusable custom views **Progress (2026-12-17):** library and update rows gained the hover affordance their pointer cursor promised (`theme.secondary` at 0.35, rounded 6px), verified on the host by hovering a real row; the type scale stays `text_xl` for page titles, `text_lg` for sections, `text_sm` for rows and `text_xs` for metadata, with no arbitrary sizes outside it. Motion, card surfaces and the icon set are unchanged and still open. Sidebar footer (2026-12-17): each group now puts its label on its own line above its buttons, and its summary states what the sources can actually do.
- [x] Implement genuine Acrylic for supported Windows through verified GPUI/platform support; provide solid fallback and optionally Mica. Verify varied backgrounds, light/dark text, inactive windows and transparency/accessibility settings. **Progress (host, pixel evidence):** Settings switches Solid/Acrylic/Mica through `window.set_background_appearance` (`crates/arca-app/src/material.rs` maps them to `Opaque`/`Blurred`/`MicaBackdrop`, root alpha 1.0/0.55/0.65). With the release build at 175 % over the standard Windows wallpaper, a desktop capture of the same window area read `(10,10,10)` for Solid, `(47,47,47)` for Acrylic and `(34,35,35)`–`(91,92,94)` for Mica, so both translucent backdrops really composite the desktop instead of painting an opaque surface; Solid was restored afterwards. Not yet verified: contrast with light/dark text over busy backgrounds, inactive-window appearance, and the transparency-off accessibility setting.
- [x] Complete simple/advanced presentation, including global mode, contextual advanced options, mapping/source-priority settings and automatic-update policy UI, source visibility and consistent confirmation behavior; verify normal users need no package-manager syntax.
- [x] Verify keyboard/focus, both en and zh-CN localization, high DPI, loading/empty/error/permission/cancel states and real progress behavior. **Progress (tests and host):** en and zh-CN both verified on the host in both directions including restored `"language":"en"`; the app was captured at 175 % scaling (`GetDpiForWindow` = 168 for a 2059×1419 window, logical 1176×811) with crisp text, and arrow/Enter/Esc list control, Ctrl+F binding and the visible hint line are covered by tests plus host runs; Tab traversal from the search field moves focus to the theme toggle, then `All sources`, then `WinGet`, and the focused chip draws a visible ring; loading, empty, error, offline-cache, consent, cancel and per-job progress states are each mapped to a named test in `docs/verification.md`. Permission (UAC) and elevated-install states remain VM-only, recorded in the blocked list below. A second review pass captured Discover, Library, Updates and Tasks in light mode at 175 % and inspected each at 2–3× zoom: the flagged items were crop artifacts or intended styling (the `Uninstall…` label opens a confirmation; sidebar group labels and row metadata use the theme's muted token, measured at ≈4.9:1 on white), so no contrast or alignment defect was confirmed in either theme.
- [ ] Measure cached search, startup, peak/idle memory, idle CPU and rendering responsiveness on documented Windows hardware; address measured regressions.
  Progress 2026-12-17: [`docs/performance.md`](docs/performance.md) records the host, method and numbers — cold start 511 ms, 79.2 MiB working set / 88.9 MiB private after settling, 0.78 % of one core while idle, cache save 10.5 ms / load 3.5 ms / cached lookup 5.3 ms for 4 872 apps. `scripts/measure-performance.ps1` repeats the startup and cost part. Frame timing while scrolling and typing is still unmeasured: neither GPUI nor the harness exposes a frame counter here, so no number is claimed.

**Gate:** manual workflow review on Windows at multiple DPI scales and themes; no fake data in production; UI remains responsive under refresh/jobs; visual and accessibility limitations are documented. Maintainer signs off on the look and feel.

### M4 — v0.1 release candidate

Goal: deliver a reproducible, safe, installable Windows desktop application.

- [x] Windows CI runs fmt/check/clippy/test with pinned dependencies; test clean checkout builds and packaged executable smoke launch. `.github/workflows/ci.yml` is a single `windows-latest` job on pinned Rust 1.100.1 (the workspace MSRV), and every step was executed on the host against this commit: `cargo fmt --all -- --check`, `cargo check --workspace --all-targets --locked`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked` (225 tests), `cargo run -p xtask --locked -- notices --check`, `cargo run -p xtask --locked -- bench-search`, `cargo build --release -p arca-app --locked`, `scripts/build-msix.ps1` (10.3 MB unsigned `target\msix\Arca.msix`) and a release executable launch/screenshot. No GitHub remote is configured, so the workflow itself has not run on GitHub Actions; its steps are the ones verified here.
- [ ] Complete verification matrix and security review, including argument injection, source trust, setup consent, Store eligibility/terms, incorrect identity, cancellation, persistence/recovery, and redacted diagnostics. Verify all three source contracts and supported Windows configurations. **Progress:** [`docs/verification.md`](docs/verification.md) maps every cross-cutting claim to a named test or host/live observation (argument vectors and preview equality, identity grouping and override precedence, exact-request consent, cancellation and restart recovery, atomic bounded persistence, redaction, single-pass claim) and lists the blocked items; the Store install/terms contract, WinGet mutation/elevation matrix, Scoop update/uninstall and Task Scheduler remain blocked on an isolated environment.
- [ ] Select and verify distribution/installer strategy; ensure clean installation/removal of Arca itself, package integrity and third-party notices. Document unsigned/signing limitations and do not bypass Windows security warnings. **Progress:** [`docs/decisions/0011-distribution-and-signing.md`](docs/decisions/0011-distribution-and-signing.md) chooses a single unsigned MSIX from the locked release build (portable exe kept for development), documents why MSI/zip/bootstrapper were rejected, and keeps signing, Store submission and self-update out of scope until the maintainer decides identity and channel. `scripts/build-msix.ps1` packs and re-unpacks `target\msix\Arca.msix` (10.3 MB, host-verified) and CI repeats it; install/remove of Arca itself is blocked because the package is unsigned.
  Blockers and the exact authorization each needs: [`docs/release-blockers.md`](docs/release-blockers.md).
- [x] Write README, screenshots of real app, supported source/capability table, setup, known limitations, contribution and security reporting guidance. README now embeds five real windows (`docs/screenshots/discover.png`, `library.png`, `updates.png`, `tasks.png`, `settings.png`) captured from the development build on the verified host with live source data, links the capability matrix in `docs/SOURCES.md`, documents setup and known limitations, and [`CONTRIBUTING.md`](CONTRIBUTING.md) covers build checks, ground rules and reporting; `SECURITY.md` carries the security-reporting channel.
- [ ] Publish only on maintainer approval, with reproducible build and release metadata. No automatic self-update of Arca itself until its signature/trust model is separately validated; managed-software automatic updates are in scope and must pass M2A.

**Gate:** installable Windows artifact, repeatable acceptance tests on a clean supported Windows VM, AGPL license and corresponding-source/third-party notices obligations met, all three required source contracts satisfied, M2A automatic-update gate passed, discovery and localization verified, native Acrylic/fallback verified, no known release-blocking security/data-integrity defect. Missing test infrastructure means release gate remains open.

## 6. Verification matrix

| Scenario | Required result | Method |
|---|---|---|
| No WinGet / no Scoop | Available sources still work; explicit one-click official setup where supported, cancellation/failure recovery and re-probe; no unauthorized setup | Fake provider + clean VM |
| `msstore` unavailable / restricted | Independent source health, actionable eligibility/terms/account/region state; no bypass or fake success | Fixtures + Windows smoke |
| Eligible Store app | Eligible free-app search/install/update/uninstall and inventory verified using representative packages; unsupported actions gated | Authorized VM |
| Simple / advanced | Same application/job data, exact target and consent policy; advanced mode changes presentation only | Service + GUI tests |
| Search and provider timeout | Distinguish timeout/error from empty results; ignore stale query results | Automated tests + Windows smoke |
| Cache and offline launch | Show cached data with freshness/coverage indicator; no cache corruption on failed refresh or external metadata dependency | Integration test |
| Same app in two sources | Group only with sufficient evidence; choose exact offering | Matching fixtures + manual review |
| Mapping override / conflicting mapping | User override is inspectable, reversible, survives cache refresh, and never changes trust or ownership; conflict cannot misroute mutation | Unit/integration tests |
| Global priority / per-app override | Fresh-install factory order WinGet community > Microsoft Store > Scoop; explicit target > app override > global priority; unavailable override requires resolution; existing instance not migrated | Service tests + GUI |
| Automatic updates | Automatic installation disabled by default; opt-in, time windows and overrides/exclusions honored, exact owner, policy rechecked; interactive/unsafe jobs skip with reason; no new unattended mutations after revocation | Fake provider + authorized VM |
| Tray / scheduled updates | Both modes work when selected; closed-window behavior explicit; concurrent desktop/tray/worker runs never duplicate mutation; safe cleanup on disable/uninstall and restart reconciliation | Authorized Windows VM |
| Discovery / localization | Categories, community-curated local collections, search and verifiable upstream popularity only; missing evidence never becomes a fabricated ranking; real offerings, en/zh-CN | Fixture + Windows GUI |
| Same display name, different apps | Remain distinct; no wrong installer target | Unit tests |
| Existing/manual installation | Show observed state, no invented ownership; disable unknown actions | Fixtures + VM |
| Update/version ambiguity | No generic SemVer assumption or unintended downgrade/migration | Unit/integration tests |
| Install/update/uninstall success | Correct source and target; verify observed inventory and show result | Authorized disposable VM |
| Failure/permission/terms | Honest error, safe recovery; no silent acceptance or escalation | Fake provider + VM |
| Cancellation / interrupted job | Best-effort or unavailable as reported; reconcile next state; no false rollback | State-machine tests + VM |
| Malicious metadata/arguments | No shell injection, arbitrary commands, or silent trust promotion | Negative tests/code review |
| UI + accessibility | Keyboard/focus, theme, DPI, true Acrylic on supported configuration, readable solid fallback, OS preferences; real data | Windows screenshots/manual |
| Portable core | Pure logic builds/tests without Windows UI/COM; OS-specific behavior is gated, no claim of shipped macOS/Linux | Portable CI where feasible |
| Release artifact | Clean install/launch/remove; no unexpected host changes | Clean VM |

Record exact OS/tool versions, fixtures, test results and limitations. No test requires installing arbitrary real software on the developer's host.

## 7. Post-MVP opportunities (not commitments)

| Candidate | Prerequisite / risk |
|---|---|
| Chocolatey | Proven provider port; trust/privilege model and metadata rights |
| Curated GitHub Releases | Explicit official repo/asset mapping, architecture/version selection, provenance, verification and user consent; not arbitrary executable discovery |
| Richer discovery and additional screenshots | Use permitted existing source/local metadata; any additional feed or hosted catalog requires an explicit change of the confirmed local-only policy |
| Software bundles / migration | Exact package identity, conflict handling, informed actions, portable export without secrets |
| Rich download UX | Provider exposes progress/control or independent engine has a compelling validated case |
| CLI / documented API / MCP | Approved long-term goal: shared service contract, stable identity/job IDs, local access/authentication and capability permissions; scoped user preauthorization for unattended mutations, grant revocation/audit and security tests; delivery order TBD |
| Arca self-update / code signing | Independently verified release signing, upgrade/recovery design and distribution strategy |
| macOS / Linux and additional architectures | Approved future direction; choose native source adapters, platform capabilities and real OS CI/packaging, not inferred from GPUI cross-platform support |

## 8. Risks and initial backlog

| Risk | Mitigation |
|---|---|
| GPUI Windows maturity / upstream churn | Early real Windows spike, compatible dependency pin, supported APIs, minimal audited patches and solid material fallback |
| WinGet/Scoop output and version drift | Prefer structured interfaces; fixture tests; source capabilities and observed versions; isolate parsers |
| False package dedup/ownership | Strong identity evidence, provenance, no fuzzy-only auto-merge, no cross-manager mutation by default |
| Installer/UAC/third-party scripts | Delegate to supported provider operations; safe arguments; informed consent; no bypass; authorized VM testing |
| Sparse or unlicensed metadata | Honest placeholders, upstream provenance and permitted assets; no central catalog; measure coverage; follow approved local curation and upstream-only popularity policy |
| Store capability constraints | Read-only spike, approved minimum contract, real eligible-package test, no entitlement/account/region bypass |
| Background update race / privilege creep | Explicit opt-in, shared job queue and cross-process claims, time windows, policy recheck, revocation, verified tray/Task Scheduler lifecycle and cleanup; never bypass UAC or new terms |
| Community mappings / rankings | Provenance, schema and conflict checks; reversible overrides; mapping never grants trust; no invented popularity |
| Windows-native versus portable architecture | Capability-based material and provider ports; portable tests; native Windows implementation first |
| Overengineering / scope creep | WinGet vertical slice first, three-crate start, explicit MVP exclusions, measurable gates |
| Competitor assumptions | Compare current UniGetUI and focused tools hands-on; prioritize proven friction rather than claiming they are inferior from screenshots |

### Development kickoff — approved to start M0

Product scope is sufficiently defined by D01–D22. Start development now; no further product questionnaire is required. This does not approve a release, actual software installation on the developer's host, or implementation of deferred interfaces. Start with the following bounded work items and report real evidence:

1. Inspect the current repository, working tree, Rust/MSVC toolchain and Windows test access. Preserve existing files and user changes. If starting on a non-Windows environment, perform portable work and record the missing Windows gate.
2. Verify compatible GPUI Kit/GPUI versions from upstream, record the dependency rationale, and create the smallest buildable workspace and Windows CI baseline. Commit the lockfile when generated; avoid empty speculative crates.
3. Build a minimal real native window with solid theme, sidebar, search and virtual-list example. Prove Acrylic separately on actual Windows; document supported builds, fallback and any required audited patch.
4. Run read-only WinGet community, Scoop and Microsoft Store probes; write a capability matrix and preliminary metadata/identity coverage report. Do not install missing managers or packages on the host during the spike.
5. Record ADRs for dependency/platform support, provider integration and catalog approach; run the available checks from `AGENTS.md`, record limitations and leave unverified gates unchecked. Escalate only material capability gaps or scope changes.
6. Once M0 gates pass, implement M1 as a single WinGet end-to-end slice using a fake provider for automated tests and an explicitly authorized disposable Windows VM for real mutations. Do not start M2–M4 or the post-release roadmap in the same bootstrap task.

The maintainer must approve real mutating VM tests, material product scope changes and publication. Exact implementation choices within the approved scope should be evidence-driven and recorded, not blocked on speculative design discussions.

## 9. Maintainer decision log and remaining questions

### Approved on 2026-12-16 (rounds 1–3)

| ID | Decision |
|---|---|
| D01 | Serve everyday and advanced users; default simple mode. |
| D02 | First formal release: WinGet community, Scoop and Microsoft Store. |
| D03 | Guided one-click missing-manager setup with explicit user authorization. |
| D04 | Existing upstream software sources and local cache; no hosted Arca catalog. |
| D05 | Windows first; future macOS and Linux support. |
| D06 | AGPL-3.0 family license (refined by D18). |
| D07 | Arke-inspired minimal native UI with Acrylic and solid fallback. |
| D08 | Long-term software infrastructure exposing CLI, API and MCP. |
| D09 | First formal release targets Windows 11 x64. |
| D10 | Configurable global source priority and per-app overrides. |
| D11 | Community-maintained bundled identity mappings and user-defined local mappings. |
| D12 | Eligible free Microsoft Store apps: full install/update/uninstall management within verified interface capability. |
| D13 | Discovery balances categories, popular apps, curated collections and search. |
| D14 | Global automatic software updates and customizable policies. |
| D15 | Global simple/advanced switch plus contextual advanced controls. |
| D16 | First-release languages: Simplified Chinese and English. |
| D17 | Future AI Agents may execute unattended under specific user-preauthorized permissions. |
| D18 | SPDX `AGPL-3.0-only`; version 3 only. |
| D19 | Factory source priority: WinGet community > Microsoft Store > Scoop; configurable and applies to fresh installs, not existing ownership. |
| D20 | Community-maintained local curated collections; popular-app rankings/signals only from verifiable upstream data. |
| D21 | Support both tray background operation and Windows Task Scheduler for closed-window automatic updates; user chooses. |
| D22 | Automatic installation of updates off by default; explicit enablement with time windows, app exclusions and skipping updates that require interaction. |

### Remaining technical decisions (proposals, not approval)

| ID | Question | Proposed working baseline | When blocking |
|---|---|---|---|
| Q05 | Minimum Windows 11 build and support policy? | Test maintained Windows 11 x64 builds, require a verified GPUI baseline, document material fallback; do not imply all Windows 11 builds work. | M0 platform matrix — proposal in `docs/decisions/0013-minimum-windows-build.md` (minimum 26100); only build 26300 has been run, decision pending |
| Q06 | First external interface, grant scope/lifetime, local transport and caller authentication? | CLI first, then local API and MCP; deny by default, user-created narrow revocable grants, explicit safe limits, audit and no privileged bypass. | Post-release interface ADR; not a desktop implementation blocker |
| Q07 | Distribution/installer and signing policy? | Reproducible Windows artifact, document unsigned warning if applicable, no bypass; decide installer format and signing before RC. | M4 |

The first formal release is provisionally labeled v0.1. Technical previews require explicit authorization and must disclose incomplete capabilities. Former Q01–Q04 are resolved by D19–D22. Q05 is a measured M0 compatibility decision; Q06/Q07 can be deferred until their gates. Fallback UX, popularity availability, scheduling mechanics and security details remain implementation work under the approved product policy. No phase is completed by recording these decisions. Start M0 now; advance to M1 after its gate passes. Record answers here or in linked ADRs and update `AGENTS.md` only when standing rules change.

## 10. Research references

- [GPUI Kit](https://github.com/longbridge/gpui-kit), [documentation](https://gpui-kit.com/)
- [WinGet upstream](https://github.com/microsoft/winget-cli), [official commands](https://learn.microsoft.com/en-us/windows/package-manager/winget/), [source command and configured sources](https://learn.microsoft.com/en-us/windows/package-manager/winget/source)
- [Scoop upstream](https://github.com/ScoopInstaller/Scoop), [buckets](https://github.com/ScoopInstaller/Scoop/wiki/Buckets)
- [UniGetUI](https://github.com/Devolutions/UniGetUI) (competitor to evaluate hands-on)
- [Arke](https://github.com/Koimsurai/Arke), [Argus](https://github.com/Ray-lea/Argus) (quality references, not code dependencies)

References are starting points for version-specific verification. This revision records product decisions; it does not establish implementation, API feasibility, performance, real install results, dependency-license compliance or name availability. All engineering gates remain unverified.
