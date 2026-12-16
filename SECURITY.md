# Security and threat model

Arca runs as an unprivileged per-user Windows desktop application and drives
package managers that are already installed on the device. It has no account
system, no telemetry, and no Arca-operated service. This document states what
Arca trusts, how it executes provider commands, what consent and unattended
update rules apply, and what is still unverified.

## Reporting a vulnerability privately

> **Maintainer action required:** add the private vulnerability reporting
> channel here before publishing this document (for example, a repository
> private vulnerability reporting link or a monitored mailbox). No private
> reporting channel is configured in this repository yet; do not invent one in
> downstream copies.

Please report suspected vulnerabilities privately through the channel above.
Do not open a public issue or publish exploit details before the report has
been acknowledged and a disclosure plan agreed. A useful report includes the
Arca version or commit, Windows build, reproduction steps (prefer read-only
steps), expected versus actual behavior, and the security impact. Do not
include credentials, personal data or other sensitive local information.

## Trust model and boundaries

- **Provider output is untrusted data.** Package ids, versions, manifests,
  descriptions, release notes, URLs, publisher names, installers and error text
  from WinGet, Microsoft Store (`winget msstore`) and Scoop are treated as
  untrusted input. They are parsed into typed values and displayed; they are
  never interpreted as shell commands, scripts or trusted configuration.
- **Sources are not trusted to cross identities.** Every package identity is
  source-qualified (`provider`, `source`, `id`). Display names never match or
  merge packages; cross-source grouping uses only exact, validated members from
  the bundled mapping file and local user mappings
  (`docs/decisions/0010-identity-mappings.md`). Routing chooses a source
  explicitly rather than silently substituting one.
- **Local-first state.** Preferences and user mappings live under
  `%APPDATA%\Arca`; rebuildable observations, logs, and the pass lock live
  under `%LOCALAPPDATA%\Arca`. Corrupt, invalid, or newer-schema preference,
  mapping and cache files are reported and left byte-identical rather than
  partially applied or overwritten. No local file contains credentials.
- **No Arca network traffic.** The app itself does not send telemetry or
  contact a hosted catalog/mapping service. The underlying package managers it
  invokes may access their own sources over the network; opening a homepage or
  the Store hands off to the browser or Microsoft Store.

## Command execution

Provider commands are spawned with a fixed executable name/path and an argument
vector (`Command::new(program)` with separate arguments). There is no shell, no
`cmd /c`, no `Invoke-Expression`, and no interpolated script text.

- **WinGet** (`winget.exe`): every source query runs with
  `--disable-interactivity --output-locale en-US`. Details and mutations use
  `--source <source> --id <id> --exact`. Install and update add
  `--accept-package-agreements --accept-source-agreements` only when a mutation
  request is being executed after consent; uninstall does not pass agreement
  flags. An optional `--version` is accepted only after validation: trimmed,
  non-empty, at most 128 bytes, and containing no whitespace or control
  characters. An invalid or missing identity/version is rejected before the CLI
  runs.
- **Scoop**: the adapter never builds a PowerShell command from package names.
  It runs PowerShell with `-NoProfile -NonInteractive -Command` and one of two
  fixed bridge strings that set UTF-8 output encoding and invoke
  `& $env:ARCA_SCOOP_SCRIPT $env:ARCA_SCOOP_COMMAND [ $env:ARCA_SCOOP_ARGUMENT ]`.
  Dynamic values are passed only through those environment variables. Version-
  pinned Scoop operations are refused before any command.
- **Process runner**: stdin is null, stdout/stderr are piped, Windows
  `CREATE_NO_WINDOW` is used, and every command has a deadline; on timeout the
  child is killed and the call fails with a timeout error. A missing executable
  is reported as unavailable, and permission denial is distinguished from a
  generic failure. Output is decoded lossily as UTF-8.
- **Timeouts**: WinGet 10 s health probe, 30 s queries, 60 s inventory, 15 min
  install, 5 min uninstall; Scoop 15 s probe, 120 s search, 60 s info/list, and
  10 min for mutations.
- **External links and identifiers**: a package homepage is offered as an
  external action only when it is an absolute `http(s)` URL without spaces
  (`javascript:`, `file://`, `ftp://` and other schemes are rejected by tests).
  The Store page handoff builds
  `ms-windows-store://pdp/?ProductId=<id>` only for 1–32 ASCII alphanumeric
  product ids parsed from `msstore` details; no other Store URI is constructed.

## Elevation and privilege

- Read-only probes and mutations run with the current user's token. Arca
  contains no UAC bypass, no elevation request code, no Windows service, no
  SYSTEM execution, and no hidden startup registration.
- Package managers or their installers may themselves show a UAC prompt (for
  example, machine-scope or MSI packages). Arca does not answer, automate or
  bypass that prompt; `--disable-interactivity` prevents WinGet from prompting
  interactively in the first place, and a denied or failed elevated operation
  is recorded as failed.
- The planned Task Scheduler action, if ever registered by an explicit user
  action, is a per-user daily task (`\Arca\AutomaticUpdates`) built with
  `/RL LIMITED` and the same binary's `--update-worker` flag. No task is
  registered, changed or removed by this build; the `schtasks` argument
  builders do not register anything themselves.
- The automatic-update policy includes skip reasons for elevation needs and
  interactive installers, and the headless worker never answers a prompt.

## Consent and mutation execution

- A mutation request carries the exact source-qualified `PackageRef`, an
  optional version, and scope. The UI shows the exact package identity and a
  confirmation card naming the operation, and only then constructs a `Consent`
  for that one request. No mutation runs without explicit confirmation.
- The service independently revalidates that the request's provider matches the
  service provider, that the provider advertises the capability, and that the
  recorded consent covers the exact request. Neither the UI nor callers can
  skip these checks.
- One mutation is executed per call off the UI thread; there is no automatic
  retry and no concurrent foreground mutation. Failures settle as `Failed` and
  cancellation as `Canceled`.
- Success is never inferred from the provider's exit code. After the call, the
  service lists installed instances and reconciles the exact identity: install
  must be present (and match the requested version when given), update must be
  present and either match the requested version or have changed when no
  version was requested, and uninstall must leave no instance. A mismatch or an
  inventory failure after the mutation settles as `Failed`.
- Microsoft Store mutations are disabled. Scoop advertises only install, which
  was exercised once in a live consented run; Scoop update and uninstall remain
  closed. WinGet install, update and uninstall are implemented but not verified
  in a real environment (see `docs/SOURCES.md`).

## Unattended automatic updates and revocation

- Automatic installation is off by default. The default maintenance window is
  03:00–05:00 local time (end exclusive; crossing midnight is supported), and
  the policy stores exact `(provider, source, id)` exclusions.
- Policy evaluation precedence: disabled; unknown ownership; excluded; outside
  window; no available update (including available version equal to installed);
  new terms; elevation required; interactive installer; app running; then
  allowed. Ownership must be observed for the same provider that installed the
  package.
- The headless worker (`arca-app --update-worker`) is the same binary with no
  GUI; the separate `arca-worker` binary wraps the same pass and accepts
  `--dry-run`. It re-reads preferences, claims the pass, queries WinGet
  community updates, plans against the policy, and executes allowed updates
  through the same consented service path with a programmatic consent for that
  exact request. It never installs new applications, never answers a prompt
  and never retries a mutation. `--dry-run` evaluates and records decisions
  without asking the provider to mutate anything.
- **Revocation**: turning automatic installation off makes the pass return
  `Disabled` with no mutations; narrowing the window or adding an exclusion
  causes the affected updates to be skipped on the next pass; each pass reads
  preferences fresh before evaluating anything. An update already executing
  when preferences change finishes as its own recorded outcome with no retry.
- **Pass exclusion**: one exclusive claim file
  `%LOCALAPPDATA%\Arca\locks\update-pass.lock` (create-new, holding `pid` and
  `started_at_unix`) prevents a second pass or a foreground mutation from
  running concurrently. A live claim blocks another pass; a stale claim (older
  than 30 minutes) or unreadable claim may be reclaimed; a claim is released
  only by its owner.
- **Known gap**: the headless worker supplies default interaction flags
  (`requires_interaction`, `requires_elevation`, `new_terms`, `app_running` all
  false) because it cannot observe those facts. The policy supports those skip
  reasons and foreground planning can receive them, but the current unattended
  WinGet pass does not populate them; it relies on non-interactive flags and
  provider behavior instead. This needs disposable-VM verification before
  considering unattended updates safe.
- No tray timer or registered Task Scheduler task runs in this build, so
  nothing updates while the main window is closed or after Arca quits.

## Diagnostics, logs and redaction

- Audit records are appended locally to
  `%LOCALAPPDATA%\Arca\logs\operations.jsonl` with only these structured fields:
  `id`, `kind`, `provider`, `source`, `package`, `version`, `state`, `message`,
  and `at_unix`. The audit module explicitly records no credentials, no full
  command lines and no user paths beyond the package identity. The file rotates
  to `operations.jsonl.1` at 4 MiB, keeping one previous file; the Tasks view
  reads the current file only.
- Failure details come from the provider error message (for example a tool's
  first reported line) and are stored in the audit `message` field and the
  session's task state. There is no separate redaction pass or log-export
  feature, and no guarantee that arbitrary provider error text is free of local
  paths or other sensitive strings; review a log before sharing it.
- Opt-in diagnostics are written only when `ARCA_DIAGNOSTICS=1`. Each entry
  contains `at_unix`, a short label (for example `first_shell` or `search`) and
  elapsed `millis` in `%LOCALAPPDATA%\Arca\logs\diagnostics.jsonl`; no provider
  output or user data is written. The file rotates to `diagnostics.jsonl.1` at
  2 MiB. Diagnostics never leave the machine and there is no upload or export.
- Preferences and mappings are versioned JSON files under `%APPDATA%\Arca`;
  the page cache under `%LOCALAPPDATA%\Arca\cache` is rebuildable. None of these
  stores credentials or tokens.

## Known security limitations

- No independent security audit has been performed.
- WinGet install/update/uninstall, elevation/UAC interaction, interactive
  installers and coexistence with a running application are not verified on a
  real system; mutation behavior is covered by argument-level and fake-provider
  tests only. The one authorized host mutation attempt (ADR 0009) stopped at an
  interactive WiX MSI prompt without answering it and left no residue.
- Scoop update and uninstall remain closed pending disposable-VM verification;
  Scoop install is enabled after a single live consented run.
- Microsoft Store support is search/details plus an explicit Store-page handoff
  only; Store inventory and mutations are disabled.
- The headless pass's default interaction flags are a known policy gap
  described above. The `--update-worker` entry point and `schtasks` argument
  builders exist, but Task Scheduler registration and unattended tray updates
  are not implemented.
- `arca-worker` runs the same headless pass and supports `--dry-run`; it is not
  a scheduled background mode by itself.
- Parsing depends on English CLI headers and literal markers (WinGet is forced
  to `en-US`, Scoop output is UTF-8 with English labels). Unexpected output
  fails as a typed provider error rather than being guessed; malformed Store or
  provider metadata is not rendered as trusted links.
- Log rotation bounds disk use but keeps one previous file locally; deleting
  files under `%LOCALAPPDATA%\Arca\logs` is manual.
