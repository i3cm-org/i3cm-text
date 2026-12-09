# Operations and hooks

The module's operations are code in `ops/`, a WebAssembly component the kernel runs in the order
of the call. They are called as

```
POST /v1/modules/tpl/ops/{op}
```

with a JSON body. Every parameter, answer and error is specified in
[MODULE.md, Operations for people](../../MODULE.md#operations-for-people) and
[The drone job contract](../../MODULE.md#the-drone-job-contract). This page gives the overview.

| Operation | Called by | Acts as | Does |
|---|---|---|---|
| `request` | people, agents, modules | caller, then carrier `tpl:system` | opens one job for one document |
| `startRun` | people, agents, modules | caller, then carrier | opens one job per object of a query page, in a run |
| `jobInput` | drone | drone | answers the worker, its task and the inputs of a job |
| `store` | drone | carrier, after checking the drone | files the result as a `dms:Document` and closes the job |
| `fail` | drone | carrier, after checking the drone | records a failure; retries up to 3 attempts |
| `guardJobDelete` | the kernel only (hook) | the deleting identity | lets a job be deleted only when it is `done` or `failed` |
| `upgradeStock` | module administrators (`tpl:admin`, tenant administrators) | carrier, after checking the caller | moves jobs and runs of earlier versions into request rooms, a budgeted part per call |

The operations that write act as the module's carrier `tpl:system` (`impersonates: ["system"]`
in `i3cm/module.ts`). No profile lets a person or a drone write a job, a run or a generated
document directly; these writes happen only here.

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
9. the `pdfStandard` can be written on the job's route (`tpl.bad_template`);
10. `eInvoice`, if set, is a known profile with `typst` → `pdf` and no standard or `a-3b`
    (`tpl.bad_template`);
11. `documentDate`, if given, is a calendar date (`tpl.bad_params`);
12. every object can be read (`tpl.not_found`);
13. every object carries the template's `forType`, if set (`tpl.wrong_type`);
14. the caller may create a `dms:Document` where the document goes: in a room of the first object,
    or in the room `tpl` without objects (`tpl.no_target_rights`); asking needs no read access to
    the room objects. An object in several rooms the caller may file in needs exactly one of them
    the caller reads (`tpl.target_ambiguous`).

Then, last, the room work: the caller's request room below `tpl/requests` is found or created
as the carrier, and `tpl:requester` is assigned there if the caller does not read the room yet;
the run and the jobs are created in that room in the same order
([MODULE.md, Rooms and rights](../../MODULE.md#rooms-and-rights)).

Checks 7 to 10 exist so that a drone never takes a job it cannot run. Check 14 exists because the
document holds data read with the caller's rights and lands where everyone who reads that room
sees it ([0009](../decisions/0009-document-in-room-of-source.md)).

### `request`

```json
{ "template": "T", "object": "I", "title": "optional", "documentDate": "2026-11-29" }
```

```json
{ "job": "J", "title": "Rechnung R-1", "dataHash": "sha256:…" }
```

`objects` (a list) may name several objects, at most 50 together with `object`; the first
decides the target room. A repeated call opens a second job: send an `Idempotency-Key`.

### `startRun`

```json
{ "template": "T", "type": "sales:Invoice", "filter": "sales:overdue" }
```

```json
{ "run": "RUN", "jobs": ["J0"], "skipped": [ { "object": "I2", "errorId": "tpl.no_target_rights" } ], "next": null }
```

- Exactly one of `filter` (a named filter) and `where` (an expression).
- One call takes one page of at most `limit` (1 to 50) objects. Continue with `after` set to
  `next` and `run` set to the run's id. A continuation must give the run's `cursor`; otherwise
  `tpl.run_cursor` (409). After the last page the cursor is `!complete`.
- An object that fails its own checks is listed in `skipped` and gets no job. A failing data
  operation instead fails the whole call: the kernel aborts the order of a failed operation call.
- The query runs in the caller's identity, so a run covers only objects the caller may read.

## `jobInput`, `store`, `fail`

These are the drone's side; the loop and the retry rules are in
[interfaces.md](interfaces.md#the-drone-job-contract).

- `jobInput {id}` answers `{worker, task, inputs}`. It recomputes the template hash and answers
  `tpl.template_changed` (409) if the template changed since the request.
- `store {id, status: "done", upload, mediaType, filename?, metrics?, toolVersion?}` checks that
  the caller may create `tpl:Attempt` on the job (`tpl.not_a_renderer`), checks the template hash
  again, checks the media type against the template's `output`, reads the file of the drone's
  ticket `upload` (`tk_…`, at most 16 MiB, `tpl.result_too_large`) and writes in one order: the
  document in the job's target room with the file (attached with a ticket of the module's own), `tpl:Generated`, the job closed as `done`, the job's data cleared, and a link
  `dms:Document.concerns` to each subject. For a job already `done` it answers the document filed
  before and writes nothing.
- `fail {id, status: "failed" | "retry", errorId, description, hint?}` adds one to `attempts` on
  every call. `failed` closes the job; `retry` keeps it open until 3 attempts are reached. A
  closed job loses its data text.

`store` and `fail` write only if the job still has the version the operation read
(`expectVersions`), so two reports of the same job cannot both be written.

## Calling the module from another module

A module calls the operations through the kernel's `call` of the module interface, in the same
order and identity, for example `tpl:request` with the template it found by its `purpose` (see
[tenant-admin/templates.md](../tenant-admin/templates.md#base-templates-of-other-modules)). A
module that provides data for templates offers an operation named `ns:…Data` that answers a JSON
object; the tenant must put it on the allow-list.

## `upgradeStock`

```json
{ "next": { "step": "jobs", "after": "…" }, "limit": 50 }
```

```json
{ "jobs": { "moved": 100, "orphans": 0, "frozen": 0 }, "runs": { "moved": 0, "orphans": 0, "frozen": 0 },
  "failed": 0, "failures": { "marked": 0, "cleared": 0, "unmarked": 0 }, "more": true, "next": { "step": "jobs", "after": "…" } }
```

- Brings the stock of 0.1.x over after an upgrade: call it with `{}`, then with the `next` of each
  answer, until an answer has no `more`. Both parameters are optional.
- Steps: `clearFailures` (only with `retryFailed`), `jobs`, `runs`, `report` (only reads).
- At most `limit` (default 50, up to 100) jobs and runs, 20 pages of the room `tpl`, request
  rooms for 20 accounts and 5 seconds per call. The work is what still lies
  in `tpl`, so a run over a stock brought over writes nothing.
- A failing write: `tpl.upgrade_object_failed` (409) with `params.next`; calling with it passes
  the object over and marks it (`tpl:UpgradeFailure`). A failing mark: `tpl.upgrade_mark_failed`
  (409). Errors not about one object (`order.retry`, `module.…`, `rights.denied`,
  `placement.denied`, `placement.no_target`, `room.…`, `grant.…`) are passed on and never mark:
  repeat with the same `next`. Three failures with the same error id (not `lock.held`) stop the run
  (`tpl.upgrade_systemic`, 409); then fix the cause, then run again without `next` and without `retryFailed`; marked objects are passed over, the rest is tried. Use `retryFailed` only to retry the marked objects. `retryFailed` with `next` is refused.
- The caller needs the right to create `tpl:Settings` in the room `tpl`; otherwise
  `rights.denied` (404).

Details: [MODULE.md, `upgradeStock`](../../MODULE.md#upgradestock).

## Hooks

The module declares one hook, its handler marked `hookOnly`, and no lifecycle hook:

| Hook | Handler | Does |
|---|---|---|
| `before` `delete` on `tpl:Job` | `guardJobDelete` | refuses the delete with `tpl.job_open` (409) unless the job is `done` or `failed`; for everyone |

Details: [MODULE.md, Hooks](../../MODULE.md#hooks). The module has no schedules. The placement
rule `activeTemplate` is not a hook: the kernel applies it.
