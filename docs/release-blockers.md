# What Arca still needs from a maintainer

Everything here is blocked on a decision or an authorization, not on code that
has not been written. Each entry says what is implemented, what is missing, and
the smallest thing that unblocks it.

## 1. Microsoft Store beyond read-only

Implemented: Store search and details through `winget --source msstore`, with
`check_updates`, `install`, `update` and `uninstall` declared false, so the UI
offers no Store mutation and says why.

Missing: install/update/uninstall for eligible free Store packages, account and
region failure handling, and the terms-of-transaction flow. This needs a product
decision first — the plan allows it only for eligible free apps — and a host run
that is willing to see a Store agreement prompt.

Unblocks with: "Store mutations are in scope for eligible free packages; run the
verification on this host." Then the adapter contract is a day of work plus the
matrix runs.

## 2. Task Scheduler registration

Implemented: the scheduled mode registers `Arca\AutomaticUpdates` as the current
user at `/RL LIMITED` through `schtasks`, verifies the registered action by
re-reading the task, removes it on disable, and the worker takes the same claim
as the tray pass (`--update-worker`, `/SC DAILY` at the maintenance window).
Settings exposes `Register scheduled updates`, `Remove`, `Check the task` and
the resulting state. The command is never run automatically.

Missing: one real registration/removal on a host, because that changes machine
state outside Arca and AGENTS.md requires explicit authorization for it.

Unblocks with: "Register and remove the Arca task on this host." The runbook in
`docs/runbooks/mutation-verification.md` §2 is the procedure.

## 3. MSIX install, update and self-update

Implemented: `scripts/build-msix.ps1` builds `target/msix/Arca.msix`
(10 880 137 bytes) from the release binary with `runFullTrust`, the packaged
icons and a generated `Package.appxmanifest` whose `Publisher` must match the
signing certificate. `scripts/sign-msix.ps1` then signs it with any PKCS#12 key
and reports what `signtool verify /pa` says; `-CreateTestCertificate` produces a
throwaway self-signed code-signing key with `openssl` without importing anything
into a certificate store.

Verified on this host: a package built for `CN=Arca test signing (not for
release)`, signed with the throwaway key, and `signtool verify /pa` reported the
signature present with exit 1 and `A certificate chain processed, but terminated
in a root certificate which is not trusted by the trust provider` — that is the
expected result for an untrusted test key, and it proves the signature block, the
digest algorithm and the publisher subject are coherent.

Missing: installing it, proving an in-place update, and a self-update strategy.
Installing needs either developer mode or a certificate the device trusts, and a
self-updater needs a decision about who signs releases.

Unblocks with: either "developer mode is on, install the unsigned package on
this host" or "here is the certificate/signing plan" — the signing step is now a
single command once such a key exists.

## 4. The Windows matrix

Implemented: `cargo fmt --check`, `clippy --workspace --all-targets --locked -D
warnings`, 258 workspace tests, the read-only gate (`scripts/verify-readonly.ps1`,
13 checks) and CI all pass on this host.

Missing: Q05's matrix — Windows 11 minimum build, another 11 build, Windows 10 —
because there is only one machine. WSL is not evidence for GUI, COM, UAC or
materials behaviour.

Unblocks with: a disposable Windows VM (or a second machine) per build to test.

## Already authorized and done

Install, update and uninstall of WinGet packages, plus one Scoop install
(`brotli`), were run on this host after the maintainer said so, and every step is
recorded in `docs/verification.md`. Nothing else mutates the machine: the
read-only gate, the headless dry pass and the tests never install, register or
change settings.