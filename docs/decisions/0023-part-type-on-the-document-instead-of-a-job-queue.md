# 0023 — A part type on the document instead of a job queue

- Status: accepted (`tpl` 0.3.0-alpha.1, kernel 0.12.7); points 1, 2, 3 and 8 changed in 0.5.0-alpha.1, see the note at the end
- Date: 2026-12-20

## Context

Up to 0.2 a request opened a `tpl:Job` in the requester's own room. The job held the data, drones
locked open jobs, and only `store` created the `dms:Document`. The job was a queue beside the
objects: a second object for every document, with its own rooms, rights, delete rule and upgrade
path, and until the drone had finished nothing showed in the target room that a document was on
its way. A request was also refused for limits of the processing (data too large, a reference end
too long), although nothing was wrong with the caller's rights, the target or the form of the
request.

The module `dms` allows a document without content: only the title is required, and its
processing starts when a content is written. The kernel lets a part type carry texts, lets a
type move with the object that carries it, and lets a carrier pass a caller's pickup ticket on
into its own order.

## Decision

1. `request` and `startRun` create the `dms:Document` at once, in the target room, with title and
   date and without content, and with the part type `tpl:Rendering` in the same `create`. The
   part holds the state (`open` or `failed`), the worker, the template hash, the attempts and, as
   a text, the data read with the caller's rights.
2. Drones find their work by named filters on `tpl:Rendering`, lock the document, and report
   through `renderInput`, `store` and `fail`, all addressed by the document's id. `store` sets
   the content, takes `tpl:Rendering` off with its texts and links, and attaches `tpl:Generated`,
   in one order. There is no state `done`: made means the part is gone and `tpl:Generated` is
   there.
3. Limits of the processing do not refuse a request. The document is created in the state
   `failed`, with the error and without data. Refused are only rights, target and form; faults of
   the template count as form.
4. What the document already has is not repeated on the part: title, date, room and the objects
   concerned are those of the `dms:Document`.
5. The texts are named `renderingData` and `renderingError`. The kernel resolves a text type by
   its name, and `tpl:Job`, kept until 0.4 for the stock, declares `tpl:data` and `tpl:error`.
6. People without the role `tpl:steward` do not read `tpl:Rendering`. They ask the operations
   `state` and `runState`, which read as the module's carrier and answer neither data nor the
   error text.
7. `store` passes the drone's pickup ticket into the order unchanged. Module code never reads the
   file; the module has no size limit for a result.
8. A `before` hook on `freeze` refuses to freeze a document while it carries `tpl:Rendering`. A
   waiting or failed document is deleted through the operation `discard`.
9. `tpl:Job` stays declared until 0.4. No code creates one; `upgradeStock` takes the stock apart
   ([0022](0022-the-stock-moves-by-an-operation.md)).

## Alternatives considered

- **Keep the job and create the document early as well:** two objects for one thing, and the
  queue stays.
- **The waiting state on an object of the module's own, linked to the document:** that is the
  queue again, beside the object.
- **A placeholder content until the result is there:** it would start the processing of `dms`
  (rendering, unpacking, content hash) for a file that is not the document, and the module would
  later have to overwrite a content.
- **A read right on `tpl:Rendering` for every user:** rights hold per part and room. A right in
  every room would show the data of every waiting document, also in rooms whose documents the
  person does not read.
- **Answer a repeated `store` with "already done" before the rights check:** after the first
  `store` the drone reads nothing of the document, so the operation would have to give that answer
  to anyone who names an id, and so confirm to strangers that a generated document lies there. The
  kernel's `Idempotency-Key` answers the repeat without that.
- **Let other modules attach `tpl:Rendering` themselves:** the part holds data, template hash and
  worker that only `request` sets correctly.

## Consequences

- A document shows in its room from the request on, with a title and without a file; lists of
  documents show it to everyone who reads the room.
- Request rooms hold only runs. `request` for one document does no room work.
- Drones must be changed with the package: the filters, `renderInput` instead of `jobInput`, the
  document's id, `document` instead of `job` in the answers. The three worker components are
  unchanged.
- A second `store` or `fail` without the same `Idempotency-Key` answers `tpl.not_found`, because
  the part is gone. Drones send the header with both.
- The kernel deletes an object only for someone who may delete each of its explicit types. A
  person with the right to delete documents therefore cannot delete a waiting or failed document
  directly, nor a made one that carries `tpl:Generated`; `discard` covers the first two.
- A document frozen before this version, or on a path that runs no hook, can no longer be made or
  ended. The operations answer `tpl.document_frozen` for it and the work filters leave it out.
- Every order that takes a part off must end its texts and links first, in a fixed sequence: the
  kernel checks an order on its end state.

## Since 0.5

- Point 1: the part no longer holds a state, a template hash or attempts. It names the edition
  ([0034](0034-the-requester-names-the-edition.md)); `startRun` no longer creates documents, the
  operations drone does ([0036](0036-batch-runs-created-by-the-carrier.md)).
- Point 2: `fail` is gone; drones report failed attempts to the kernel, and the filters are
  `@tpl:toRender…` ([0035](0035-failures-counted-by-the-kernel.md)).
- Point 3: a document at a limit is created with `rejectedWith` instead of `failed`, and waits for a
  drone to report it.
- Point 8: the hook on `freeze` is gone; `tpl:Rendering` is `@noFreeze` and the kernel refuses to
  freeze a waiting document (`object.no_freeze`).
