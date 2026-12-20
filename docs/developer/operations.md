# Operations and hooks

The module's operations are code in `ops/`, a WebAssembly component the kernel runs in the order
of the call. They are called as

```
POST /v1/modules/tpl/ops/{op}
```

with a JSON body. Every parameter, answer and error is specified in
[MODULE.md, Operations for people](../../MODULE.md#operations-for-people) and
[The drone contract](../../MODULE.md#the-drone-contract). This page gives the overview.

| Operation | Called by | Does |
|---|---|---|
| `request` | people, agents, modules | creates one document without content, with `tpl:Rendering`; with `document`, asks again for a failed one |
| `startRun` | people, agents, modules | does the same for each object of a query page, in a run |
| `state` | whoever reads the document | tells how far a document is |
| `runState` | whoever reads the run | counts the documents of a run by state |
| `retry` | `tpl:steward` | opens failed documents again, with their data and the template as it is now |
| `discard` | `tpl:steward`, or whoever asked for the document | deletes documents still waiting or failed |
| `renderInput` | drone | answers the worker, its task and the inputs of a document |
| `store` | drone | sets the result as the document's content, takes `tpl:Rendering` off, attaches `tpl:Generated` |
| `fail` | drone | records a failure; up to 3 attempts, then a task for `tpl:steward` |
| `upgradeStock` | module administrators (`tpl:admin`, tenant administrators) | brings the stock of earlier versions over, a budgeted part per call |
| `guardFreeze` | the kernel only (hook) | refuses to freeze a document that carries `tpl:Rendering` |

Rules that hold for every operation except the hook:

- **Each one checks in the caller's identity and then reads and writes as the module's carrier**
  `tpl:system` (`impersonates: ["system"]` in `i3cm/module.ts`). This holds for the reading
  operations too: a caller often reads only one part of the document (a drone only
  `tpl:Rendering`, a requester only `dms:Document`). No profile lets a person or a drone write
  `tpl:Rendering`, `tpl:Generated` or a run directly.
- **First check and read, then write.** The kernel has no savepoints: an order or a call that
  fails aborts the whole operation, also if the code caught the error. A partial answer
  (`refused`, `skipped`, `failed`) therefore comes only from checks made before the write.
- **Taking a part type off is a fixed sequence in one order.** For `tpl:Rendering`: end its texts
  (only those that exist), unlink its ends `template` and `requestedBy` by their full reference
  names, take off a `tpl:Attempt` or `tpl:Resolve` attached by mistake, then detach. For a
  `tasks:Task` the module attached: unlink the ends a person may have set and that the task holds
  (`assignees`, `editor`, `parent`, `series`, `current`, `escalateTo`, `concerns`), take off a
  `tasks:Deadline`, then detach. Links other tasks hold to it (`subtasks`, `occurrences`,
  `currentOf`) can only stem from `tasks` before 0.7.0-alpha.10. The upgrade to 0.7.0-alpha.11
  removes the series links (except where it reports a failure or skips a frozen task); a link
  under a whole is unlinked by hand. Such links lie at objects the module does not change, so the
  task is then left as it is, and not updated either (`tasks` refuses every change of such a
  task), while the rest of the order goes on. The kernel checks an order on its end state and
  refuses a link or a type left without its part.
- **Ends by their full name.** `dms:Document` and `tasks:Task` both have an end `concerns`, and
  `tpl:Rendering` and `tpl:Generated` both an end `template`.
- Errors of the kernel pass through unchanged.

## `request` and `startRun`

Both run the same checks **in the caller's identity** before anything is written, in this order:

1. the template can be read (`tpl.not_found`);
2. it is `active`, or the caller may write it (`tpl.template_inactive`);
3. it has content (`tpl.no_content`);
4. its `dataRule` is valid (`tpl.bad_data_rule`);
5. a data operation named in the rule is on the tenant's allow-list (`tpl.operation_not_allowed`);
6. at most 100 assets (`tpl.too_many_assets`);
7. every asset is readable and has a set, unique name other than `template` (`tpl.bad_asset`);
8. the engine can write the output (`tpl.bad_template`);
9. the `pdfStandard` can be written on the worker's route (`tpl.bad_template`);
10. `eInvoice`, if set, is a known profile with `typst` → `pdf` and no standard or `a-3b`
    (`tpl.bad_template`);
11. `documentDate`, if given, is a calendar date (`tpl.bad_params`);
12. every object can be read (`tpl.not_found`);
13. every object carries the template's `forType`, if set (`tpl.wrong_type`);
14. the caller may create a `dms:Document` where the document goes: in a room of the first object,
    or in the room `tpl` without objects (`tpl.no_target_rights`); asking needs no read access to
    the room objects. An object in several rooms the caller may file in needs exactly one of them
    the caller reads (`tpl.target_ambiguous`).

Then the data are read, with the caller's rights. A limit of the processing does not refuse the
request: data over 4 MiB (`tpl.data_too_large`) or more than 100 objects at a followed reference
end (`tpl.too_many_objects`) give a document in the state `failed`, with the error, without data,
and with a task for the role `tpl:steward`.

Then one order of the carrier: one `create` in the target room that carries `dms:Document`
(`title`, `documentDate`), `tpl:Rendering` (`state`, `worker`, `requestedAt`, `templateHash`,
`dataHash`, `attempts` 0) and, in the failed state, `tasks:Task`; the links
`tpl:Rendering.template`, `tpl:Rendering.requestedBy` and `dms:Document.concerns` to each object;
and the text `tpl:renderingData` (or `tpl:renderingError`). The document is not created first and
the part attached later.

Checks 7 to 10 exist so that a drone never takes a document it cannot render. Check 14 exists
because the document holds data read with the caller's rights and lies where everyone who reads
that room sees it ([0009](../decisions/0009-document-in-room-of-source.md)).

### `request`

```json
{ "template": "T", "object": "I", "title": "optional", "documentDate": "2026-11-29" }
```

```json
{ "document": "D", "title": "Rechnung R-1", "dataHash": "sha256:…", "state": "open" }
```

`objects` (a list) may name several objects, at most 50 together with `object`; the first
decides the target room. `request` does no room work: request rooms hold only runs. A document
created in the failed state answers `"state": "failed"` and `"dataHash": null`. A repeated call
creates a second document: send an `Idempotency-Key`.

**With `document`** the same failed document is asked for again:

```json
{ "document": "D", "object": "I" }
```

- The caller must read the document, be able to create a `dms:Document` in its room and be able
  to write the document (`tpl.no_target_rights`); `tpl:steward` is not needed.
- The document must carry `tpl:Rendering` (`tpl.not_found`) in the state `failed`
  (`tpl.rendering_open`), have no content (`tpl.content_present`) and not be frozen
  (`tpl.document_frozen`). The rights are checked before the state.
- `template` is optional (default: the template of the rendering). The checks above run again
  and the data are read anew.
- One order, bound to the version read: `tpl:Rendering` back to `open` with `attempts` 0, the new
  hashes and `requestedAt`; `requestedBy` the caller; title, date and `dms:Document.concerns`
  replaced; the data text new, the error text ended; the module's task taken off. If a limit is
  hit again, the document stays `failed`, with the new error.

### `startRun`

```json
{ "template": "T", "type": "sales:Invoice", "filter": "sales:overdue" }
```

```json
{ "run": "RUN", "documents": ["D0", "D1"],
  "failed": [ { "object": "I1", "document": "D1", "errorId": "tpl.data_too_large" } ],
  "skipped": [ { "object": "I2", "errorId": "tpl.no_target_rights" } ], "next": null }
```

- Exactly one of `filter` (a named filter) and `where` (an expression).
- One call takes one page of at most `limit` (1 to 50) objects. Continue with `after` set to
  `next` and `run` set to the run's id. A continuation must give the run's `cursor`; otherwise
  `tpl.run_cursor` (409). After the last page the cursor is `!complete`.
- `documents` names every document the call created, also those created in the failed state;
  `failed` names the latter again with the object and the error. Both count in the run's `total`.
- An object that fails its own checks (`tpl.not_found`, `tpl.wrong_type`,
  `tpl.no_target_rights`, `tpl.target_ambiguous`) is listed in `skipped` and gets no document. A
  failing data operation instead fails the whole call: the kernel aborts the order of a failed
  operation call.
- The run lies in the caller's request room below `tpl/requests` and holds its documents at its
  end `renderedDocuments`, linked in the same order
  ([0027](../decisions/0027-a-run-holds-its-documents.md)). The room work (find or create the
  room, assign `tpl:requester`) is done for the run only, last ([MODULE.md, Request
  rooms](../../MODULE.md#request-rooms)).
- The query runs in the caller's identity, so a run covers only objects the caller may read.

## `state` and `runState`

```json
{ "document": "D" }
```

```json
{ "state": "failed", "attempts": 3, "requestedAt": "2026-11-29T10:00:00Z",
  "errorId": "template.compile_failed", "template": "T", "frozen": false }
```

- `state` is for whoever may read the part `dms:Document` of the object (`tpl.not_found`
  otherwise). Reading only another part, such as a task on it, is not enough. The answer never
  holds data or the error text.
- `open` and `failed`: the document carries `tpl:Rendering`; `attempts` and `requestedAt` are
  given, `errorId` if there is one. `done`: it carries `tpl:Generated`. `none`: neither.
  `template` is given unless the state is `none`; `frozen` always.

```json
{ "run": "RUN" }
```

```json
{ "total": 3, "open": 0, "failed": 1, "done": 1, "gone": 1, "next": null }
```

- `runState` is for whoever reads the run (`tpl.not_found` otherwise). The carrier counts over the
  run's end `renderedDocuments`, at most 500 per call. `next` is the position to pass as `after`,
  or `null` at the end; the caller adds the pages up.
- `total` is the run's attribute. `gone` is in the last answer only: documents the run counted
  that are linked no more (discarded or deleted). `released` counts documents someone put a file
  into: still linked, without `tpl:Rendering` and `tpl:Generated`.
- The pages are positions in the run's end `renderedDocuments`. A document deleted between two calls
  moves the later ones up, so a page may count one twice or miss one; the counts are exact only
  while nothing of the run is deleted.

## `retry` and `discard`

```json
{ "documents": ["D1", "D2"] }
```

```json
{ "retried": ["D1"], "refused": [ { "document": "D2", "errorId": "tpl.no_data" } ] }
```

Both take `document` or `documents`, at most 50 (`tpl.too_many_objects`), check every document
first and write after that. `refused` names what a check refused:

| Check | `errorId` |
|---|---|
| the caller may create `tpl:Resolve` on the document (the role `tpl:steward` in its room); this is false as well for a document without `tpl:Rendering`. `discard` also accepts the account in `requestedBy`, if it reads the part `dms:Document`. An error of the kernel's `may` (an id it cannot read) counts as "no" | `tpl.not_found` |
| the document is not frozen | `tpl.document_frozen` |
| `retry`: the document has no content | `tpl.content_present` |
| `retry`: the state is `failed` | `tpl.rendering_open` |
| `retry`: the data text exists | `tpl.no_data` |
| `retry`: the template is usable and active, checked as the carrier | the id of that check |
| `discard`: the carrier may delete the object with all its types (an error of the kernel here fails the call) | `tpl.foreign_type` |

- `retry` writes, per document: `state` `open`, `attempts` 0, `errorId` cleared, `templateHash`
  and `worker` of the template as it is now; the error text ended; the module's task taken off.
  The data stay those of the request. The steward need not read the template.
- `discard` deletes the document, in the state `open` or `failed`. With it end the rendering and
  the task. A document someone put a file into is not deleted: one order takes off the texts and
  links of `tpl:Rendering`, marker types, `tpl:Rendering` and the module's own task, and the
  document is listed in `released`. The delete ends the link from a run, so the run gets a new version: a `startRun` of
  that run at the same moment answers `version.changed` and is repeated.
- A kernel error in the write phase (`lock.held` for a document a drone holds, `version.changed`)
  fails the whole call and nothing is written. Repeat it, if needed without that document. There
  is no `force`: module code cannot break a lock.

## `renderInput`, `store`, `fail`

These are the drone's side; the loop and the rule for each answer are in
[interfaces.md](interfaces.md#the-contract-for-drones). `id` is the id of the document. All three
start alike: the caller reads the object (`tpl.not_found`), the object carries `tpl:Rendering`
(`tpl.not_found`), and the caller may create `tpl:Attempt` on it (`tpl.not_a_renderer`). The
carrier reads the rest: the drone does not read the part `dms:Document`.

- `renderInput {id}` answers `{worker, task, inputs}`. `task.name` is the document's title,
  `task.today` its `documentDate`, `task.data` the text `tpl:renderingData`. It recomputes the
  template hash and answers `tpl.template_changed` (409) if the template changed since the
  request. Other errors: `tpl.rendering_closed` (the state is `failed`), `tpl.content_present`,
  `tpl.too_many_assets`, `tpl.bad_asset`, `tpl.broken_rendering`.
- `store {id, status: "done", upload, mediaType, filename?, metrics?, toolVersion?}` answers
  `{document, metrics?}`. It refuses a failed document (`tpl.rendering_closed`), one with content
  (`tpl.content_present`) and a frozen one (`tpl.document_frozen`), checks the template hash
  again and the media type against the template's `output`, and writes one order bound to the
  version read: `content` on the document with the drone's ticket `upload` (`tk_…`) unchanged,
  `tpl:Rendering` taken off (see the sequence above), and only then `tpl:Generated` attached and
  linked to the template. Module code never reads the file: there is no size limit of the module.
  The content triggers the processing of `dms` in the same order.
- `fail {id, status: "failed" | "retry", errorId, description, hint?}` answers
  `{document, state, attempts}`. On a document that holds a file from elsewhere it records
  nothing: one order takes off `tpl:Rendering` (see the sequence above) and the module's own
  task, and the answer has `state` `released`. Otherwise it adds one to `attempts` on every
  call, stores `errorId` and writes the text `tpl:renderingError`. `retry` keeps the document open until 3 attempts are
  reached. A final failure sets `state` `failed` and attaches a `tasks:Task`
  (`subject` `<template name>: <errorId>`, `role` `tpl:steward`), unless the document carries a
  task already. The data text stays.

A second `store` or `fail` for the same document without the same `Idempotency-Key` answers
`tpl.not_found` once the rendering part is gone; drones send the header with both.

## Calling the module from another module

A module calls the operations through the kernel's `call` of the module interface, in the same
order and identity, for example `tpl:request` with the template it found by its `purpose` (see
[tenant-admin/templates.md](../tenant-admin/templates.md#base-templates-of-other-modules)). The
answer names the document, which exists from then on; `tpl:state` tells when it is made. A
module does not attach `tpl:Rendering` itself: only `request` sets its data, hash and worker. A
module that provides data for templates offers an operation named `ns:…Data` that answers a JSON
object; the tenant must put it on the allow-list.

## `upgradeStock`

```json
{ "next": { "step": "jobs", "after": "…" }, "limit": 50 }
```

```json
{ "config": { "merged": 1, "removed": 1 }, "runs": { "moved": 0, "orphans": 0 },
  "jobs": { "converted": 12, "finished": 380, "dropped": { "failed": 3, "incomplete": 1 }, "rehomed": 0 },
  "marks": { "tasked": 0 }, "failed": 0, "failures": { "marked": 0, "cleared": 0, "unmarked": 0 },
  "more": true, "next": { "step": "jobs", "after": "…" } }
```

- Brings the stock of 0.2.x (and 0.1.x) over after an upgrade: call it with `{}`, then with the
  `next` of each answer, until an answer has no `more`. All parameters are optional.
- Steps: `clearFailures` (only with `retryFailed`), `config` (the `tpl:Settings` of 0.2 become
  the one `tpl:Config`), `runs` (runs left in the room `tpl` by 0.1 move into request rooms),
  `jobs`, `marks` (marks of 0.2 get their task), `report` (only reads).
- `jobs` takes every `tpl:Job` apart where it lies, each in an order of its own that also deletes
  it. An open job with template and data becomes a document waiting for its rendering
  (`converted`), in the job's target room, or in the room `tpl` if that room is gone (`rehomed`,
  `rehomedIds`). A done job links its document to its run and is deleted (`finished`). Failed
  jobs and open jobs without template or data are deleted (`dropped.failed`,
  `dropped.incomplete`).
- At most `limit` (default 50, up to 100) objects, 20 pages, request rooms for 20 accounts,
  8 MiB of copied data and 5 seconds per call. A run over a stock brought over writes nothing.
- A failing write: `tpl.upgrade_object_failed` (409) with `params.next`; calling with it passes
  the object over and marks it: one object with `tpl:UpgradeFailure` and a `tasks:Task` for the
  role `tpl:admin`. A failing mark: `tpl.upgrade_mark_failed` (409). Errors not about one object
  (`order.retry`, `module.…`, `rights.denied`, `placement.…`, `room.…`, `grant.…`, `config.…`)
  are passed on and never mark: repeat with the same `next`. Three failures with the same error
  id (not `lock.held`) stop the run (`tpl.upgrade_systemic`, 409); then fix the cause and run
  again without `next` and without `retryFailed`; marked objects are passed over, the rest is
  tried. Use `retryFailed` only to retry the marked objects; it deletes the marks with their
  tasks. `retryFailed` with `next` is refused.
- The caller needs the right to create `tpl:Config` in the room `tpl`; otherwise `rights.denied`
  (404).

Details: [MODULE.md, `upgradeStock`](../../MODULE.md#upgradestock). Why an operation and no hook:
[0022](../decisions/0022-the-stock-moves-by-an-operation.md).

## Hooks

The module declares three hooks with two handlers, both marked `hookOnly`, and no lifecycle
hook:

| Hook | Handler | Does |
|---|---|---|
| `before` `freeze` on `tpl:Rendering` | `guardFreeze` | refuses the freeze with `tpl.rendering_pending` (409) while the document carries `tpl:Rendering`; for everyone |
| `before` `create` on `tpl:Attempt` and on `tpl:Resolve` | `guardMarker` | refuses to create or attach a marker type with `tpl.marker_type` (409); for everyone. The kernel runs a type's `create` hooks on attach as well; `may` does not ask hooks, so the right still marks its holder |

A frozen document takes no content, so one frozen while it waits could never be made nor ended.
Once the document is made or discarded, nothing holds it. A document frozen all the same (before
this version, or on a path of the kernel that runs no hooks) is handled: `store` and `fail`
answer `tpl.document_frozen`, `retry` and `discard` refuse it, `state` reports `frozen: true`, and
the work filters leave it out.

Details: [MODULE.md, Hooks](../../MODULE.md#hooks). The module has no schedules. The placement
rule `activeTemplate` is not a hook: the kernel applies it.
