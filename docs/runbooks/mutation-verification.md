# Mutation verification runbook

Everything in Arca that changes the machine is gated on explicit authorization
and a disposable environment. This runbook is the exact procedure used to turn
the four blocked items in `PLAN.md` and `docs/verification.md` into evidence.
It changes nothing by itself.

Related files:

- `scripts/verify-readonly.ps1` — runs every check that is allowed before the
  gate (manager probes, inventories, task query, headless dry pass, artifacts).
- `scripts/build-msix.ps1` — packs the unsigned MSIX.
- `scripts/rollback-arcabit-test.ps1` and `scripts/snapshot-registry.ps1` —
  the rollback helpers from the earlier consented WinGet attempt.

## 0. Preconditions

1. A disposable Windows 11 x64 machine (Hyper-V VM, Windows Sandbox, a cloud
   Windows image, or an explicitly authorized test host). Windows Sandbox is
   disabled on this development host; the read-only script prints its state.
2. The package to mutate, named exactly: `<source>:<sourceId>:<packageId>` plus
   the version and scope. A display name is never enough.
3. A rollback plan: VM snapshot, or the registry snapshot plus the removal step
   for the package.
4. Permission to change the machine. Without it, stop here.

Record the environment at the start of the session: Windows build
(`Get-ComputerInfo`), `winget --version`, `scoop --version`, Arca commit
(`git rev-parse HEAD`) and whether Arca ran elevated (it must not).

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/verify-readonly.ps1
```

Every line must read `PASS` before continuing, and the same command must pass
again at the end of the session.

## 1. WinGet install, update, uninstall

Baseline first:

```powershell
winget list --source winget --output-locale en-US --disable-interactivity | Select-String '<packageId>'
winget upgrade --source winget --output-locale en-US --disable-interactivity | Select-String '<packageId>'
```

Then, using Arca itself (this is the product under test, not the CLI):

1. Search for the exact package, open its detail pane, confirm the consent card
   shows the same command this runbook uses, and accept it.
2. Watch the job: `Running` → `Succeeded`. Progress is indeterminate because the
   provider reports no percentage; the card must say so.
3. Immediately re-read the Library and confirm the row reconciles with
   `winget list` (same version and scope). The pane must now offer `Update…`
   rather than `Install…`.

Expected record in `%LOCALAPPDATA%\Arca\audit\updates.jsonl`:
`state` `applied`, the exact target, and no unredacted user path.

Then repeat for update (install an older version first if needed) and for
uninstall, verifying the row disappears only after `winget list` no longer
shows the package.

Things that must be observed, not assumed:

- Cancellation: press Cancel while the installer runs. The card must say the
  provider may already be changing the machine, and the Library must reconcile
  from observation instead of claiming success.
- Failure: pick a package whose installer fails, or rename the download URL
  fixture. The card must show the provider's message, redacted, and the job
  must end `Failed`, never `Succeeded`.
- Elevation: choose a machine-scope package. The UAC prompt must come from the
  provider, Arca must not request elevation itself, and declining it must leave
  the job `Failed` with an explanation.

## 2. Task Scheduler registration and removal

```powershell
# before
schtasks.exe /Query /TN Arca\AutomaticUpdates /XML

# in Arca: Settings → When the window closes → Scheduled → Register scheduled updates
# the confirmation card must show exactly the command that will run, e.g.
# schtasks.exe /Create /TN Arca\AutomaticUpdates /XML <definition> /F

schtasks.exe /Query /TN Arca\AutomaticUpdates /XML
schtasks.exe /Run   /TN Arca\AutomaticUpdates
```

Verify the registered action is `"<path>\arca-app.exe" --update-worker`, the
principal is the current user without elevation, and one run produces audit
records (today every row is `waiting` with `Arca cannot tell whether this update
needs a prompt.`, because no provider declares interaction facts).

Then remove it through Arca (Remove), confirm `schtasks /Query` now reports the
task is missing, and confirm nothing was left behind:

```powershell
schtasks.exe /Query /TN Arca\AutomaticUpdates /XML   # expect: cannot find the file
Get-ScheduledTask | Where-Object TaskName -like '*Arca*'   # expect: empty
```

## 3. MSIX install and removal

```powershell
# signing needs a certificate whose subject matches the manifest Publisher
signtool sign /fd SHA256 /a /n "CN=Arca Development" target\msix\Arca.msix
Add-AppxPackage -Path target\msix\Arca.msix
Get-AppxPackage -Name Arca.Store | Format-List Name, Version, InstallLocation
# launch the installed app, check the title, icon and Studio identity
Remove-AppxPackage -Package (Get-AppxPackage -Name Arca.Store).PackageFullName
Get-AppxPackage -Name Arca.Store | Measure-Object | Select-Object -ExpandProperty Count   # expect: 0
```

Data directories (`%APPDATA%\Arca`, `%LOCALAPPDATA%\Arca`) must survive the
reinstall by design; confirm they are present but that removal does not delete
them silently either.

## 4. Microsoft Store (eligible free packages)

Prerequisites: a signed-in Microsoft account, a supported region, and the
`msstore` source accepted. Arca currently exposes Store as search/details only;
this step records what installation would require before that scope changes.

```powershell
winget show --source msstore --id 9NBLGGH4NNS1 --output-locale en-US
winget install --source msstore --id <freePackageId> --accept-package-agreements --accept-source-agreements
```

Record whether the install requires an account or agreement prompt, whether the
package ends up visible to `winget list --source msstore`, and whether removal
works. Any prompt Arca cannot pre-declare must become a `SkipReason`, not a
silent success.

## 5. Evidence to attach

| Item | Where it is recorded |
| --- | --- |
| Read-only gate output (before/after) | this session log, pasted into `docs/verification.md` |
| Arca audit records for the mutation | `%LOCALAPPDATA%\Arca\audit\updates.jsonl` (redacted) |
| Screenshots of consent, running, result and reconciled row | `docs/screenshots/` (no personal paths) |
| `winget`/`scoop` listing before and after | `docs/verification.md` row text |
| Task Scheduler definition and query output | `docs/verification.md` row text |
| MSIX install/remove transcript | `docs/verification.md` row text |

Afterwards, untick nothing: every blocked line in `PLAN.md` stays unchecked
until its evidence is in the files above, and the read-only script passes again
from a clean session.