# Operations and hooks

The module's operations are code in `ops/`, a WebAssembly component the kernel runs in the order
of the call. They are called as

```
POST /v1/modules/tpl/ops/{op}
```

with a JSON body. Every parameter, answer and error is specified in
[MODULE.md, Operations for authors](../../MODULE.md#operations-for-authors),
[Operations for people](../../MODULE.md#operations-for-people) and
[The drone contract](../../MODULE.md#the-drone-contract). This page gives the overview.

| Operation | Called by | Does |
|---|---|---|
| `draft` | `tpl:author` | returns the draft of a series, or makes one (a copy of the edition in force, or empty) |
| `check` | whoever reads the edition | lists what keeps an edition from being published, without rendering |
| `publish` | `tpl:author` | the carrier numbers, freezes and makes the draft the edition in force |
| `discardDraft` | `tpl:author` | deletes the draft with its assets; `tpl.referenced` while something else points at it |
| `retire`, `revive` | `tpl:author` | attaches or takes off `tpl:Retired` |
| `proof` | `tpl:author` | a frozen proof edition of the draft and a document made from it |
| `cloneAsNew` | whoever reads the edition and may create a series | a new series whose draft is a copy of the edition |
| `request` | people, agents, modules | creates one document without content, with `tpl:Rendering` naming the edition in force, in the caller's own order |
| `startRun` | `tpl:runner` | selects the objects; the carrier writes the run in the target room |
| `cancelRun`, `retryRun` | the run's requester, `tpl:steward` | stop a run, or let a stopped one go on |
| `state` | whoever reads the document | tells how far a document is |
| `runState` | whoever reads the run | tells how far a run is and counts its documents |
| `retry` | `tpl:steward` | puts a waiting document back with the edition asked for |
| `discard` | `tpl:steward`, or whoever asked for the document | deletes documents still waiting; one something else points at is refused (`tpl.referenced`), the others go |
| `renderInput` | renderer drone | answers the worker, its task and the inputs of a document, from its edition |
| `store` | renderer drone | sets the result as the content, takes `tpl:Rendering` off, attaches `tpl:Generated` |
| `stepRun`, `failRun` | operations drone | the next portion of a run; clean-up after a failed step (writes nothing) |
| `upgradeStock` | `tpl:admin`, tenant administrators; a person's own request only (`humanOnly`) | brings the stock of earlier versions over, a budgeted part per call |
| `failRejected` | the schedule, every minute, as the carrier | reports documents the module rejected (`rejectedWith`) to the kernel as failed; up to 50 per run; another account gets `tpl.not_found` |

`stepRun` reports an error that ends a run to the kernel's `fail` itself (`final`, with the
drone's handle under its lock, without a lock with the carrier's) and answers `{"more": false}`.
A call that reports with `fail` writes nothing of that object in its own order.

`tpl:fail` is gone: drones report failed attempts to the kernel (`POST /v1/objects/{id}/fail`).

Rules that hold for every operation except the hooks:

- **Each one checks in the caller's identity and then reads and writes as the module's carrier**
  `tpl:system` (`impersonates: ["system"]` in `i3cm/module.ts`), **except** the writes that are the
  caller's own: `request`, the author's `draft`, `discardDraft`, `retire`, `revive`, `cloneAsNew`,
  attaching `tpl:RunCancel` in `cancelRun`, and the caller's delete in `discard`.
- **Only the carrier freezes an edition**, in `publish` and `proof`. Every order that changes a
  series starts with `hold` on it, so that concurrent calls are serialised.
- **The failure state is read in one place.** The kernel's failure types are read only through the
  module `parts` of `tpl-logic` (a unit test scans the other sources); the module never writes
  them.
- **First check and read, then write.** The kernel has no savepoints: an order or a call that
  fails aborts the whole operation, also if the code caught the error. A partial answer
  (`refused`) therefore comes only from checks made before the write.
- **Taking a part type off is a fixed sequence in one order.** For `tpl:Rendering`: end its texts
  (only those that exist), unlink its ends by their full reference names, take off a marker type
  attached by mistake, then detach. For a `tasks:Task` the module attached: unlink the ends a
  person may have set, take off a `tasks:Deadline`, then detach. The kernel checks an order on its
  end state.
- **Local names** of an order are fixed (`tpl-doc`, `tpl-run`, …): the kernel keeps local names
  per call (one run of an operation, a call or a hook), so they never meet those of another call.
  Two equal calls in one operation of another module make two objects.
- **The kernel reads first.** An operation on an object the caller cannot read answers
  `object.not_found` before rights, state errors and `before` hooks; a refusal at a room the caller
  cannot read answers `room.unknown`. Hooks of the module therefore never see such a caller.
- **Listings page by the kernel's cursor.** `room-children` and the children of an aspect node
  hand out an opaque cursor; the module passes it back unchanged and never builds one. `query`
  pages by object id.
- Errors of the kernel pass through unchanged.

## Calling the module from another module

A module calls the operations through the kernel's `call` of the module interface, in the same
order and identity, for example `tpl:request` with the series it found by its `purpose` (see
[tenant-admin/templates.md](../tenant-admin/templates.md#base-templates-of-other-modules)).
`request` always takes the edition in force. The answer names the document, which exists from then
on; `tpl:state` tells when it is made. Called in an operation of the module, all its documents hold
together or not at all. A module can give the data (`data`), the room (`room`) and its mark
(`mark`), start runs with its mark, and attach `tpl:Rendering` in an order of its own if it sets
`edition` to the edition in force and everything else as `request` does. See
[interfaces.md](interfaces.md#the-contract-for-a-module-that-asks). A module that provides data for
templates offers an operation named `ns:…Data` that answers a JSON object; the tenant must put it
on the allow-list.

## `upgradeStock`

Brings the stock of earlier versions over, one bounded part per call, as the carrier. It is
`humanOnly`: only a person's account starts it, with a request of its own; agent accounts, drones
and module carriers get `operation.human_only` (409), calls from module code, hooks, schedules and
generators `operation.direct_only` (409). Call it with
`{}`, then with the `next` of each answer until an answer has no `more`. Steps: `clearFailures`
(with `retryFailed`; at most 25 marks per call, the rest follows with `next`), `config`, `runs`, `jobs`, `requestRooms`, `marks`, `activeAssignments` (before the series leave `tpl/active`: moves
`tpl:user` from there to `tpl`, ends other modules' assignments there where the carrier holds
every right of the profile, leaves other `tpl` profiles; a refusal of the kernel marks the
assignment), `templates` (one
transaction per template with its waiting documents: series with edition 1; the open
transaction's id lies in `tpl:UpgradeState`; the file of a template goes over by a ticket an
earlier call took, kept in `tpl:UpgradeTicket`, because a request of a transaction finds a ticket
only once the call that took it is committed), `documents`, `openRuns`, `activeRoom` (the same
over what is left, for a run that goes on with a `next` of 0.5.0-beta.4; deletes the room once
empty), `report`. Only a room `active` below `tpl` that the kernel made counts.
`next` carries `"v": 4`. An object whose write fails is marked (`tpl:UpgradeFailure` with a task
for `tpl:admin`); in the step `templates` in the same call. `retryFailed` tries the marked objects
again. Before every delete it asks the kernel (`blockers`): what live references or the kernel's
trial hold stays and is named in `held` of the answer (`{count, items}`), a held job of 0.2 is
marked in the same call. `dryRun` tries every template in a transaction that is rolled back and names those that
would fail (its state is a second `tpl:UpgradeState` with `dry: true`), and its last call counts
what the steps over `tpl/active` would do (`wouldMove`, `wouldEnd`, …; upper bounds). An end still running
(`ending`) is waited for with `waiting.errorId` `tx.ending`. Until a
template is brought over, nobody can ask for a document from it (`tpl.not_converted`). See
[MODULE.md, `upgradeStock`](../../MODULE.md#upgradestock).

## Hooks

| Hook | Phase | On | Does |
|---|---|---|---|
| `guardMarker` | before | create `tpl:Attempt`, `tpl:RunAttempt`, `tpl:Resolve` | refuses always (`tpl.marker_type`) |
| `guardRendering` | before | create `tpl:Rendering` | refuses attaching to a document the order's identity may not write, or with content or `tpl:Generated` |
| `guardRunWrite` | before | create, attach, detach, update, text of an object with `tpl:Run`, links `template`, `edition`, `requestedBy` of `tpl:Run` | refuses, past the carrier, every write to the parts of a run (`tpl:Run`, `tpl:RunPending`, `tpl:RunMissing`, `tpl:RunReport`; taking off `tpl:RunPending` is left to `checkRun`) (`tpl.run_by_module_only`); writes to other parts pass |
| `guardRunDelete` | before | delete `tpl:Run` | only the carrier |
| `guardEditionDelete` | before | delete and hide `tpl:Edition` | a published edition or a proof is deleted or hidden only by the carrier (`tpl.edition_frozen`); no edition is deleted, by anyone, while one of its assets carries a type `guardAsset` keeps (`tpl.asset_protected`) |
| `guardTemplateDelete` | before | delete `tpl:Template` | a series with a published edition or a proof only by the carrier (`tpl.series_published`); no series is deleted, by anyone, while one of its assets of 0.4 carries a type `guardAsset` keeps (`tpl.asset_protected`) |
| `guardRunCancel` | before | create `tpl:RunCancel` | only on a run with work left, by its requester or a steward |
| `guardAsset` | before | attach on an object with `tpl:Asset` or of `tpl:Asset`, links `edition` and `template` of `tpl:Asset` | refuses, past the carrier, an object that would be both an asset and one of `tpl:Template`, `tpl:Edition`, `tpl:Run`, `tpl:Rendering`, `tpl:Generated` or `tpl:Config` (exact type names) (`tpl.asset_protected`): the kernel deletes an asset with its edition without its hooks |
| `checkRendering` | transaction | `tpl:Rendering` | a new rendering in full (series, edition in force, worker, requester, data); other changes on their invariants |
| `checkEdition` | transaction | `tpl:Edition` | technique, asset names, only the carrier freezes, number or proof only when frozen, never also an asset (`tpl.asset_protected`) |
| `checkTemplate` | transaction | `tpl:Template`, `tpl:Edition` | `current`, one draft, unique numbers, `purpose` per room, `retiredBy`, never also an asset (`tpl.asset_protected`) |
| `checkAsset` | transaction | `tpl:Asset` | an asset written past the carrier carries none of the types `guardAsset` keeps (`tpl.asset_protected`) |
| `checkRun` | transaction | `tpl:Run` | only the carrier creates a run; past the carrier a run changes only by attach, detach, update, text, link and unlink (no content, no part), and `tpl:RunPending` comes off only with the kernel's failure type |
| `guardRenderingFields` | before | update of `tpl:Rendering`, links `run` and `requestedBy` of `tpl:Rendering`, link `run` of `tpl:Generated` | refuses, past the carrier, a change of `proof` or `rejectedWith` of a rendering addressed by its id, any link of a document to a run or off it, and a change of a requester once named (`tpl.rendering_by_module_only`); whoever creates a document writes them in that order |
| `onFailure` | after | attach on `tpl:Rendering`, `tpl:Run` | attaches the task when the kernel attaches a failure type |
| `onResolve` | after | detach on `tpl:Rendering`, `tpl:Run` | takes the task off; after the kernel's discard leaves the empty document with a task (deletes nothing in that order); lets a run go on after the kernel's retry, closes it after its discard |

Every hook is `hookOnly` (a direct call answers `module.hook_only`). `transaction` hooks run at the
end of the whole open order of an operation, once per page of 100 changed objects, read with the
carrier's handle and leave out what only the carrier wrote. There is no hook of the phase
`commit` and no lifecycle hook. A waiting document cannot be frozen because `tpl:Rendering` is
`@noFreeze` (`object.no_freeze`). Details: [MODULE.md, Hooks](../../MODULE.md#hooks).
