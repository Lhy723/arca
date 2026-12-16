# 0008 — Automatic-update execution modes and lifecycle

- Status: proposed, implementation in progress, Windows verification pending (no VM)
- Date: 2026-12-16
- Scope: M2A

## Context

Arca must update managed software without a visible window only after explicit
opt-in, and it must never become a privileged background service. PLAN.md asks
for a tray mode and a Task Scheduler mode, exactly one active at a time, both off
by default, with shared policy, durable jobs, cross-process de-duplication,
truthful skip reasons and cleanup of Arca-owned registrations.

## Decision

### Modes

1. `InteractiveOnly` (default): no work outside a running, visible window; the
   Updates view can still apply a manually approved operation.
2. `TrayBackground`: while the tray process is running (window closed to tray,
   not quit), a timer checks the policy at the maintenance-window boundary and
   runs eligible updates through the same service.
3. `TaskScheduler`: a per-user scheduled task starts the non-GUI worker for the
   maintenance window even when Arca is not running.

Enabling one closed-window mode disables the other first; the UI states which
one is active and offers one-click disable. Quit means quit: tray mode only
survives the window if the user chose it.

### Worker and scheduler registration

- Worker entry point: `arca-app --update-worker` (same binary, no visible
  window, no GPUI event loop). It evaluates, claims, executes and audits one
  pass, then exits.
- Scheduled task: per-user (`HKCU`-visible via `schtasks /Query /TN`), run as the
  signed-in user with least privilege, `-WindowStyle Hidden` equivalent (no
  console), trigger = daily at the configured window start plus a logon trigger
  only if the user opted into "run after missed window on logon". No SYSTEM, no
  highest privileges, no boot trigger.
- Registration, change and removal happen only from an explicit user action in
  Settings. Arca removes only its own `\Arca\AutomaticUpdates` task entry;
  disabling the mode or uninstalling cleans it up.

### Safety inside one pass

- Re-evaluate the policy immediately before each mutation; a revoked policy or
  disabled mode stops new work and cancels queued, not-yet-started items.
- Claim the pass with an exclusive file in
  `%LOCALAPPDATA%\Arca\locks\update-pass.lock` (create-new + pid/start time);
  stale claims from a dead process may be reclaimed, live ones block a second
  pass. Tray, scheduler and foreground share the lock.
- Persist one durable operation record per attempt before starting
  (`%LOCALAPPDATA%\Arca\operations\<id>.json`) with request, consent kind,
  policy snapshot, timestamps and outcome; append redacted audit lines to
  `%LOCALAPPDATA%\Arca\logs\operations.jsonl`.
- Skip rather than wait: new terms, elevation, installer UI, running apps,
  unknown ownership, missing source, ambiguous identity, downgrade or version
  ordering that cannot be established from the source. Record the reason and
  surface it in Updates.
- No automatic retry of a mutation. After restart, reconcile any record left
  `Running` against observed inventory before anything else runs.
- Missed windows are not back-filled later; the next window applies, and the UI
  shows the last attempt and reason.

## Verification

- Fake-provider tests cover policy precedence, window edges, claim contention,
  restart reconciliation and revocation.
- Real tray/Task Scheduler behavior, sleep/logoff recovery, UAC interaction and
  cleanup require a disposable Windows VM. None is available on this host, so
  all of it stays pending and the M2A checks stay unchecked (see the test
  environment policy in PLAN.md).

## Consequences

- Foreground UI and both background modes share one policy and one operation
  pipeline, so correctness work is not duplicated per mode.
- Because the worker is the same signed binary with a hidden window, no separate
  service, installer or admin registration is needed.
- The design deliberately does not implement a general daemon, CLI or remote
  trigger; adding one requires a scope change.
