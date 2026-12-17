# Verification matrix

Evidence for the cross-cutting safety and correctness claims in [`AGENTS.md`](../AGENTS.md). Source-by-source capability evidence lives in [`SOURCES.md`](SOURCES.md); this page covers the properties that hold across all sources, plus the gaps that remain blocked.

Legend: **test** = deterministic test in the workspace (`cargo test --workspace`), **host** = read-only observation on the verified host, **live** = a consented mutation performed once, **blocked** = cannot be verified here without a disposable Windows environment or maintainer authorization.

## Argument handling and injection

| Claim | Evidence |
| --- | --- |
| No shell string is ever built from package data | **test** `arca-providers/src/runner.rs::request_keeps_arguments_verbatim`, `winget.rs::exact_arguments`, `scoop.rs` command construction tests; providers pass `Vec<String>` to `Command::new(...).args(...)`, no `cmd /c`, no PowerShell interpolation |
| The consent preview equals the executed arguments | **test** `winget.rs::the_preview_matches_the_arguments_that_run` |
| Package ids/sources are validated before use | **test** `arca-core/src/package.rs` id validation, `grouping.rs` grouping tests, `arca-storage/src/mappings.rs::rejects_oversized_or_control_character_text` |
| WinGet mutations pin locale and interactivity | **test** `winget.rs::mutations_pin_the_output_locale`, `mutation_arguments` |
| A manager is never taken from the Windows search order | **test** `runner.rs::a_bare_name_is_resolved_only_from_a_trusted_directory` (`winget` resolves under `%LOCALAPPDATA%\Microsoft\WindowsApps`), `a_name_absent_from_every_trusted_directory_is_refused`, `a_configured_path_is_used_as_it_is`; the manager is resolved to `WindowsApps`/`System32` before spawn |
| A mutation for a foreign source never runs | **test** `winget_parse.rs::a_mutation_for_another_source_is_refused_before_any_process_runs` (provider `Winget`+source `msstore`, and provider `Scoop`+source `winget`, both refused before the CLI) |
| The consented scope reaches the manager instead of being dropped | **test** `operation.rs::the_consented_scope_reaches_the_provider` (a machine-scope request is recorded as machine scope by the fake provider), `winget.rs::an_observed_scope_reaches_the_manager` (`--scope user`, `--scope machine`, and no flag for an unknown scope); **host** `winget list --id 7zip.7zip --exact --scope machine` returns the installed 26.06 while `--scope user` answers `No installed package found matching input criteria`, so the flag narrows the way the adapter assumes. A scoped Store request and a machine-scope Scoop request are refused (`a_scoped_store_request_is_refused_instead_of_pretended`, `a_machine_scope_scoop_request_is_refused_before_any_command_runs`) |
| The preview refuses what the source does not offer | **test** `providers::lib::an_operation_the_source_does_not_offer_prints_no_command` (Scoop update, Store uninstall) |

## Identity and routing

| Claim | Evidence |
| --- | --- |
| Names alone never merge offerings | **test** `grouping.rs::names_never_group_without_a_mapping`, `arca-app/src/catalog.rs::equal_names_from_distinct_packages_stay_separate` |
| Overrides outrank bundled mappings, delivery order irrelevant | **test** `grouping.rs::an_override_on_a_later_ref_outranks_a_bundled_mapping`, `mappings.rs` conflict tests |
| Canonical keys are unambiguous | **test** `grouping.rs::colon_containing_identifiers_do_not_collide` |
| Operations never silently switch source or duplicate an install | **test** `arca-service/src/operation.rs` routing tests, `source_policy` precedence tests |
| Update/uninstall use the observed owner | **host** Library shows WinGet-attributed installations with observed ownership; unknown ownership renders as unknown |
| An installed, current package is not offered an update | **test** `shell.rs::an_installed_package_is_offered_an_update_never_a_second_install` (equal versions → `UpToDate`, unknown offer keeps the update path) and `operation.rs` reconciliation requires the version to change even when a version is pinned |
| A curated collection only offers what this machine can install | **test** `shell.rs::a_curated_collection_hides_what_its_source_cannot_offer_here` over the shipped file: with only Scoop ready, every Winget entry is hidden and the missing source is named once |

## Consent

| Claim | Evidence |
| --- | --- |
| Consent must cover the exact request | **test** `operation.rs::consent_must_cover_the_exact_request` |
| The consent card names source, id, version, agreements and device changes | **host** cards opened and canceled without running anything for WinGet install, WinGet update, WinGet uninstall, Scoop install and Scoop uninstall; **test** `providers::lib::the_preview_names_the_manager_that_will_run` and the Store caveat branch is covered by `shell::tests` rendering the request (no Store mutation has been consented on this host, because no Store package could be resolved from its inventory) |
| Agreements are never accepted implicitly | **test** preview argument test; **host** preview shows the `--accept-*` flags it would add |

## Cancellation, failure and recovery

| Claim | Evidence |
| --- | --- |
| Provider cancellation settles as `Canceled`, not success | **test** `operation.rs::canceled_provider_calls_settle_as_canceled` |
| Malformed provider output fails closed | **test** `winget_parse.rs` fixtures, `scoop.rs` parsing tests, `catalog_cache.rs::corrupt_json_is_reported` |
| Every task record states how long ago it ran | **host 2026-12-17** Tasks listed seven `waiting` records, each with `3 h ago` at its right edge |
| A pointer hover marks the row it would open | **host 2026-12-17** Library open, pointer parked over a row: exactly that row drew the hover background while its neighbours did not (same treatment on update rows) |
| Missing manager or source failure is a normal, explained state | **test** `catalog.rs` broken-provider status paths; **host** status line reports `Scoop unavailable` with WinGet/Store still running; **host 2026-12-17** launched with `%LOCALAPPDATA%\Microsoft\WindowsApps` removed from `PATH`, so `winget` really was absent: Settings showed `WinGet Missing` and `Store Missing`, each followed by the probe message and the three setup lines (`Prerequisite: nothing to sign in to...`, `What changes: the App Installer package is installed or repaired...`, `Official step: open the Store page for product 9NBLGGH4NNS1 and choose Install.`), with `Scoop Ready · 0.6.0` beside them |
| Restart recovery keeps durable job records and never retries blindly | **test** `arca-runtime/src/audit.rs::records_append_and_read_back_in_order`, `a_missing_log_reads_as_empty`, `worker.rs` per-entry re-evaluation, `update_plan.rs` policy tests |
| An unattended update is skipped unless its interaction facts are known | **test** `update_policy.rs::unknown_interaction_facts_are_never_assumed_quiet`, `update_plan.rs::unknown_interactions_skip_every_candidate`, `worker.rs::unknown_interaction_facts_skip_without_mutating`; **host** dry pass over 51 real upgrades logged `waiting <id> <version> Arca cannot tell whether this update needs a prompt.` for every row and performed no mutation |
| Only one maintenance pass mutates at a time | **test** `claim.rs::concurrent_contenders_produce_exactly_one_owner`, `a_stale_claim_is_taken_over_once`, `worker.rs::a_second_pass_while_claimed_reports_already_running` |
| Install, observe and remove a real package through the adapter | **live 2026-12-17**: `cargo test -p arca-providers --test live_winget -- --ignored` installed `jqlang.jq` at machine scope, observed `jqlang.jq 1.8.2 · ownership Observed { provider: Winget } · name Some("jq")`, removed it and confirmed it was gone (13.3 s). A first attempt at user scope was refused by WinGet because the shell is elevated, and the adapter reported `PermissionDenied { reason: "winget install exited with Some(-1978335107): The requested operation is not permitted from an administrator context …" }` rather than a generic failure |
| Cancellation during installer execution | **blocked**: WinGet cannot cancel an installer once it starts; the UI states this instead of faking progress |

## Performance

| Claim | Evidence |
| --- | --- |
| A cached search answers without a user-visible wait | **test** `xtask bench-cache`: 5.3 ms cached lookup for 4 872 apps; see [`performance.md`](performance.md) |
| Startup does not wait on any source | **host** release build: 511 ms from launch to a visible window, 79.2 MiB working set afterwards |
| Long lists render only their visible rows | **test** `shell.rs::the_visible_rows_are_the_indices_the_list_renders`: the installed list renders a virtual list over one index list rebuilt when the query, the filter or the inventory changes, so a frame does not filter or clone the whole inventory; the Discover list reuses its cached row geometry |

## Untrusted identifiers

| Claim | Evidence |
| --- | --- |
| An id that renders differently from the bytes executed is rejected | **test** `arca-core` `identifiers_reject_invisible_formatting_characters`: `moc.elgoog\u{202E}`, `wing\u{200B}et`, `Git\u{FEFF}.Git` are refused; ordinary non-ASCII words stay legal |

## Persistence

| Claim | Evidence |
| --- | --- |
| Preferences, mappings and cache are versioned and readable forward | **test** `preferences.rs::version_one_preferences_still_load_with_factory_policy`, legacy `closed_window` codes, `mappings.rs::unsupported_version_is_rejected`, `catalog_cache.rs::newer_schema_is_rejected_and_file_is_preserved` |
| Corrupt files are reported and left untouched | **test** `preferences.rs::corrupt_file_is_reported_and_left_intact`, `invalid_update_window_is_reported_as_corrupt` |
| Writes are atomic and bounded | **test** `preferences.rs` save/load round-trip tests and `catalog_cache.rs` round-trip write through `atomic::write_atomic` (temp file then rename); reads are capped by `atomic::read_capped` and `preferences.rs::an_oversized_preferences_file_is_refused_without_being_read` proves a 64 KiB+1 file is refused with the file left intact. Writes are not capped on the write side: the content is Arca's own bounded structure, not provider data |
| Cache writes land in the order they were made | **test** `shell.rs::the_newest_cache_snapshot_is_the_one_a_writer_saves`: one writer runs at a time through `CacheSpool`, a snapshot queued while it saves is handed to the same writer, and the superseded snapshot is never the one written |
| The Tasks page does not re-plan every update on every frame | **test** `shell.rs::a_plan_is_only_rebuilt_when_its_inputs_move`: the previewed plan is reused until the instance count, the update count, the minute of day or the policy changes |
| User overrides survive a cache refresh | **test** `mappings.rs::round_trip_preserves_groups` (writes, reloads and resets overrides) |

## The release pack

| Claim | Evidence |
| --- | --- |
| The packed artifact starts | **live** 2026-12-17: `target/release/arca-app.exe` from the packed build launched unelevated, reported a window titled `Arca` after 6 s and exited on request (pid 58 556); no dialog appeared, so nothing on this host was changed |
| A release pack carries the executable, the licence and the notices, and its checksum is published | **host** `scripts/package-release.ps1` on 2026-12-17 wrote `target/dist/arca-0.1.0-alpha.1-x64-portable.zip` holding `Arca.exe` 30 766 080, `LICENSE` 34 020, `README.md` 15 904 and `third-party-notices.md` 33 858; the pack after the review fixes measured 10 642 853 bytes (`b1479ba8cbccf7345bc2aa5b73098b3a1a9205733bf1007b98826c6fae585bcd`) and the pack after the tray, scope, cache-order and fallback work measured 10 646 465 bytes, which is what `SHA256SUMS.txt` currently reads (`d58891a60e8030869924f1bb59b05ae2eb52b83b5930b8ee9c6ac72136012f84`) |
| The pack signs nothing and installs nothing | **host** the script only runs `cargo build`, `Compress-Archive` and `Get-FileHash`; it never imports a certificate, never calls `signtool` and never touches a trust store |
| An EXE installer exists | **not verified** — `packaging/arca.iss` has never been compiled: this host has no Inno Setup, and installing one is a host change the maintainer has not authorized. The script says so and still produces the ZIP |
| Installing and then removing Arca itself leaves nothing behind | **not verified** — needs either a signed package or a disposable machine; see `docs/decisions/0011-distribution-and-signing.md` |

## Honest absence

| Claim | Evidence |
| --- | --- |
| A missing manager offers its official page and installs nothing itself | **test** `shell.rs::a_missing_manager_offers_the_page_it_is_installed_from`: `WinGet`/`Store` resolve to `ms-windows-store://pdp/?ProductId=9NBLGGH4NNS1`, `Scoop` to `https://scoop.sh/`, an unknown label to nothing; the handler only calls `cx.open_url`, so the page — not Arca — performs the install. The button itself has not been seen on screen: the host's desktop input needs the maintainer's permission, so this row rests on the unit test and on the untouched rendering path around it |
| A failed search shows the cached snapshot and its age, never an empty list | **test** `shell.rs::a_failed_search_falls_back_to_the_cache_or_says_why` over `search_display`: with a cache the result carries `cached_at = 1_700_000_000` and the failing source stays listed; without one the failure names the source and its message; fresh results ignore the cache |
| A curated collection cannot acquire a popularity signal by schema drift | **test** `crates/arca-storage/src/collections.rs::a_collection_cannot_carry_an_invented_popularity_signal`: the payload types refuse unknown fields (`deny_unknown_fields`), so a `popularity` or `downloads` key fails to parse; the bundled file carries its provenance prose in a `note` field that is never rendered as a rank |

## Installed software identity and icons

| Claim | Evidence |
| --- | --- |
| A row shows the name the manager reported, and still shows something when it reports none | **host + test** on this host the Library reads `7-Zip 26.06 (x64)`, `Agentero`, `Alma` instead of `7zip.7zip` and its neighbours, each with the program's own icon; `crates/arca-providers/src/winget.rs::inventory_keeps_only_rows_attributed_to_this_source` asserts the parsed `display_name` and `label()`, and `InstalledInstance::label()` falls back to the id for a row with no name |
| Typing the program's name finds the row | **test** `shell.rs::a_row_is_found_by_the_name_the_manager_reported`: `7-Zip 24.09 (x64)` is found by `7-zip` and by `7zip`, not by `git` |
| The icon comes from the program itself, not from a bundled asset | **host** `icons.rs::a_real_program_yields_pixels` extracts `notepad.exe` through `SHDefExtractIconW` and requires more than eight distinct colours; `the_uninstall_keys_name_some_installed_program` reads this machine's `Uninstall` keys and requires absolute paths only; on screen the Library rows carry real icons (see `docs/screenshots/library.png`) |
| An icon that cannot be read costs one lookup, not one per frame | **test** `icon_cache.rs::a_batch_that_produced_nothing_marks_the_names_answered` and `a_known_name_is_not_asked_for_twice`: a name with no icon is remembered as answered, and a pending name is never queued twice |
| A malformed `DisplayIcon` value cannot point somewhere invented | **test** `icons.rs::a_relative_or_empty_value_is_refused`, `a_comma_inside_a_path_is_not_an_index`, `an_unquoted_value_may_still_carry_an_index` |

## Source health and the Discover page

| Claim | Evidence |
| --- | --- |
| A probe the machine had to kill is asked again before the source is called broken | **test** `winget.rs::a_probe_that_was_killed_is_asked_again_before_it_is_called_broken` (two waits, the second longer) and `a_probe_that_never_answers_names_the_wait_it_gave_up_on`; **host** the Library header reads `WinGet 1.30.320 · Store 1.30.320 · Scoop 0.6.0 · 103 installed packages` where an earlier build read `WinGet broken` |
| The Store version is the App Installer version both WinGet sources run through, not a second number | **test** `winget.rs::msstore_offers_installing_and_refuses_the_rest` keeps the Store's capability set distinct; **host** both rows read `1.30.320` because both go through the same App Installer |
| A collection card says which packages it references | **test** `shell.rs::a_curated_collection_hides_what_its_source_cannot_offer_here`; **host** `docs/screenshots/discover.png` shows chips under each card and the page now fills most of the window |
| Settings does not offer a move that cannot happen, and says "nothing excluded" when nothing is | **host** `docs/screenshots/settings.png`: the first priority row has no Up button and the last no Down button, and the window line reads `Window 03:00–05:00 · nothing excluded` |

## Supported Windows builds

| Claim | Evidence |
| --- | --- |
| A build older than the tested one is named rather than silently tolerated | **test** `windows_version.rs::the_floor_is_the_24h2_build` (26100; 22631 refused, 26100 accepted) and `an_unreadable_build_is_not_treated_as_a_short_one`; the shell draws `This build of Windows is {build}; Arca is tested on {minimum} and newer, so parts of it may not work.` above the content when `is_supported` is false |
| The floor matches the release decision rather than a guess | [`decisions/0013-minimum-windows-build.md`](decisions/0013-minimum-windows-build.md): Windows 11 24H2, build 26100, with the tested build recorded as 26300 |

## Measured performance

Measured on this host (Windows 11 build 26300, Ryzen-class x64, 175 % scaling, release
build, live WinGet/Store/Scoop data) with the diagnostic log switched on by
`ARCA_FRAME_LOG`:

| Claim | Evidence |
| --- | --- |
| The window appears in under a second | 509 ms from `Start-Process` to a non-zero `MainWindowHandle`, measured by `pwsh` over three runs (509, 525, 525 ms) |
| Memory stays under 100 MB with 103 installations and 49 updates loaded | working set 78.9 MB, private bytes 88.2 MB, 45 s after launch and after the Library loaded |
| An idle window costs almost no CPU | 0.05 % of the machine over a 20 s sample (`TotalProcessorTime` delta / wall time / `ProcessorCount`) |
| Building the shell's view costs a fraction of a frame | 335 builds while stepping the Library with 80 arrow keys: p50 0.12 ms, p95 0.16 ms, p99 0.19 ms, max 0.38 ms, none over 8 ms (`crates/arca-app/src/frames.rs`, one JSON line per build) |
| Search and cache stay inside their ceilings | `cargo run -p xtask --locked -- bench-search`: cold merged search 0.64 ms, warm repeat 0.53 ms, catalog build 41.6 ms against ceilings of 250 ms and 1500 ms; `-- bench-cache`: save 8.0 ms, load 3.2 ms, cached lookup 5.3 ms over 4872 apps |

The render number measures the view construction the app is responsible for, not the GPU's
present; gpui 0.3.0's own frame collector is not wired to the window in this release, which
is why the log times `Render for Shell` instead.

## Ownership boundaries

| Claim | Evidence |
| --- | --- |
| A deadline ends the installer the manager started, not just the manager | **test** `runner.rs::a_deadline_ends_the_installer_the_manager_started`: a PowerShell manager starts a 120-second `ping`, records its pid, then hangs past an 8 s deadline; the run returns `ProviderError::Timeout` and the recorded pid is gone from `tasklist`, because the child is assigned to a job object that `TerminateJobObject` ends (falls back to killing the manager alone when a job cannot be created) |
| A failed automatic update is recorded once and never retried | **test** `worker.rs::a_failed_update_is_recorded_and_never_retried`: one mutation attempt, audit lines `running` then `failed` carrying the manager's refusal, and the inventory still reports `1.0.0` |
| The claim is per user, and that is a decision rather than an oversight | [`decisions/0014-per-user-ownership.md`](decisions/0014-per-user-ownership.md): a machine-wide claim needs administrator rights, which AGENTS.md §5 forbids the background path from acquiring; the overlap it would prevent is bounded by the per-mutation re-read, the ambiguity refusal, scope-carrying requests and no automatic retries |
| Arca never orders versions; the source decides what is newest | [`decisions/0014-per-user-ownership.md`](decisions/0014-per-user-ownership.md) and `operation.rs` reconciliation: versions are compared for equality against the pinned value only |

## Diagnostics and privacy

| Claim | Evidence |
| --- | --- |
| Diagnostics redact user paths wherever they appear | **test** `report.rs::redaction_scans_embedded_paths_and_variants`, `redact_rewrites_all_path_like_fields` |
| Reports and audit text are bounded | **test** `report.rs` caps tests; audit records store redacted provider messages |
| No telemetry or upload | Code review: no network client in the app; diagnostics are copied to the clipboard on request only |

## Language

| Claim | Evidence |
| --- | --- |
| Every interface sentence is translated, and the notification area speaks the language the app started in | **test** `i18n_parity` (every key used by the shell has a translation, tables stay in parity, no translation is blank), `tray.rs::the_menu_speaks_the_language_the_icon_was_started_in`, `a_label_is_encoded_as_nul_terminated_utf16`; the tray used to hardcode `Open Arca`, `Quit Arca` and the tooltip, and now takes `tray::Labels::for_language(language)` from `crates/arca-app/src/shell.rs:1494` |
| A diagnostic detail may stay English, and says so | Provider refusals, storage errors and mapping-apply failures are embedded verbatim in a sentence the interface translates (`Identity mappings were not fully applied: {warning}`, `WinGet is unavailable: {reason}`). Translating library error text would mean translating error codes into prose that drifts from the source, so the boundary is: interface sentences are localized, embedded diagnostics are not, and no screen shows a bare diagnostic without a translated sentence around it |

## Sources and Windows configurations

| Claim | Evidence |
| --- | --- |
| WinGet community search/details/inventory/update-check | **host** probes + fixtures (`SOURCES.md`) |
| Microsoft Store search, details and install | **host** read-only probes for search and details (`Pricing`, `Category`, `Terms of Transaction` parsed); **test** `winget_parse.rs::msstore_details_keep_unknown_version_absent`, `winget.rs::msstore_offers_installing_and_refuses_the_rest`, `a_pinned_store_request_is_refused_instead_of_pretended`, `a_store_mutation_failure_keeps_the_store_rules_with_the_reason`, `providers::lib::the_preview_names_the_manager_that_will_run`; a live Store install, and Store update/uninstall (the Store inventory is unobservable here), remain **blocked** on a disposable environment |
| A success the source cannot confirm is never claimed | **test** `operation.rs::a_source_without_inventory_gets_an_unverified_outcome_after_success` (`JobState::Unverified`, message "… reported success, but this source cannot report installed state, so the result was not verified") and `job.rs` terminal-state tests; no Store package was installed on this host |
| Scoop install, uninstall and their refusal paths | **live** 2026-12-17: `brotli` installed through Arca, the card showing `$ scoop install main/brotli`, and `scoop list` then reporting `brotli 1.2.1 main`; `Uninstall…` on its Library row showed `Uninstall brotli?` / `Source main · installed 1.2.1` / `$ scoop uninstall brotli` and confirmed to `Operation succeeded` with `no installed instance remains`, the header moving `103` → `102`; `scoop list` then reported no brotli and `where brotli` found nothing, and `scoop install main/brotli` restored it. A version-pinned Scoop request is refused (`providers` test `a_pinned_scoop_request_is_refused_instead_of_unpinned`). **host 2026-12-17**: `brotli` was reinstalled as 1.1.0 from a generated manifest while `main` still offered 1.2.1; `scoop status` answered `Scoop is up to date. Everything is ok!` both before and after `scoop update` refreshed the buckets, and `scoop list` showed `1.1.0 <auto-generated>`, so update checking stays unsupported rather than reporting no update for a package that has one |
| Categories come from the source's own tags | **host** 2026-12-17: the `compression` chip ran `winget search --tag compression` and the header read `WinGet 1.30.320 · Store 1.30.320 · Scoop 0.6.0 · tag: compression · 62 packages · the tag comes from the package's own manifest`, listing `360 Zip`, `7-Zip` 26.06, `AxCrypt`, `Bandizip` with the versions the source reports; **test** `providers::winget::tests::a_tag_search_keeps_the_match_column_out_of_the_version` and `a_tag_search_asks_the_source_for_that_tag` (the extra `Match` column never reaches the version) |
| The card names the manager that will actually run | **test** `providers::lib::the_preview_names_the_manager_that_will_run`; **host** 2026-12-17: a Scoop removal showed `$ scoop uninstall brotli` where it previously promised a winget command, and a WinGet removal showed `$ winget uninstall --source winget --id ByteDance.Feishu --exact ...` |
| WinGet install and uninstall | **live** 2026-12-16 on this host with maintainer authorization: Arca installed `jqlang.jq` 1.8.2 unelevated (consent card showed `winget install --source winget --id jqlang.jq --exact ...`, result `Operation succeeded` / `installed version 1.8.2`), `winget list --id jqlang.jq --exact` then reported 1.8.2, and the same package was later removed through Arca (`winget uninstall ... --version 1.8.2`, result `no installed instance remains`); `winget list --id jqlang.jq --exact` afterwards reported no match and `jq` is gone from `PATH`. No Arca-owned artefact remains on the host |
| WinGet update | **live** 2026-12-17: `7zip.7zip` 26.03 → 26.06 and `BurntSushi.ripgrep.MSVC` 15.2.0 → 16.0.0, each through the consent card showing `winget upgrade ... --version <offered>`, confirmed by `winget list` |
| The elevation matrix | **test** `an_elevated_user_scope_refusal_is_reported_as_permission_denied`; **live 2026-12-17**: driving a real user-scope install from an elevated shell produced `PermissionDenied { reason: "winget install exited with Some(-1978335107): The requested operation is not permitted from an administrator context on packages installed within the user scope. …" }`, which is the message the UI shows. A non-elevated GUI run of the same path still needs a separate account or VM |
| A detail-pane update runs the version it promised | **live** 2026-12-17: opening `ByteDance.Feishu` from Discover, `Update…` produced a card reading `offers 8.11.12` and `winget upgrade ... --version 8.11.12`, the result was `updated from 8.11.6 to 8.11.12`, and `winget list --id ByteDance.Feishu --exact` then reported 8.11.12 |
| A running operation survives closing its detail pane | **live** 2026-12-17: Escape right after confirming closed the pane, the docked card stayed and reported `Operation succeeded` / `updated from 8.11.6 to 8.11.12`; the Updates list dropped the row without navigating away |
| The device is re-read before an unattended mutation | **test** `worker.rs::a_changed_installation_or_offer_is_refused_before_mutating` |
| An interrupted unattended attempt is reconciled from the device | **test** `worker.rs::an_interrupted_attempt_is_reconciled_from_the_device`; the pass writes the attempt to the audit log before calling the manager |
| Two installations of one package are never guessed between | **test** `operation.rs::two_installations_of_one_package_are_never_guessed_between` |
| An installed package can be removed from its detail pane | **live** 2026-12-17: an installed WinGet package opened from Discover offered `Update…` and `Uninstall…`; the latter showed `Uninstall ByteDance.Feishu?` with `$ winget uninstall --source winget --id ByteDance.Feishu --exact --disable-interactivity --output-locale en-US --version 8.11.12`, and Escape left the device untouched |
| Submitting a query hands the keys to the results | **live** 2026-12-17: after `feishu` and Enter, the list appeared and `↓` then `Enter` opened the first result without Tab or a click; sent while the pane still read `Searching…`, the same keys did nothing |
| A hint never names a manager it is not about | **host** 2026-12-17: with scoop-first priority the Scoop pane shows `Source main` and now reads `The exact command and its agreement flags appear before anything runs.` instead of promising a winget install; the sidebar footer states `WinGet installs, updates and removes software. Scoop installs and removes. The Store installs only.`, matching what each adapter declares |
| An installed row opens the package it names | **live** 2026-12-17: clicking the text of a Library row and of an Updates row opened that package's detail pane with its installed version and its action; the buttons beside the row keep their own click targets |
| A row is exposed to assistive technology | **live** 2026-12-17: the Windows accessibility tree of the Library lists 103 `listitem` nodes reading e.g. `7zip.7zip 26.06 · scope unknown · observed by winget`; the Updates rows name the move, e.g. `id installed → offered` |
| The action stays visible under a long description | **live** 2026-12-17: the `7-Zip` detail pane keeps `Update…` pinned below the scrolling metadata instead of pushing it past the description |
| Windows 11 x64 | **host** Windows 11 build 26300.10251, 175% scaling; ARM64 and other SKUs **blocked** (no hardware) |
| High DPI, both languages, keyboard focus | **host** screenshots and UI Automation at 175%; zh-CN and en both exercised in the UI |
| Task Scheduler read path | **test** `scheduler.rs::a_missing_task_is_distinct_from_an_unreadable_one`, `only_the_requested_worker_counts_as_registered`; **host** the Settings card queried this account and showed `No Arca task is registered in Task Scheduler.` |
| Task Scheduler writes are refused unless proved | **test** `scheduler.rs::create_sends_the_exact_vector_then_reads_the_task_back`, `create_refuses_a_task_that_would_run_something_else`, `create_reports_schtasks_own_refusal_text`, `removal_tolerates_a_task_that_is_already_gone` |
| Localized console text stays readable | **test** `runner.rs::utf8_output_is_kept_as_written`, `oem_code_page_output_is_not_replaced_with_garbage` |
| A manager refusal is never reported as a missing manager | **test** `winget_parse.rs::an_elevated_user_scope_refusal_is_reported_as_permission_denied`, `provider.rs::OperationFailed`; before the fix an elevated run surfaced `provider is unavailable: winget install exited with Some(-1978335107): ... not permitted from an administrator context ...` |
| A finished operation re-reads observed state | **host** after the uninstall the library header moved `104` → `103 installed package(s)` and the filtered row disappeared without a manual refresh; after an update started from the visible update list that list re-checked itself and dropped the updated row |
| A visible list reloads when an operation ends there | **test** `shell.rs::only_the_visible_update_list_reloads_after_an_operation`; **host** `winget upgrade --id BurntSushi.ripgrep.MSVC --version 16.0.0` finished (`updated from 15.2.0 to 16.0.0`) and the update list refreshed without navigating away |
| The consent card stays clickable at any scaling | **host** at 175% DPI in an unmaximized window the card used to render past the window edge; it is now docked across the bottom with `Confirm uninstall` and `Cancel` fully inside the window |
| Library search filters observed inventory | **test** `shell.rs::the_library_search_matches_the_package_id_case_insensitively`; **host** typing `jq` in the library reduced 103 rows to the single `jqlang/jq` row |
| A row never offers an operation its source refuses | **test** `shell.rs::a_row_only_offers_uninstall_when_the_source_can`, `providers::tests::only_winget_community_declares_uninstall` |
| Every declaring source contributes observed inventory | **test** `catalog.rs::inventory_merges_sources_and_reports_only_real_failures`; **host** Library header `103 installed package(s)` with a `brotli · 1.2.1 · main · user scope · observed by scoop` row |
| Update checks go only to sources that declare them | **test** `catalog.rs::only_sources_that_declare_update_checks_are_asked`, `providers::tests::only_winget_community_declares_uninstall` |
| Escape cancels a pending confirmation first | **test** `shell.rs::escape_cancels_a_confirmation_before_it_closes_the_pane`; **host** `Update now` → card → Escape closed it with no job started |
| Close-to-tray only hides when that mode is selected | **host** with `closed_window: tray` in preferences, `WM_CLOSE` left the process running with no main window; the `Foreground` default ends the process. Tray-menu restore and quit were not exercised |
| Window materials actually composite the desktop | **host** desktop-capture pixels at 175 %: Solid `(10,10,10)`, Acrylic `(47,47,47)`, Mica `(34,35,35)`–`(91,92,94)` for the same window region |
| Scheduled registration, a real run and removal | **host** (maintainer authorization, 2026-12-17): Settings → *Scheduled updates* → *Register scheduled updates* → confirm created `Arca\AutomaticUpdates` from the quoted UTF-16 task document; `Get-ScheduledTask` then reported the release worker with `--update-worker`, interactive limited principal, daily trigger, `startWhenAvailable=True`, `onBatteries=True`, `PT2H`; `Start-ScheduledTask` returned `result=0` and the pass appended `pass-disabled-*` ("Automatic installation is off.") to `operations.jsonl`, visible in Tasks as `Automatic updates · scheduler · waiting`; *Remove the task* → confirm deleted it and `Get-ScheduledTask '\Arca\'` found nothing |
| A scheduled registration never inherits Task Scheduler's skip defaults | **test** `scheduler.rs::the_document_asks_for_a_run_that_is_not_skipped`, `the_document_is_written_as_utf16_with_a_bom`, `a_worker_path_with_an_ampersand_stays_valid_xml`; `worker.rs::a_disabled_pass_records_why_it_did_nothing` |
| A pass under a disabled policy still leaves a record | **test** `worker.rs::a_disabled_pass_records_why_it_did_nothing`; **host** audit entry 264 in `%LOCALAPPDATA%\Arca\logs\operations.jsonl` from the task's own run |

## The read-only gate

| Claim | Evidence |
| --- | --- |
| The read-only gate notices an Arca scheduled task | **host** `scripts/verify-readonly.ps1` queries `Arca\AutomaticUpdates` (the name `arca_runtime::scheduler::TASK_NAME` registers) through `Get-ScheduledTask` and fails when it exists; on this host it is absent and the script reports 14 passing checks |

## Running the blocked checks

`scripts/verify-readonly.ps1` runs every check that is allowed before the mutation gate (manager probes, inventories, the exact winget mutation flags and schtasks switches against the installed clients, scheduled-task query, headless dry pass, release artifacts, Sandbox state) and exits non-zero if any fails. On this host it reports 14 passing checks, including `winget install`/`upgrade`/`uninstall` accepting all 25 flags Arca passes and `schtasks` documenting the `/Create`, `/Query`, `/Delete` verbs with `/TN`, `/XML`, `/F`, `/RU`:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/verify-readonly.ps1
```

The authorized procedure for the blocked items — exact commands, what must be observed rather than assumed, and the evidence each row needs — is [`docs/runbooks/mutation-verification.md`](runbooks/mutation-verification.md).

## Blocked work

1. WinGet mutation and elevation matrix, Scoop update/uninstall, a live Store install and Store eligibility/terms/account/region failures — need a disposable Windows VM with a reset strategy.
2. Closed-window updates under a registered task — registration, removal and one scheduled run are verified on the host (see above), but a run that is *eligible* to mutate (policy on, in-window, non-interactive packages), the mode transitions and the missed-run behaviour still need a disposable VM.
3. MSIX install/remove of Arca itself — the package is unsigned; installing it bypasses Windows integrity warnings, which this project does not do.
4. Signed distribution and release publishing — maintainer decision.