# 0007 — Operation consent, execution and reconciliation

Status: proposed, 2026-12-16. Applies to M1 WinGet mutations. Real mutation
verification is pending: no isolated Windows environment is authorized and the
host must not run installs, updates or uninstalls.

## Decision

- A mutation request carries the exact source-qualified `PackageRef`, optional
  version and scope. The service rejects a target whose provider differs from
  the provider it was built with.
- `Consent` records one concrete `OperationRequest`. The UI constructs it only
  after showing source, package identity and version and receiving an explicit
  confirmation. The service revalidates that the consent covers the request and
  that the provider advertises the capability; neither check can be skipped by
  the UI.
- The service executes exactly one mutation per call. The application layer
  runs it off the UI thread; there is no automatic retry and no concurrent
  mutation in M1. Queueing and cross-process coordination belong to later
  milestones.
- Provider failures settle as `Failed` jobs with the provider message;
  cancellation settles as `Canceled`. They are outcomes, not transport errors.
- Success is never inferred from the exit code. After the call the service
  lists installed instances and requires: install → the exact identity is
  present and matches the requested version; update → the identity is present
  and changed (or equals the requested version); uninstall → the identity is
  gone. A mismatch or unverifiable inventory settles as `Failed`.
- WinGet commands use an argument vector with `--source`, `--id`, `--exact`,
  `--disable-interactivity`; install/upgrade additionally pass
  `--accept-package-agreements --accept-source-agreements` because consent was
  already explicit. Uninstall does not accept package agreements.
- Versions are untrusted display data: empty, over-long, whitespace or control
  characters are rejected before becoming an argument.
- The WinGet provider advertises install/update/uninstall capabilities. The M1
  shell does not expose the actions yet, so its UI says installs are not
  exposed.
- `ProviderCapabilities::read_only()` remains the default for fakes and
  unverified providers.

## Verification

- Fake-provider tests cover consent mismatch, unsupported capability, wrong
  provider, success reconciliation, unchanged update, update without an
  installed instance, canceled calls and permission failure.
- WinGet argument tests assert the exact command, identity flags, version
  handling, timeouts and agreement flags without launching `winget`.
- Real install/update/uninstall, elevation and inventory reconciliation are
  pending verification in an authorized disposable Windows environment. This
  decision does not claim they were tested on the development host.