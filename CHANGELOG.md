# Changelog of the module `tpl`

## 0.5.0-beta.5 (2026-12-30)

For kernel 0.13.0-beta.5 or later, unchanged (`minKernel` `0.13.0-beta.5`), with the kernel
feature `query-room` in addition. An update from 0.5.0-beta.4: install the package; where
`upgradeStock` kept the room `tpl/active`, run it again.

**Changed:**

- **`upgradeStock` moves `tpl:user` out of the room `tpl/active` of 0.4**, in a new step
  `activeAssignments` that runs before the series leave the room (step `templates`), so no holder
  is without them in between: each assignment of `tpl:user` there gets the same assignment at
  `tpl` (same holder, account or group, same mask), created and linked in the order that ends the
  old one. A holder who has it at `tpl` already (without a mask or with the same one, made by a
  person, an administrator or this module, not by a rule, another module or as an agent's copy)
  gets no second one; that assignment is read again just before the old one ends. Assignments of
  other modules' profiles there end where the kernel lets the carrier end them, that is where the
  carrier holds every right of the profile (reading profiles, in practice); others are refused
  (`grant.reserved`, `grant.beyond_own`), marked and keep the room. `tpl:author` and the other
  profiles of this module stay where they are and keep the room (a later version moves them).
  Not tried: copies of agents a person invited, assignments a rule made (`rule`), ones without a
  profile (`profile`). Refusals of the kernel for one assignment (`grant.reserved`,
  `grant.beyond_own`, `grant.agent_reserved`, an invited agent as holder, …) mark it with a task
  for `tpl:admin` and keep the room; they never stop the run as systemic. A lock held for the
  moment (`lock.held`, `value.reserved`) passes the assignment over without a mark; `tenant.busy`
  fails the call unchanged. The step `activeRoom` at the end does the same over what is left (all
  of it after a `next` of 0.5.0-beta.4, whose run had no such step) and deletes the room once it
  holds nothing. Before, the room was kept with any assignment and `tpl:user` had to be assigned
  again by hand.
- **Only the room the kernel made for 0.4 is handled:** a room named `active` below `tpl` counts
  only when the kernel made it (`created_by`); one an account made is the tenant's own, is never
  touched, and is named in `activeRoom.unconfirmed`. Before, any room of that name was taken.
- The answer's `activeRoom` reports `moved`, `existing`, `ended`, `endedProfiles`, `endedIds`,
  `left`, `leftProfiles` and `refused`; a call that stops within either step answers `open`. Only
  moves and ends count against `limit`, and `next` keeps the last assignment read; the deadline of
  a call stops it once it moved or read an assignment. The last answer of a run names the
  assignments left at the room (`assignments`, `profiles`). A dry run counts what the steps would
  do (`wouldMove`, `wouldEnd`, `wouldLeave`, `wouldRefuse`, `wouldRemove`; `wouldEnd` and
  `wouldRemove` are upper bounds). The assignments are read with `query` and `references`, the
  `tpl:user` at `tpl` only with a filter on the profile.
- `upgradeStock` moves the assets of a template of 0.4 to its edition by unlinking them from the
  template before linking them to the edition, so an asset never has two wholes in the order. This
  needs the asset's own placement, which 0.4 gave every asset; one whose placement was taken away
  by hand fails the order (`object.last_room`) and its series is marked.

**Rights:**

- `tpl:keeper` (K6): `grant` on `base:Assignment` at `tpl` instead of `tpl/requests`, so that the
  carrier creates `tpl:user` at `tpl` and ends assignments at `tpl/active`. See the residual risks
  in `SECURITY.md`: the moved `tpl:user` reads every series in `tpl` and below, and it carries the
  origin `module:tpl`, so it is not copied to agents a person invites later.

## 0.5.0-beta.4 (2026-12-29)

For kernel 0.13.0-beta.5 or later (`minKernel` `0.13.0-beta.5`), built against the kernel tag
`v0.13.0-beta.5`. An update from 0.5.0-beta.1, 0.5.0-beta.2 or 0.5.0-beta.3 needs no
`upgradeStock`: upgrade the kernel first (following its upgrade notes), then install the package.

**Changed:**

- **Kernel 0.13.0-beta.5 or later** (`minKernel`); a kernel before refuses the package. From kernel
  0.13.0-beta.5 on, a series, an edition or a run that is deleted with a whole it hangs at over a
  part reference that is not the module's own (another module's, or the kernel's folder references
  `base:Folder.of` and `base:Folder.parent`; an object merely filed in a folder is no part) runs the
  module's delete guards (`guardRunDelete`, `guardEditionDelete`, `guardTemplateDelete`); on earlier
  kernels such a cascade passed them by, so the module no longer runs on those kernels. The guards
  act the same whether the object is deleted by name or with its whole (`deletedWith` is not read),
  except that the kernel answers a refusal for a part the caller cannot read with the generic 409
  `delete.part_refused`. Parts deleted with an edition or a series over the module's own part
  references (assets) still run none of this module's hooks; `guardAsset` covers them as before.
- With this `minKernel` the kernel also hands module code the view of an object its own order
  deleted (`"deleted": true`) and the links of such an object; the module reads both as not found,
  as before.

## 0.5.0-beta.3 (2026-12-29)

For kernel 0.13.0-beta.1 or later, unchanged (`minKernel` `0.13.0-beta.1`). An update from
0.5.0-beta.1 or 0.5.0-beta.2 needs no `upgradeStock`: nothing to do but install the package.

**Fixed (security):**

- **A series or a run is no longer deleted by making it an asset of a draft.** An asset
  (`tpl:Asset`) is a part of the edition (or series of 0.4) its ends `edition` and `template`
  name, and the kernel deletes the parts of a whole with it without running their hooks. An author
  could attach `tpl:Asset` to a series with a published edition (or to a run), link it to their own
  draft and delete the draft, all in one order: the series went with it past
  `guardTemplateDelete` (`tpl.series_published`), leaving the published edition without its series;
  a run went past `guardRunDelete`. The new `before` hook `guardAsset` refuses, past the module's
  carrier, an attach after which an asset would carry `tpl:Template`, `tpl:Edition`, `tpl:Run`,
  `tpl:Rendering`, `tpl:Generated` or `tpl:Config` (judged on the types the object ends up with),
  and linking the ends `edition` and `template` of an object that already carries both. The new
  transaction hook `checkAsset`, and `checkEdition`, `checkTemplate` and `checkRendering`, refuse
  an object created with both types at the end of the order. An object made an asset before this
  version and already linked keeps its edition or series from being deleted, by anyone including
  the module's carrier (`guardEditionDelete`, `guardTemplateDelete`, `discardDraft`); unlink it
  first. New error `tpl.asset_protected` (409). Types are compared by exact name: a type another
  module derives from one of these is not recognised. Assets created as objects of their own,
  `upgradeStock` and `cloneAsNew` work as before. Limits: the guard covers the module's own part
  references only; a part hidden by the kernel is in no list module code reads and is not seen;
  on the kernels this version admits, a part deleted with a whole through another module's part
  reference runs no hooks at all (see SECURITY.md, residual risks of the rights).

## 0.5.0-beta.2 (2026-12-26)

For kernel 0.13.0-beta.1 or later, unchanged (`minKernel` `0.13.0-beta.1`). An update from
0.5.0-beta.1 needs no `upgradeStock`.

**Fixed:**

- **Objects deleted earlier in the same order read as gone again.** The fault shows on kernel
  0.13.0-beta.2; on kernel 0.13.0-beta.1 nothing changes. Kernel 0.13.0-beta.2 answers module code
  that reads an object the running order has deleted gets its state before the order,
  marked `deleted`, where earlier kernels answered `object.not_found`; later kernels answer so only
  modules whose `minKernel` is 0.13.0-beta.2 or later. The module's checks and
  hooks rely on "not found" for such objects (for example after a document or a run is deleted
  in the same order as its failure is resolved, or when another module calls an operation of
  `tpl` after deleting its source object); the module now reads a view marked `deleted` as
  `object.not_found` (404), so it answers on kernel 0.13.0-beta.2 as on 0.13.0-beta.1.

## 0.5.0-beta.1 (2026-12-26)

For kernel 0.13.0-beta.1 or later (`minKernel` `0.13.0-beta.1`), built against the kernel tag
`v0.13.0-beta.1` and the packages of `dms` 0.7.0-alpha.15 and `tasks` 0.8.0-alpha.3 (before:
`dms` 0.6.0-alpha.2, `tasks` 0.7.0-alpha.11; tpl uses no profile that `dms` 0.7 renamed or
emptied). The package, the operations crates and the documentation carry 0.5.0-beta.1.

**Breaking:**

- **Kernel 0.13.0-beta.1 or later** (`minKernel`); a kernel before refuses the package.
- **A kernel with the host function `blockers`** (0.13.0-beta.1, added after 0.13.0-alpha.4): the
  component imports it, and the package names the kernel feature `blockers` in `kernelFeatures`,
  so a kernel without it refuses the package (`module.kernel_feature_missing`).
  `ops/wit/module.wit` is the kernel's copy at v0.13.0-beta.1 (WIT `i3cm:module@0.13.0` with
  `blockers`).
- **A kernel that clones** (`clone` in `kernelFeatures`, 0.13.0-beta.1): the copies of editions
  are the kernel's `clone` operation.
- **Marks for clones in the types.** `tpl:Template`, `tpl:Run`, `tpl:Job`, `tpl:Settings`,
  `tpl:UpgradeState`, `tpl:UpgradeTicket` and `tpl:UpgradeFailure` cannot be cloned
  (`@notClonable`, `object.no_clone`); `tpl:Generated`, `tpl:Retired`, `tpl:RunMissing`,
  `tpl:RunReport`, `tpl:RunCancel`, `tpl:RunAttempt`, `tpl:Attempt` and `tpl:Resolve` are left out
  of clones (`@noClone`; `tpl:Rendering` and `tpl:RunPending` are left out as facets marked
  `@noFreeze`); a clone of an edition leaves `template`, `number`, `proof` and `legacyHash` empty.

**Changes:**

- **Copies of editions by the kernel.** `draft`, `proof` and `cloneAsNew` copy an edition with the
  kernel's `clone`: fields, texts, the file by its hash and the assets (parts of the edition) in
  one operation, without content tickets; the link to the series comes in the same order.
  `draft` and `proof` keep the kernel's link `clonedFrom` to the source; `cloneAsNew` ends it (with
  `write` on the copy), so that the source can still be deleted. A clone that would lack
  something the caller cannot read (a type, a part, the target of a link), took along another
  number of parts than the assets read, or left out a type or a link is refused with the new error
  `tpl.copy_incomplete` (409, `reason` `unreadable`, `parts` or `leftOut`) and writes nothing; an
  answer that does not say is `tpl.order_result`. `proof` and `cloneAsNew` expect the source as
  they read it (`version.changed` otherwise). An edition or asset that carries a type of another module (a task)
  is copied part by part as before, with the module's types only, since a clone would take that
  type along.
- **Clones made past the module** are held to the rules of an edition: without the link to a
  series the kernel refuses them (`value.required`); `checkEdition` and `checkTemplate` as for
  any created edition: no number or proof on a draft, one draft per series. A clone keeps the
  link `clonedFrom` to its source, which holds the source until the link ends.

- **Deleting while references protect their target.** From kernel 0.13.0-beta.1 on, a live
  reference from an object outside what an order deletes (any reference field, also
  `tasks:Task.concerns`, also of other modules) makes the kernel refuse the whole order at its end
  with `object.referenced`. The module now asks the kernel first (`blockers`) wherever it deletes,
  and deletes only what nothing holds. The answer is a snapshot: a reference made between the
  question and the end of the order still fails the order.
  - `discard` leaves such a document out and lists it in `refused` (`tpl.referenced` with
    `references` and `hidden`, or the error id of the kernel's trial: `lock.held`,
    `object.frozen`, `blockers.unavailable`, `tpl.blockers_failed`); the others go.
  - `upgradeStock` keeps a failure mark (`retryFailed`), a settings object of 0.2, a request room,
    the room `tpl/active` and a ticket that something holds, and names them in the new `held` of
    its answer (`{count, items: [{step, id, errorId, references?, hidden?}]}`, `errorId`
    `tpl.referenced` or the trial's error id). A ticket references hold is emptied, so it is
    never used again; one the trial refuses for another reason (`lock.held`, …) stays as it is
    (emptying it could fail the same way): used again, the kernel refuses the used-up ticket and
    the module takes a new one. A job of 0.2 that is held is passed over and marked in the same call, with the cause
    `tpl.referenced` or the trial's error id, instead of failing the call; `retryFailed` tries it
    again.
  - The schedule `failRejected` keeps a second state of `upgradeStock` that something holds for the
    next minute and counts it in `held`; an error of the whole question keeps every such state,
    counted, and does not undo the reporting of rejected documents.
  - `discardDraft`, `cancelRun` of a run whose selection never ended, and `startRun {run}` for a
    run whose selection cannot be completed answer the new error `tpl.referenced` (409,
    `references`, `hidden`) or `tpl.not_deletable` (409, `cause`: the error id of the kernel's
    trial, such as `lock.held` or `object.frozen`, without the kernel's parameters), and write
    nothing; for `startRun {run}` also `selectionCause`, why the selection ended. `discardDraft`
    asks for the draft and its assets together. Once the reference is removed, the same call goes
    on: the next `startRun {run}` or `cancelRun` deletes the run.
  - An error of the trial that concerns the whole call (`order.retry`, `rights.…`, `module.…`)
    fails the call unchanged, and the caller repeats. Every other error id of the trial holds only
    the object (fail closed): a batch goes on without it, a single delete answers
    `tpl.not_deletable` with the id as `cause`.
  - No answer names the referencing objects: the module asks as its carrier, which may read what
    the caller cannot.
  - The module's own references go in the same order: `discard` unlinks a run of 0.4 that names the
    document before it deletes it, and that link does not count as a blocker.
  - An answer of `blockers` the module cannot read, and one with blockers the carrier does not see
    or the kernel stopped counting, keep the object (counted) and never fail the batch.
- **A series with only a draft** is now refused by the kernel with `object.referenced` (its draft
  points at it) instead of `integrity.violated`.
- **Pages:** texts for `tpl.referenced`, `tpl.blockers_failed`, `blockers.unavailable`,
  `lock.held`, `object.frozen`, `object.not_found` and `room.not_empty` in the refusals of
  `discard`. The text for `tpl.copy_incomplete` is ready for when pages call `draft`, `proof` or
  `cloneAsNew`; none does yet.
- **Tests:** the test host models the kernel's refusal at the end of an operation and `blockers`;
  new tests for batches with a held object, the module's own links released, unreadable answers
  and errors of `blockers`.

## 0.5.0-alpha.3 (2026-12-25)

- **Deleting objects that carry a task (tasks 0.8):** the tasks module keeps a marker
  (`tasks:Open`, later also `tasks:Escalation`) on every open task and every task with a role, and
  the kernel asks `delete` on every type of an object it deletes. Wherever the module deletes an
  object that may carry `tasks:Task` (a document in `discard`, a run in `cancelRun` or when its
  selection cannot be completed, a failure mark of the upgrade in `retryFailed`, a job of 0.2
  during the upgrade), it now takes the task off first in the same order, and the marker goes
  with it. `discard` no longer refuses a waiting document with the module's task as
  `tpl.foreign_type`. Works with tasks 0.7 as well. Only the module's own task or one without a
  role is taken off; a task with another module's role stays, and the delete is refused as before
  (in `discard` per document, `tpl.foreign_type`). A frozen object is deleted whole, its task with
  it. In `discardDraft` the carrier holds the series and takes a task on the draft (the module's role or none) off first, then the author deletes it; another module's task stays and the delete is refused.
- **`retryFailed`** deletes at most 25 failure marks per call (each goes with its task); the rest
  follows in the next call.
- **New kind `letterhead`** for `tpl:Template` (`kind`), for a letterhead series. Additive:
  existing series keep their kind; a series of this kind is drafted and published like any other.
- **`upgradeStock` is `humanOnly`**: only a person's account starts it, with a request of its own.
  An agent a person invited never gets the rights its steps hand out (`grant.reserved`) and failed
  midway; agent accounts, drones and module carriers now get the kernel's
  `operation.human_only` (409), and calls from module code, hooks, schedules and generators
  `operation.direct_only` (409), before it runs.
- **Docs:** MODULE.md, "Base templates of other modules": `tpl:publish` is called in a later
  order than the one that created the edition; in the same order an edition another account wrote
  is refused with `tpl.publish_only`.

## 0.5.0-alpha.2 (2026-12-25)

For kernel 0.13.0-alpha.3 or later (`minKernel` `0.13.0-alpha.3`, `kernelFeatures` `failures` and
`module-transactions`; WIT `i3cm:module@0.13.0`: explicit transactions and `fail` for module code,
locks by filter through a marker type). Built and checked against the kernel tag `v0.13.0-alpha.3`.

**Breaking:**

- **Kernel 0.13.0-alpha.3 or later.** A kernel without the features `failures` and
  `module-transactions` refuses the package (`module.kernel_feature_missing`); kernels from 0.12.2
  to 0.13.0-alpha.1 refuse the pre-release `minKernel` (`module.bad_part`). The tag 0.13.0-alpha.2
  was never released with images.
- **Deleting a published edition or a proof is refused past the carrier** (new hook
  `guardEditionDelete`, `tpl.edition_frozen`, 409): the kernel now lets a frozen object be deleted
  as a whole, which until now kept editions. An edition the carrier cannot read is refused with the
  kernel's error.
- **Deleting a series with a published edition or a proof is refused past the carrier** (new hook
  `guardTemplateDelete`, `tpl.series_published`, 409): a frozen edition no longer holds the series
  it needs, so the delete would have left published editions without their series.
- **The drone accounts hold no write right.** `tpl:renderer` loses `write` on `tpl:Rendering`,
  `tpl:producer` loses `write` on `tpl:RunPending` and gains `create` on the new marker type
  `tpl:RunAttempt`. A drone reports failed attempts to the kernel under its own lock by filter, one
  counted attempt per lock and object (a repeat answers `"counted": false`).
- **`stepRun` and `failRun` ask for `create` on `tpl:RunAttempt`** instead of `write` on
  `tpl:RunPending`.
- **`stepRun` reports an error that ends a run itself** (the kernel's `fail` with `final`, under the
  drone's lock) and answers `{"more": false}`; the error with `params.final` comes only when that
  report fails.
- **The report of `upgradeStock` has one key for runs**: `runs: {moved, orphans, reported, closed,
  ids}`; `openRuns` and `runs.closed: {count, ids}` are gone, and so is `series` (`series.more`).
  The report is read in sections over several calls, without a limit of 1 000 objects; `stock`
  comes from the full counts.
- **`startRun` checks the links of a mark**: only references the mark's type declares
  (`tpl.bad_params`), only to targets the caller reads (`tpl.mark_denied`).
- **The filter aliases `@tpl:openRenderings`, `@tpl:openOfficeRenderings`,
  `@tpl:openLatexRenderings` are gone**; `@tpl:toRender`, `@tpl:toRenderOffice` and
  `@tpl:toRenderLatex` leave out documents the module rejected.

Changes:

- **`legacyHash` stays only on edition 1 as `upgradeStock` made it**: `publish` clears it, an
  author who changes such a draft clears it in the same order (`checkEdition` refuses otherwise;
  a link to the edition, and a published edition, are left alone), and only a published edition stands for documents of 0.4. `state` looks for it only in the
  document's series.
- **`discardDraft` on a series of 0.4** clears its field `status`: the series stays brought over.
- **`proof`** refuses an object not of the series' `forType` (`tpl.wrong_type`) and answers the
  findings of `check`.
- **`upgradeStock` brings each template of 0.4 over in one transaction with its waiting
  documents**: one end, all of it or nothing; a refusal marks the series in the same call and the
  step goes on. New type `tpl:UpgradeState` keeps the id of the open transaction at the server;
  `next` has the form `"v": 4` (earlier forms are refused). New parameter `dryRun`, new answer
  keys `waiting`, `largeSeries`, `wouldFail`, new mark cause `tpl.upgrade_tx_lost`. Edition 1 lies
  in every room of its template. The module's own findings no longer count towards
  `tpl.upgrade_systemic`. Transactions of the carrier left behind are rolled back after a minute;
  a call that fails after its begin rolls its transaction back itself. A request applied whose
  answer was lost is found by the growth of the transaction's count of objects over all pages it
  sent; an end still running (`ending`) is waited for (`waiting.errorId` `tx.ending`). A dry run
  keeps its state in a second `tpl:UpgradeState` (`dry: true`).
- **The hook `guardRenderingWrite` and the error `tpl.rendering_readonly` are gone.** An account the
  tenant gives `write` on `tpl:Rendering` may attach the part by hand to a document that exists;
  `checkRendering` checks it in full. **New hook `guardRenderingFields`** (error
  `tpl.rendering_by_module_only`): past the carrier, no change of `proof` or `rejectedWith` of a
  document that exists, no document linked to a run or taken off it, no change of a requester
  once named. A `rejectedWith` not in the form of an error id goes to the kernel as `tpl.rejected`.
- **New hook `guardRunWrite`** at `tpl:Run`: past the carrier, no write to the parts of a run.
  Other parts of a run are free, so people can work on the task at a run. `checkRun` checks that a
  run is created by the carrier, that past it a run changes only by attach, detach, update, text,
  link and unlink, and that `tpl:RunPending` comes off past it only with the kernel's failure
  type.
- **New marker type `tpl:RunAttempt`**, never attached (`guardMarker`).
- **New schedule `failRejected`** (every minute, as the carrier) and filter `@tpl:rejected`: the
  module reports documents with `rejectedWith` to the kernel as failed, with a fixed text and
  without `rejectedDetail`.
- **A rejected document can be retried in the kernel's failure list**: `onResolve` makes it from
  the edition in force where the reason can be mended.
- `onResolve` reads nothing for an ordinary write.
- An object that cannot be read in phase `create` of a run is noted and reported, also with an
  operation as data rule (it passed unchanged and not final before).
- The operations component uses WIT `i3cm:module@0.13.0`.
- **Read first, as the kernel.** An operation on a template, edition, document or run the caller
  cannot read answers the kernel's `object.not_found` before any hook of the module; a refusal at a
  room the caller cannot read is `room.unknown` (both passed on unchanged). `upgradeStock` passes
  `room.unknown` while deleting request rooms on like `rights.denied`.
- **Equal calls in one operation work.** The local names of the module's orders are fixed; the
  kernel keeps local names per call. Two equal calls of `request` or `startRun` in one operation of
  another module make two documents or runs instead of failing with `order.duplicate_ref`.
- **Listings page by the kernel's cursor only.** The file pane of a template pages the children of
  its node with `I3cm-Next` until it is absent; a short or empty page is not the end. A run's
  selection and `upgradeStock` go on at the kernel's `next`.
- **The end of a transaction with many documents no longer grows quadratically**: `checkRendering`
  reads each series and edition once per call instead of once per document.
- **`upgradeStock` repeats the end of a series' transaction after `order.retry`, `tenant.busy` or
  `server.busy`** instead of marking the series (the kernel leaves the transaction open after
  `order.retry`); if the kernel aborted it meanwhile, the next call marks the series with that
  error, and the third such end in a row marks it too. A dry run ends the same way. `lock.held` and
  `value.reserved` at the end abort the transaction and mark the series at once. An end that finds
  the transaction expired begins the series again.
- **A published edition or a proof is not hidden past the carrier** (`guardEditionDelete` also on
  `hide`, `tpl.edition_frozen`): the kernel leaves a hidden object out of every list module code
  reads, so `guardTemplateDelete` did not see a hidden published edition and its series could be
  deleted. An edition hidden before stays hidden past the guard; show it again before deleting
  its series.
- **`upgradeStock` brings templates of 0.4 with a file over again**: the ticket for the file was
  taken in the call that sent it in the series' transaction, where the kernel does not find it yet
  (`ticket.invalid` for every such template, in real and dry runs). A call now takes the tickets
  of up to 50 templates ahead (new type `tpl:UpgradeTicket`, read and written by the carrier only)
  and the following calls use them. A ticket is kept until the end of its transaction commits and
  is sent again after a rollback, an abort or a dry run (a dry run keeps its tickets for the real
  run); a refused ticket is taken again, the third refusal marks the template; `ticket.too_many`
  makes the call wait, which never marks a template and ends when tickets are used up or lapse.
  The ticket of a marked or passed-over template, one replaced after a version change, and those
  of two administrators calling at the same time stay valid but unrecorded for up to 24 hours and
  count against the kernel's limit of tickets per account. No profile of the module
  reads the tickets; an account with `read` on every type in `tpl` or with `history` there can see
  them, valid for at most 24 hours.
- **The page "Maintain templates" stops after 20 pages of a template's children** with its own
  message instead of saying the folder is missing.
- **A frozen job of 0.2 no longer holds the type `tpl:Job`**: the kernel deletes frozen objects,
  so `upgradeStock` removes it like any other; its mark no longer names the type, and
  `jobs.frozen` is only a part of `jobs.left`.
- **The pages "Maintain templates" and "Handle failed documents" have icons**
  (`i3cm/ui/icons/`); the kernel's `typecat` refuses a `work` page without one.
- **E-invoices take the VAT booked from gross prices.** The data may give `totals.taxes`, one
  entry per VAT category and rate; each amount may lie at most 0.01 from base times rate, and the
  invoice carries it (15.00 at 19 % as 12.61 and 2.39). Without it nothing changes. Data that
  already carried `totals.taxes` (ignored until now) are now checked: an entry needs `rate` and
  `amount`, and the list must match the lines; an empty list still gives nothing. See
  "E-invoices" in the README.

## 0.5.0-alpha.1 (2026-12-25)

A template is a series with numbered, frozen editions; failed attempts are counted by the kernel;
batch runs are made by an operations drone. For kernel 0.13.0-alpha.1 or later (`minKernel`
`0.13.0`), `dms` 0.6.0-alpha.2 and `tasks` 0.7.0-alpha.11. See "Upgrading from 0.4" in
[MODULE.md](MODULE.md).

**Breaking:**

- **Kernel 0.13.0-alpha.1** or later.
- **`upgradeStock` must run before anyone can ask for a document.** Until a template of 0.4 is
  brought over, `request` and `startRun` answer `tpl.not_converted`; waiting documents stay.
- **`tpl:user` is no longer bound to the room `tpl/active`.** The room is gone; the profile's right
  names the room `tpl`. Assigned at the root without a room (as in 0.4) it acts at `tpl` and below;
  assigned at `tpl` or a room below it, it acts there. An assignment made at `tpl/active` itself
  acts nowhere: assign it again at `tpl` or below.
- **The drones change with the module.** `tpl:fail` is gone: a drone reports failed attempts to the
  kernel (`POST /v1/objects/{id}/fail`). The filters are now `@tpl:toRender`, `@tpl:toRenderOffice`,
  `@tpl:toRenderLatex` (the old names stay as aliases in this version only). A renderer configured
  for 0.4 does not work against 0.5.
- **Batch runs through the operations drone.** `startRun` has a new form and no longer creates
  documents in the call; runs of 0.4 cannot be continued (`tpl.bad_run`). Finish them before the
  update.

Changes:

- **Failed documents and runs are resolved in the kernel's failure list** (by `tpl:admin`); the
  page "Handle failed documents" calls it. A discard there leaves the empty document with a task
  that says who deletes it; the module deletes nothing inside the kernel's order, whose hooks of
  other modules still read the document. The kernel detaches the rendering alone: when it notes
  the discard, the module ends the rendering's links and texts first (else the kernel refused the
  discard with `integrity.violated`).
- **A run with a mark** asks whether the carrier may create the document together with the mark
  in the target room (a mark requires its document, so asking for the mark alone was always
  refused with `tpl.mark_denied`).
- **The guard on renderings looks at what is written:** writes to other parts of a document (a
  title, a mark, a task, the failure the kernel notes) pass, and whoever asks for a document
  writes its rendering in that order, a tenant administrator as well.
- `publish` also publishes the draft of a retired series, which stays retired.
- `stepRun` checks every object of a run before it fails the run for what is missing.
- `upgradeStock` marks a template whose technique no edition may have (`tpl.broken_template`)
  instead of failing the whole call; the other templates are brought over.
- A continued `startRun` whose selection cannot be completed deletes the run and answers
  `deleted: true` with the reason; other errors leave the run as it is.
- Series with more than 100 editions (proofs count) are read in full.
- **A template is a series with numbered, frozen editions** (`tpl:Template`, new type
  `tpl:Edition`; assets are parts of their edition). New operations `draft`, `check`, `publish`,
  `discardDraft`, `retire`, `revive`. Only the module's carrier freezes an edition, in `publish`:
  hold, number, freeze, `current`. `tpl:author` has no `freeze` right. The status attribute and the
  room `tpl/active` are gone; a retired series carries the new part type `tpl:Retired`
  ([decision 0033](docs/decisions/0033-a-template-is-a-series-with-frozen-editions.md)).
- **Documents point to the edition they are made from.** Whoever asks names the edition in force;
  the new transaction hook `checkRendering` checks it (`tpl.edition_not_current`). A new edition
  never breaks a waiting document; `tpl.template_changed` remains only for the stock of 0.4. The
  template hash is gone; `tpl:Generated` names the edition
  ([decision 0034](docs/decisions/0034-the-requester-names-the-edition.md)).
- **Failed attempts are counted by the kernel.** `tpl:Rendering` is a processing type with three
  attempts; the kernel keeps a waiting time between them and attaches `tpl:RenderingFailure`, the
  module's hook attaches the task. Failures are resolved in the kernel's failure list, which
  `tpl:admin` may now use. Errors of `renderInput` carry `params.final`
  ([decision 0035](docs/decisions/0035-failures-counted-by-the-kernel.md)).
- **`request` at a limit answers `state: "rejected"`.** The document carries `rejectedWith` and waits
  until a drone reports it as final.
- **`retry` takes `edition`** (`same`, `current` or a published edition of the series); `discard`
  works for whoever asked for the document as well; both refuse a document with the kernel's failure
  (`tpl.kernel_resolves`).
- **Batch runs** are written by the carrier and worked off by the operations drone `templates-run`:
  `startRun`, `stepRun`, `failRun`, `cancelRun`, `retryRun`, new profiles `tpl:runner` and
  `tpl:producer`, new part types `tpl:RunPending`, `tpl:RunMissing`, `tpl:RunReport`,
  `tpl:RunCancel`. A run lies in its target room and holds at most 20 000 objects
  ([decision 0036](docs/decisions/0036-batch-runs-created-by-the-carrier.md)).
- **`proof`** makes a document from a draft (a frozen proof edition); **`cloneAsNew`** starts a new
  series from an edition.
- **`upgradeStock`:** new steps `templates` (one order per template, edition 1 with `legacyHash`),
  `documents`, `openRuns`, `activeRoom`; a report on how far the stock is (`stock`); `next` carries
  `"v": 3` ([decision 0037](docs/decisions/0037-the-stock-moves-per-template.md)).
- **Hooks:** new `guardRenderingWrite`, `checkEdition`, `checkTemplate`, `checkRun`,
  `guardRunDelete`, `guardRunCancel`, `onFailure`, `onResolve`; `checkRendering` runs at the end of
  the transaction; `guardFreeze` is gone (`tpl:Rendering` is `@noFreeze`, freezing a waiting
  document fails with the kernel's `object.no_freeze`).
- `tpl:renderer` and `tpl:producer` hold `write` on the part they work on, only for the kernel's
  `fail`; the hook `guardRenderingWrite` refuses every other write.
- The pages carry no icons (the kernel's page declaration has none).
- Error ids gone: `tpl.template_inactive`, `tpl.rendering_pending`, `tpl.run_cursor`,
  `tpl.requester_reserved`.

## 0.4.0-alpha.1 (2026-12-24)

Documents are created with the caller's own rights. Same kernel (0.12.7 or later, module interface
`i3cm:module@0.11.0`) and modules (`dms` 0.6.0-alpha.2, `tasks` 0.7.0-alpha.11) as 0.3.0-alpha.2.
**Breaking for tenants:** after the update nobody can ask for a document until the tenant
administrator assigns the new profile `tpl:issuer` at the rooms where documents are made; documents
already waiting are still rendered. See "Upgrading from 0.3.0-alpha" in [MODULE.md](MODULE.md).

- **The caller creates the document.** `tpl:request` writes in one order of the caller: the
  `dms:Document` without content, `tpl:Rendering`, its links and its data. Only the task of a
  document that fails at a limit of the processing (data over 4 MiB, more than 100 objects at a
  followed reference end) is attached by the module's carrier, in a second order of the same
  operation; both hold together or not at all
  ([decision 0031](docs/decisions/0031-documents-created-with-the-callers-rights.md)).
- **Who may ask:** whoever may create `dms:Document` in the target room (from `dms`), holds
  `tpl:issuer` there and reads the template (`tpl:user`). The target is checked as
  `create@dms:Document+tpl:Rendering`, in `request` and in `startRun`.
- **Two new profiles.** `tpl:issuer` (create `tpl:Rendering`, acting where it is assigned) and
  `tpl:generatedReader` (read `tpl:Generated`, acting where it is assigned). The right to ask and
  the right to find finished documents are separate
  ([decision 0030](docs/decisions/0030-requesting-separate-from-reading-generated.md)). The tenant
  administrator assigns them; accounts (agents, drones, the carrier of another module) get them
  through the API.
- **`request` takes `room`, `data` and `mark`.** `room` names the target room. `data` gives the
  data as a JSON object; the template's data rule is then not applied and no data operation runs
  (a data operation the template names must still be allowed in the tenant).
  `mark` attaches the part type of the module that asks (`{type, values?, links?}`) in the same
  order; the module checks only its form and five bans (a type of namespace `tpl`,
  `dms:Document`, `tasks:Task`, a link with a reference of namespace `tpl`, more than 20 links),
  the kernel checks the rest.
- **Attaching `tpl:Rendering` past `request` is checked.** The hook `guardRendering` (before)
  refuses to attach the part to a document the caller may not write, or one with content or
  `tpl:Generated`. The hook `checkRendering` (at the end of the operation) checks template,
  template state, worker, requester and data size of every rendering not made by the module's
  carrier. The kernel runs it in the identity of the operation's caller; the requester may be
  that caller or whoever created the document (the carrier of a module that calls
  `tpl:request` with its carrier inside a person's operation). No profile but the carrier's may
  hold `delete` on `tpl:Rendering`: with it, the part could be taken off a document the carrier
  made and attached anew past the check.
- **`request {document}` is gone:** it answers `tpl.bad_params` and points to `tpl:retry`, or to
  `tpl:discard` and a new request. `request` no longer answers `tpl.rendering_open`,
  `tpl.content_present` or `tpl.document_frozen`.
- **`renderInput`** also refuses a document whose worker is not the one its template gives
  (`tpl.broken_rendering`) and data over 4 MiB (`tpl.data_too_large`).
- **`tpl:Generated.generatedAt`**: set by `store`. A module that asked finds its finished documents
  with a filter of its own on its mark and `generatedAt.exists()`. Documents made before this
  version have no `generatedAt`.
- **`discard`** first ends the link of a run to the document, then deletes it: with the carrier,
  or, for a document with a type the carrier may not delete, with the caller's rights
  (`tpl.foreign_type` when neither may). The caller needs `delete` on every type of the document,
  `tpl:Rendering` included, so in practice a document with such a mark is refused until the mark
  is taken off. Several documents of one run are discarded in one call.
- **`upgradeStock`**: new step `requestRooms` (an empty request room goes with its assignments; a
  room whose deletion fails with an error of its own is passed over and kept, a missing right of
  the carrier stops the step);
  the last answer of the report adds `jobs` (`left`, `frozen`, `marked`), `jobType` (`"free"` or
  `"held"`) and `renderingRooms` (where documents wait, so where to assign `tpl:issuer`). The task
  of a mark on a frozen job says that it holds the type `tpl:Job`. `next` carries `"v": 2`; a `next`
  of 0.3 is refused, start again without it. The type `tpl:Job` is still declared: `jobType: "free"`
  in every tenant tells that a later version may remove it
  ([decision 0032](docs/decisions/0032-job-type-goes-once-no-tenant-holds-a-job.md)).
- Internally the failure state of a rendering is read and written in one place only, so that it
  can later move into the kernel without touching the operations.
- Local names in orders are derived from a hash over the caller and the call's parameters and
  carry the prefix `tpl-`, so they do not collide with those of a calling module. Known limit:
  two identical `request` calls, or two identical calls that start a new run, in one operation of
  another module fail as a whole with `order.duplicate_ref`; calls that differ work. A later
  kernel fixes this.

### Fixes carried over from 0.3.0-alpha.3 (2026-12-24, not released on its own)

Small fixes of the pages.

- A question ("Delete …?") takes the focus on "No"; closed, the focus goes back to the button
  that opened it, in the steward's list and in `<tpl-resolve>`.
- "Saved." shows once in the node the frame builds again within a few seconds after a save, not
  on a later visit.
- In the steward's list, after "Retry" or "Discard" for the selection, the focus goes back to
  the button; when the buttons stay locked (nothing selected any more), it goes to "Select all".
  Known limit: when a document leaves the list or `<tpl-resolve>` after its action, the focus is
  not yet moved to the result.
- A new asset is checked against the template's asset names as `request` checks them: the
  attribute `name`, compared exactly (case matters); `template` is not allowed as a name.

## 0.3.0-alpha.2 (2026-12-20)

Pages for the browser frame; nothing else changes. Same kernel (0.12.7 or later) and modules
(`dms` 0.6.0-alpha.2, `tasks` 0.7.0-alpha.11); no new right, no new profile, no upgrade step.
The package now carries browser code (`ui/tpl/`); pages count after the server's next start.
The calls of the pages were tried against a running kernel 0.12.8; the pages were not yet
shown in a browser. On a kernel before 0.12.9, do not delete `tpl:Config`: creating it again
fails with `config.exists` (save an empty list instead).

- **Maintain templates** (`main`, level `work`, for whoever may write `tpl:Template` in the room
  `tpl`): every template by status, with a filter over the name; a row opens the template's node.
  There the component `<tpl-template-files>` sets or replaces the template file (upload token and
  the order operation `content`, so also the first file and a change of format), replaces the
  sample data and the description, and adds assets (not under a name the template's assets have
  already) ([decision 0028](docs/decisions/0028-two-work-views-no-page-for-users.md)).
- **Handle failed documents** (`renderings`, level `work`, listed for holders of `tpl:steward`):
  the failed documents the caller reads, through `@tpl:failedRenderings`, grouped by template and
  error id, without the title of a document; details in the row (error text, data as a
  download); `retry` and `discard` for one, a group or all loaded documents, 50 per call, with
  the refusals and their texts.
- **Template settings** (`config`, level `moduleadmin`, for whoever may write `tpl:Config` in the
  room `tpl`): `dataOperations`, one data operation of another module (`ns:…Data`) per line,
  written against the version read.
  **Transitional: it goes when the kernel's shared settings page shows a module's configuration
  to whoever may write it**
  ([decision 0029](docs/decisions/0029-transitional-settings-page.md)).
- Node templates for the aspects `templates` (status with its signal and the files),
  `renderings` (state, retry and discard) and `runs` (`runState` when asked).
- Signal classes: a failed document `error`, a draft template `draft`, a retired one `neutral`.
- `tpl:Rendering` gets a display name from its own attribute `requestedAt` ("Rendering of …"),
  never from the document.
- Texts of the pages in English and German; `tpl-module-title` names the module.
- Node tests of the declaration (`test/module.test.mjs`) and of the components
  (`test/ui/`) run in the CI against the kernel checkout's frame.

## 0.3.0-alpha.1 (2026-12-20)

For kernel 0.12.7 or later (`minKernel`; the component still uses the module interface
`i3cm:module@0.11.0`). Requires `base`, `dms` and `tasks`; built against `dms` 0.6.0-alpha.2 and
`tasks` 0.7.0-alpha.11. A pre-release: the new flow is covered by the native tests and was tried against a running
kernel 0.12.8 with `dms` 0.6.0-alpha.4 and `tasks` 0.7.0-alpha.11, with simulated drones (no
real rendering). After the upgrade, stop the drones, call
`tpl:upgradeStock` in each tenant until an answer has no `more`, assign `tpl:steward`, check the
assignment of `tpl:renderer` and start the drones with their new configuration (MODULE.md of that version,
"Upgrading from 0.2.x").

**A part type on the document instead of a job queue**
([decision 0023](docs/decisions/0023-part-type-on-the-document-instead-of-a-job-queue.md)).

- `request` and `startRun` create the `dms:Document` at once, without content, in one `create`
  that carries `dms:Document` and the new part type `tpl:Rendering` (state `open` or `failed`,
  worker, hashes, attempts; texts `tpl:renderingData` and `tpl:renderingError`, both left out of
  `grep` and full-text search). `store` sets the content, takes the part off and attaches
  `tpl:Generated`. No code creates a `tpl:Job` any more.
- A limit of the processing no longer refuses a request: data over 4 MiB
  (`tpl.data_too_large`) and a followed reference end with more than 100 objects
  (`tpl.too_many_objects`) give a document in the state `failed`. Refused are only rights,
  target, form and a template that cannot be used.
- A final failure attaches a `tasks:Task` for the new role `tpl:steward`; a failure reported
  with `retry` below the third attempt attaches none
  ([decision 0024](docs/decisions/0024-tasks-only-for-final-failures.md)). The subject is the
  template's name and the error id, never the document's title. The data of a failed document
  stay, so that it can be repeated.
- New operations: `state {document}` and `runState {run, after?}` tell how far a document or a
  run is; `retry` and `discard` (`{document? | documents?}`, at most 50) end failed documents,
  `discard` waiting ones too. `request` takes `document` to ask again for a failed document.
- New profile `tpl:steward`. Its rights on `tpl:Rendering`, `tasks:Task` and `tpl:Resolve` name
  no room: the tenant assigns it at each room where documents are made, and once at `root` with
  the profile's rooms so that the steward reads the templates
  ([MODULE.md, Assigning `tpl:steward`](MODULE.md#assigning-tplsteward)).
- Marker types: `tpl:Attempt` now requires `tpl:Rendering`; new `tpl:Resolve` marks who may
  `retry` and `discard`
  ([decision 0025](docs/decisions/0025-marker-types-for-locking-and-resolving.md)). New hook
  `guardMarker` (`before` on `create`, also run on attach): either type is refused in every
  order that names it (`tpl.marker_type`, 409).
- New hook `guardFreeze` (`before` on `freeze` for `tpl:Rendering`): a document cannot be frozen
  while it waits for its rendering or has failed (`tpl.rendering_pending`, 409).
- A file someone puts into a waiting document ends its rendering: the drone's `fail` takes off
  only the module's parts and leaves the document (answer `state` `released`); `discard` does the
  same for one that had failed already (`released` in its answer). `runState` counts such
  documents under `released`.
- The module's task is taken off with every end a person may set on it. A task still linked into a
  series or under a whole (links from `tasks` before 0.7.0-alpha.10; the upgrade to
  0.7.0-alpha.11 removes the series links, a link under a whole is unlinked by hand) is left as
  it is, neither taken off nor updated. A new final failure
  gives the module's task the new subject and opens it. The module never writes `done` or
  `cancelled` to a task, and writes `role` only when it attaches the task, with every value it
  wants, since attaching again starts a task afresh.
- `discard` passes an error of the kernel in its check of the delete right on, instead of
  answering `tpl.foreign_type`.
- A run holds its documents: new end `tpl:Run.renderedDocuments` (not `documents`: every object
  has an end of that name as the target of `dms:Document.concerns`, and `runState` read that one),
  kept at the run ([decision 0027](docs/decisions/0027-a-run-holds-its-documents.md)). The aspect
  `runs` shows no counters any more; `runState` counts.
- `tpl:Config` (a `base:ModuleConfig`, one object per tenant in the room `tpl`) replaces
  `tpl:Settings` for the allow-list of data operations
  ([decision 0026](docs/decisions/0026-configuration-type-replaces-settings.md)). Until
  `upgradeStock` has moved them, the settings of 0.2 still count.
- `tpl:Rendering` and `tpl:Generated` move with their document (`@movesWithHost`).
- `upgradeStock` now brings the stock of 0.2 over. Steps: `clearFailures` (with `retryFailed`),
  `config`, `runs`, `jobs`, `marks`, `report`. Open jobs become documents waiting for their
  rendering; done jobs are deleted and their document linked to its run; failed and incomplete
  jobs are deleted (`jobs.dropped`); a job whose target room is gone gives a document in the
  room `tpl` (`jobs.rehomed`). Failure marks carry a `tasks:Task` for the role `tpl:admin`.
  Whoever may create `tpl:Config` in the room `tpl` may call it. New bound: 8 MiB of data texts
  copied per call.
- The aspect `jobs` is now `renderings`; the tab `jobs` of a template is `renderings`.
- The three worker components are unchanged.

**Breaking changes**

- **`job` → `document`.** `request` answers `{document, title, dataHash, state}`; `startRun`
  answers `{run, documents, failed, skipped, next}`; `store` answers `{document, metrics?}`;
  `fail` answers `{document, state, attempts}`. `title` is never `null`.
- **`jobInput` → `renderInput`.** The answer has the same form. `id` in `renderInput`, `store`
  and `fail` is the id of the document.
- **Filters.** `@tpl:openJobs`, `@tpl:openOfficeJobs`, `@tpl:openLatexJobs` and
  `@tpl:failedJobs` are gone. Drones lock by `@tpl:openRenderings`,
  `@tpl:openOfficeRenderings` or `@tpl:openLatexRenderings` on the type `tpl:Rendering`;
  `@tpl:failedRenderings` lists failed documents. A drone with the configuration of 0.2 finds
  no work.
- **Error ids gone:** `tpl.job_closed` (now `tpl.rendering_closed`), `tpl.broken_job` (now
  `tpl.broken_rendering`), `tpl.job_open`, `tpl.result_too_large`, `tpl.no_upload`. New:
  `tpl.rendering_open`, `tpl.rendering_pending`, `tpl.marker_type`, `tpl.content_present`,
  `tpl.document_frozen`, `tpl.foreign_type`, `tpl.no_data`.
- **No 16 MiB limit for a result.** `store` passes the drone's ticket into the order unchanged
  and never reads the file; the only bound is the kernel's limit for an upload.
- **A repeated `store`** without the `Idempotency-Key` of the first answers `tpl.not_found`,
  no longer the document filed before. Drones send the header with `store` and `fail`.
- **`tpl:renderer`** reads `tpl:Rendering` and creates `tpl:Attempt` in `root` instead of
  reading `tpl:Job` in `tpl`. Check the assignment of the drone's account.
- **`tpl:requester`** no longer deletes jobs; the hook `guardJobDelete` is gone. `request` for
  a single document does no room work and assigns nothing; only `startRun` uses request rooms.
- **`tpl:admin`** keeps `tpl:Config` instead of `tpl:Settings`.
- `tpl:Job` and `tpl:Settings` stay declared until 0.4, for `upgradeStock` only.

Docs, carried over from before this version: the upgrade from 0.1.x names the operator's step
on kernel 0.12.5 or later (accept `tpl:user`, which the kernel's `upgrade-012` lists as
`dropped`, and install 0.2.3 before `--apply`); it is described in the `MODULE.md` of the tag
`v0.2.3`.

## 0.2.3 (2026-12-09)

- **Fixed: `upgradeStock` failed with `order.duplicate_ref`** as soon as one call created the
  request rooms of two or more accounts. The kernel keeps local references for the whole module
  order, across its orders; every request room created now has a reference of its own. The test
  host checks local references the same way.

## 0.2.2 (2026-12-09)

- First published release of 0.2: the same module code as 0.2.0, released with a signed module
  package `tpl`. Operators install 0.2.3, which fixes the `order.duplicate_ref` defect of 0.2.2;
  everything said under 0.2.0 applies.
- The tags `v0.2.0` and `v0.2.1` have no package: the release workflow did not yet allow this
  repository to publish the module `tpl`, and the checks of 0.2.1 failed on a test that compared
  the module version with a fixed string. That test now compares it with the crate version.

## 0.2.0 (2026-12-09)

For kernel 0.12.4 or later (`minKernel`, module interface `i3cm:module@0.11.0`); requires `dms`
0.5.1 or later. A kernel from 0.12 on no longer loads 0.1.9, whose profiles carry conditions.
After the upgrade, call `tpl:upgradeStock` in each tenant until an answer has no `more`
(MODULE.md of that version, "Upgrading from 0.1.x").

- Rights through rooms instead of conditions
  ([decision 0021](docs/decisions/0021-rights-through-rooms-without-conditions.md)). New rooms
  `tpl/active` and `tpl/requests` (created by the kernel); placement rule `activeTemplate`; new
  profile `tpl:requester`, whose rights name no room; `tpl:user` reads templates in
  `tpl/active`; `tpl:keeper` gains the rows for the rule, request rooms, assignments and
  bringing the stock over. Profiles say whom they are for (`assign`).
- `request` and `startRun` create jobs and runs in the caller's request room and assign
  `tpl:requester` there on first use (an assignment object naming its profile).
- The document's room is chosen in three steps; new error `tpl.target_ambiguous` (422). A
  request without objects no longer needs read access to the room object `tpl`.
- Hook `guardJobDelete`: only `done` or `failed` jobs can be deleted, by anyone
  (`tpl.job_open`, 409).
- New operation `upgradeStock {next?, retryFailed?, limit?}` for module administrators: moves
  the jobs and runs of earlier versions into request rooms, in budgeted calls that can be
  repeated (50 objects by default, request rooms for 20 accounts, 5 seconds); an object that
  cannot be moved is marked with the new type `tpl:UpgradeFailure` after a real failed attempt
  and passed over until a run with `retryFailed`. Errors that are not about one object are
  passed on and never mark; three failures with the same error id (other than `lock.held`)
  stop the run. New errors
  `tpl.upgrade_object_failed`, `tpl.upgrade_mark_failed` and `tpl.upgrade_systemic` (409). No lifecycle hook: nothing
  holds the new version back in a tenant
  ([decision 0022](docs/decisions/0022-the-stock-moves-by-an-operation.md)).
- An agent a person invited cannot be given `tpl:requester` by module code: `request` and
  `startRun` answer `tpl.requester_reserved` (409); a tenant administrator assigns it.
- `tpl.no_module_room` now covers all three rooms and names the missing one in `params.room`.
- Module interface `i3cm:module@0.11.0`: files travel as tickets (`tk_…`); `store` takes the
  drone's ticket and attaches the document's content with a ticket of its own.
- Behaviour changes against 0.1.9: MODULE.md of that version, "Upgrading from 0.1.x".
- Tests: a stateful model of the kernel (`World`) with the catalog the kernel's `typecat` writes.
- CI against kernel `v0.12.4`, with `typecat check`; a tag `v<x.y.z>` packs the module, and the
  release job signs and publishes the package.

Open:

- Measure the cost of one page of `startRun` against the kernel's time budget for an operation.
- A test against a running kernel 0.12.4 (the unit tests run against a model of the kernel).
- A mutation run over the room and right rows: each change must make a unit test fail.
