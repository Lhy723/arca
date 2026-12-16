# ADR 0009: declared host-mutation tests

Status: accepted 2026-12-16 (maintainer authorization)

## Context

Arca's first release needs real install, update and uninstall evidence. No
dedicated Windows VM exists. The maintainer authorized host mutation tests
restricted to explicitly declared packages, with rollback and a report before
each run, and continues to forbid real changes to other user software and to
system configuration.

Unattended package installation is only meaningful when the package manager can
complete without interactive input. Packages that open their own installer UI
(today: the declared WiX MSI) cannot demonstrate Arca's unattended flow and must
not be forced through.

## Decision

Host mutation tests may run only for packages listed below, in this order of
preference (most portable first):

| Declared package | Source | Why | Rollback |
| --- | --- | --- | --- |
| `brotli` | Scoop `main` | portable, per-user, no elevation, no installer UI | `scoop uninstall brotli` |
| `caddy` | Scoop `main` | portable, writes a per-user service shim only when asked | `scoop uninstall caddy` |
| `Arcabit.RollbackTest` | WinGet community | isolated vendor key (`ArcaRollbackTest`), no user data | `scripts/rollback-arcabit-test.ps1` |

Anything else is out of scope, including Store packages, packages that need
elevation, packages whose installer opens UI, and drivers.

## Procedure

1. `powershell -File scripts/snapshot-registry.ps1` and keep the printed
   directory as the baseline for this run.
2. Report the exact package, source, version and the `winget`/`scoop` argument
   vector that Arca will execute.
3. Perform the operation through Arca (not by hand) so the evidence covers the
   consent, job and reconciliation path.
4. Verify with a read-only probe (`winget list --id … --exact`,
   `scoop list`, registry query) and record the observed version and ownership.
5. On any installer window, UAC prompt, new terms or unexpected dialog: stop,
   do not answer the dialog, and run the rollback for the declared package.
6. Restore the baseline with `reg import` for the exported files, then confirm
   the shared keys match the snapshot.

## Stop rules

- No answer is ever given to an installer's own dialog, and no elevation is
  accepted on the maintainer's behalf.
- A package that turns out to need either is recorded as *not testable
  unattended* and removed from the declared list.
- No test may install a second package as a side effect; if a package pulls a
  dependency, stop and roll back.
- Nothing outside the declared package's own directories and registry keys is
  deleted.

## Evidence rules

- The PLAN artifact records the package, version, observed result, the exact
  command and the rollback outcome. A cancelled or blocked attempt is recorded
  as blocked, never as a success.
- Missing baseline snapshot → the run does not start.

## Outcome log

- 2026-12-16 `Arcabit.RollbackTest`: blocked. `winget` launched the package's
  WiX MSI, which required interactive/elevation UI. No dialog was answered;
  post-check found no uninstall key, no program directory, no `%TEMP%` residue
  and no `winget list` entry. No baseline snapshot existed for this run; the
  snapshot script is now required first. The package stays declared for a
  manual/VM run only.