# 0016 — Unverified outcomes and truthful Microsoft Store capabilities

Status: accepted, 2026-12-17.

## Context

The Microsoft Store source (`winget --source msstore`) breaks two assumptions the rest of Arca
was built on.

1. It cannot report installed packages. `winget list --source msstore` reports nothing and exits
   0 on the verified host even though Store-signed packages exist (ADR 0003). The adapter
   therefore declares `list_installed: false` and `check_updates: false`.
2. It does not accept a version or a scope. The adapter already refused a pinned or scoped Store
   request in `winget::exact_arguments`, yet `declared_capabilities(MsStore)` still claimed
   `version_pinning: true`, so the service and the preview disagreed about what the Store
   supports.

`OperationService::execute` also required observed inventory before and after every mutation.
For the Store the "before" lookup failed with `Unsupported` before `winget` was ever launched,
and a successful provider call would have had no "after" observation and was reported as
`Failed` ("the operation ran, but installed state could not be verified").

AGENTS.md requires both that an unsupported operation is not presented as available and that
Arca reconcile against observed state "instead of claiming rollback or success from exit code
alone". Neither a fake success nor a failure caused only by missing inventory is acceptable.

## Decision

1. `version_pinning` is `false` for the Microsoft Store; only WinGet community (and not Scoop)
   advertises it. The UI pins no version for the Store and the transport keeps refusing a
   pinned or scoped Store request.
2. When a source declares `list_installed: false`, `OperationService` runs the mutation without
   pre/post observation and reports a provider success as `JobState::Unverified`: a terminal
   state that is not `succeeded`, is shown with the neutral tone, and carries the message
   "<manager> reported success, but this source cannot report installed state, so the result was
   not verified". Failures keep the provider's error text.
3. Store details parse `Pricing`, `Category` and the `Terms of Transaction` URL from the
   `Agreements:` block into `CatalogDetails` (`pricing`, `category`, `terms_url`). The detail
   pane shows Pricing and Category, and a `Store terms` button opens the reported URL only when
   it is an http(s) address; no terms link is invented when the source reports none.
4. A Store mutation failure keeps winget's own words and appends that the Microsoft Store
   decides availability by account, region and terms. No text classification of specific
   account/region errors is attempted: winget reports these as HRESULT codes without a stable
   marker, and guessing would be an invented API contract.
5. `check_updates`, `update` and `uninstall` stay unsupported for the Store until installed
   Store packages can be observed through a supported interface.

## Consequences

- A Store install now reaches `winget` instead of failing on the service's own pre-check, and
  its outcome is presented honestly: success from the manager is "unverified", never "installed
  and confirmed".
- `JobState` gains a terminal `Unverified` variant; transitions, `as_str`, task tone and both
  languages cover it, and `JobOutcome::succeeded()` stays false for it.
- Store consent now shows the source's own pricing, category and terms link.
- A live Store install on an authorized host or VM and Store inventory observation remain open
  (docs/release-blockers.md §1).
