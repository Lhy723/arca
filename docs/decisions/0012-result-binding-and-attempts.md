# 0012 — Bind every result to the attempt that started it

Status: accepted (2026-12-17)

## Context

Arca runs every mutation and every list read off the UI thread, and an
unattended pass mutates the machine without a window. Each of those has a
completion that arrives later than the state which started it. Review of the
first working build found four ways such a completion could speak for
something that no longer existed:

- a list read that finished after a newer read overwrote the newer rows;
- an operation completion that landed after the user had closed that detail
  pane, opened another, or started a second operation;
- preference saves spawned in the background, which could rename an older
  snapshot over a newer one;
- an unattended pass that mutated from the listing it planned against even
  though the machine had changed since.

The service engine also took the first installed instance that matched a
target, which is a guess when a package is installed both per user and per
machine.

## Decision

1. **Loads carry a token.** `LoadGeneration` (in `crates/arca-app/src/shell.rs`)
   increments per load; the completion returns early unless its token is still
   current. Applied to the library, updates, tasks and scheduler reads.
2. **Operations carry a token.** `Action::Running { request, generation }` plus
   `Shell::action_generation`: a completion that does not belong to the running
   attempt is dropped. Closing the detail pane keeps a running card, because the
   card still describes something the device is doing and the completion needs
   an owner to report to.
3. **Preferences save inline.** The file is a few kilobytes; saving it on the UI
   thread in change order costs less than an ordering hazard that can silently
   re-enable automatic installation.
4. **An attempt is durable before it starts.** A pass appends a `running` audit
   record before asking the manager, and the outcome after. On the next pass,
   `reconcile_interrupted` decides every attempt left open from what the device
   now shows and appends the reconciled outcome. Nothing is retried.
5. **The device is re-read before each mutation.** `recheck` re-lists the
   provider and refuses an entry whose installation or offered version moved
   since the plan; the listing is never trusted as current. One provider read
   per mutation is the accepted cost of not mutating a stale snapshot.
6. **Duplicates are refused, not merged.** A listing that names the same
   installation twice is applied at most once. A target that the source reports
   as two installed instances fails with `ProviderError::Ambiguous` instead of
   picking one; scope is deliberately not part of identity because no installed
   provider reports it, so choosing would still be a guess.
7. **Claim release empties the claim first.** `release_inner` truncates the
   claim body while it still holds the exclusive handle, so a process opening
   the file in the drop-to-remove gap finds an empty claim and becomes the
   owner instead of waiting out the staleness window.

## Consequences

- A slower, older answer can no longer replace newer state anywhere in the
  shell; the cost is a small counter per loader and one match per completion.
- The audit log holds one extra line per mutation attempt. Rotation bounds the
  file, and an attempt without an outcome is now evidence rather than silence.
- A pass costs one extra provider listing per mutation; a large backlog takes
  longer but never acts on a listing that no longer describes the machine.
- Two installations of one package need a user decision the build does not
  offer yet; the operation fails with an actionable error instead of mutating
  the wrong scope.

## Evidence

- `crates/arca-runtime/src/worker.rs`: `reconcile_interrupted`, `recheck`,
  `target_key`; tests `an_interrupted_attempt_is_reconciled_from_the_device`,
  `a_changed_installation_or_offer_is_refused_before_mutating`,
  `a_fake_pass_updates_observes_and_records` (running record then outcome).
- `crates/arca-runtime/src/claim.rs`: `release_inner` truncation;
  `an_emptied_claim_is_taken_over_at_once`.
- `crates/arca-service/src/operation.rs`: `single`;
  `two_installations_of_one_package_are_never_guessed_between`.
- `crates/arca-app/src/shell.rs`: `LoadGeneration`, `Action::Running { generation }`,
  `persist_preferences`, `lists_to_reload`.
- Live host check (2026-12-17): `ByteDance.Feishu` 8.11.6 → 8.11.12 through the
  detail pane, with the consent card showing `--version 8.11.12`, the card
  surviving Escape, and the reconciled result reported after the detail closed.