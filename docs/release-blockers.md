# What Arca still needs from a maintainer

Everything here is blocked on a decision, an authorization or a test environment, not on code that
has not been written. Each entry says what is implemented, what is missing, and the smallest
thing that unblocks it.

## 1. A live Microsoft Store install and Store inventory

Implemented: Store search and details through `winget --source msstore`, including `Pricing`,
`Category` and the `Terms of Transaction` URL, which the detail pane shows before consent with a
`Store terms` button. `install` is advertised on the documented `winget install --source msstore
--id <product id>` vector; `version_pinning` is off because the Store chooses the version, and a
pinned or scoped Store request is refused. The operation service no longer requires observed
inventory from a source that cannot list installations: a Store install that reports success
settles as `unverified` with the reason stated, and a failure keeps winget's own text and names
the Store's account, region and terms rules (ADR 0016). `list_installed`, `check_updates`,
`update` and `uninstall` stay `false` and are tested to return `Unsupported` without launching
the CLI.

Missing: one real Store install through Arca on an authorized host or VM, and a Store inventory
the adapter can observe — `winget list --source msstore` reports nothing and exits 0 on the
verified host, so Store updates and uninstalls stay unsupported rather than guessed.

Unblocks with: authorization to run one free Store install on this host, and an official
interface (or a verified revision of winget) that reports installed Store packages.

## 2. An eligible unattended update pass

Implemented and verified on the host (2026-12-17): Settings → *Scheduled updates* registered
`Arca\AutomaticUpdates` from a UTF-16 task document (daily, interactive limited principal,
`startWhenAvailable` and on-battery enabled), Task Scheduler ran the worker (`result=0`), the pass
under a disabled policy appended its record to the audit log and the task was removed again.
The tray mode hides the window on close when selected.

Missing: a pass that is enabled, inside its window and actually eligible to mutate a package,
plus mode transitions and missed-run behaviour. That changes installed software unattended and
needs a disposable VM.

Unblocks with: a disposable Windows VM.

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

## 4. The Windows matrix and the EXE installer

Implemented: `cargo fmt --check`, `clippy --workspace --all-targets --locked -D
warnings`, the workspace tests (319 passed, 1 ignored on this host), the read-only
gate (`scripts/verify-readonly.ps1`, 14 checks), the portable ZIP with
`SHA256SUMS.txt`, and CI all pass. The Inno Setup script `packaging/arca.iss` is
committed but was never compiled because Inno Setup is not installed on this
host.

Missing: Q05's matrix — the minimum Windows 11 build, another 11 build and
Windows 10 — because there is only one machine, and one compile/install/remove
run of the EXE installer on a clean machine. WSL is not evidence for GUI, COM,
UAC or materials behaviour.

Unblocks with: a disposable Windows VM (or a second machine) per build to test,
with Inno Setup installed.

## Already authorized and done

Install, update and uninstall of WinGet packages, one Scoop install/removal pair
(`brotli`), one Task Scheduler register/run/remove cycle and scheduling of the
unattended worker were run on this host after the maintainer said so, and every
step is recorded in `docs/verification.md`. Nothing else mutates the machine:
the read-only gate, the headless dry pass and the tests never install, register
or change settings.
