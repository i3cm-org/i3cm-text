# 0037 — The stock moves per template

- Status: accepted (`tpl` 0.5.0-alpha.1); a step of [0022](0022-the-stock-moves-by-an-operation.md)
- Date: 2026-12-24

## Context

A template of 0.4 becomes a series with edition 1
([0033](0033-a-template-is-a-series-with-frozen-editions.md)); its assets move to the edition, an
active template's edition is published and frozen. Documents waiting for it carry a template hash
and must name an edition. The kernel has no savepoints: a failing write aborts the whole call.
Transaction hooks run at the end of the whole call of `upgradeStock`, not after each order within
it.

## Decision

1. The step `templates` brings each template over in **one order of its own**: the edition with the
   template's technique, texts and file (by a content ticket, without a copy), `legacyHash` (the
   template hash of 0.4), the assets moved over; numbered, frozen and in force for an active
   template, retired for a retired one, a draft for a draft. The template leaves `tpl/active`.
2. Before the order, the step checks itself what a hook would refuse (asset names, a taken
   `purpose`) and marks such a template instead, so that the call does not fail as a whole.
3. `request` and `startRun` refuse a template not brought over (`tpl.not_converted`). Until
   `upgradeStock` has run, nobody can ask for a document.
4. The step `documents` links each waiting document to the edition whose `legacyHash` is its
   template hash, or gives it `rejectedWith` (`tpl.template_changed`, `tpl.no_current`, the error
   of a failure of 0.4); `openRuns` gives runs of 0.4 a report; `activeRoom` deletes the empty room
   `tpl/active`.
5. The cursor `next` carries `"v": 3`; an earlier one is refused. (Since
   [decision 0040](0040-one-transaction-per-series-in-the-upgrade.md) the step `templates` runs
   in one transaction per series, and `next` carries `"v": 4`.)

## Alternatives considered

- **All templates in one order:** one bad template would stop the tenant.
- **Let requests use templates of 0.4 until they are brought over:** two code paths for the same
  request, and documents that name no edition.

## Consequences

- The update needs `upgradeStock` at once; requests wait for it.
- A template with a problem is marked with a task for `tpl:admin` and retried with `retryFailed`.
- The report counts at most 1 000 objects of each type per call.
