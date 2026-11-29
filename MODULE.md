# The i3cm module `tpl`

The module `tpl` brings document templates into an i3cm tenant. A template is an object.
A document is asked for with an operation, made by a drone and filed as a `dms:Document`.

This file describes the module as the code in `i3cm/` and `ops/` implements it. The
rendering itself is described in [README.md](README.md).

Contents:

- [How a document is made](#how-a-document-is-made)
- [Layout](#layout)
- [Types](#types)
- [Profiles and the carrier](#profiles-and-the-carrier)
- [Filters and aspects](#filters-and-aspects)
- [The data of a document](#the-data-of-a-document)
- [Operations for people](#operations-for-people)
- [The drone job contract](#the-drone-job-contract)
- [Errors](#errors)
- [Limits](#limits)
- [Building, packing, tests](#building-packing-tests)
- [Known limitations](#known-limitations)

## How a document is made

1. An author saves a template as a `tpl:Template`. The template file is the object's
   content. Files the template uses (logo, fonts, includes) are `tpl:Asset` objects.
2. Someone calls `tpl:request` with the template and the objects the document is about.
   The operation reads the data with the caller's rights and opens a `tpl:Job`. The job
   holds the data.
3. A drone takes open jobs from the filter `@tpl:openJobs` by lock. It asks `tpl:jobInput`
   for the worker's task and inputs and runs the worker `templates`.
4. The drone hands the file to `tpl:store`. The operation files it as a `dms:Document`
   that concerns the job's objects, attaches `tpl:Generated` and closes the job. A worker
   error goes to `tpl:fail` instead.

`tpl:startRun` does step 2 for many objects at once: one job per object, grouped in a
`tpl:Run`.

The module does not render. Every document goes through a drone.

## Layout

| Path | Content |
|---|---|
| `i3cm/module.ts` | Module name, required modules, room, profiles, carrier, operations, filters |
| `i3cm/types/templates.ts` | The types |
| `i3cm/aspects/templates.ts` | The aspects `templates` and `jobs` |
| `i3cm/i18n/de.ftl`, `i3cm/i18n/en.ftl` | Names and labels |
| `ops/logic/` | Crate `tpl-logic`: the operations, written against a small `Host` trait |
| `ops/component/` | Crate `tpl-ops`: the WebAssembly component that connects `tpl-logic` to the kernel |
| `ops/wit/module.wit` | The kernel's interface for module code (world `module`) |

The module is called `tpl`. It requires the modules `base` and `dms`. It has one room,
`tpl`. Templates, assets, jobs and runs live there.

## Types

All types are in the namespace `tpl`.

### `tpl:Template`

A document template. The object has content: the template file. That is a Typst source
(`engine` `typst`) or a Word document with tags (`engine` `docx`).

| Attribute | Type | Meaning |
|---|---|---|
| `name` | string, indexed | Name of the template |
| `kind` | `letter`, `invoice`, `dunning`, `minutes`, `report`, `other`; indexed | Kind of document |
| `engine` | `typst`, `docx` | The engine that fills the template |
| `output` | `pdf`, `docx` | Format of the result |
| `pdfStandard` | string, optional | PDF standard, passed to the worker as it is |
| `locale` | string, optional | Locale for numbers, money and dates |
| `dataRule` | string, optional | JSON: how the data are read, see [The data of a document](#the-data-of-a-document) |
| `forType` | string, optional, indexed | The template is offered on objects of this type |
| `titlePattern` | string, optional | Title and file name of generated documents |
| `status` | `draft`, `active`, `retired`; indexed | A template that is not `active` can be used only by someone who may write it |

Texts:

- `description` (`text/markdown`): a description for people.
- `sample` (`application/json`): example data, for previews and checks.

Reference ends on a template: `assets`, `jobs`, `runs`, `generated`.

### `tpl:Asset`

A file a template uses. The object has content: the file.

| Attribute | Type | Meaning |
|---|---|---|
| `name` | string, indexed | The name the template uses for the file, for example `logo.png` or `fonts/Brand.otf` |

Reference: `template` to one `tpl:Template` (other end `assets`). An asset is part of its
template.

### `tpl:Job`

One document to make.

| Attribute | Type | Meaning |
|---|---|---|
| `state` | `open`, `done`, `failed`; indexed | State of the job |
| `requestedAt` | date and time | When the job was opened |
| `documentDate` | date | Date of the document: the day of the request |
| `templateVersion` | integer | Version of the template when the job was opened |
| `dataHash` | string | `sha256:` and the hex SHA-256 of the data text |
| `attempts` | integer | Number of reported failures |
| `title` | string, optional | Title of the document |
| `targetRoom` | string, optional | The room the document goes to |
| `errorId` | string, optional | Error id of the last failure |
| `toolVersion` | string, optional | Tool version the drone reported with the result |

Texts:

- `data` (`application/json`): the data of the document. The text is marked `noGrep`.
- `error` (`text/plain`): the last error.

The operations address these texts as `tpl:data` and `tpl:error`.

References:

| Reference | Target | Other end |
|---|---|---|
| `template` | one `tpl:Template` | `jobs` |
| `subjects` | any objects, several | `templateJobs` |
| `requestedBy` | one `base` carrier | `requestedTemplateJobs` |
| `result` | at most one `dms:Document` | `templateJob` |
| `run` | at most one `tpl:Run` | `jobs` |

### `tpl:Run`

A batch: one job per object of a filter. Used for serial letters and dunning runs.

| Attribute | Type | Meaning |
|---|---|---|
| `filter` | string | The condition the run was started with |
| `requestedAt` | date and time | When the run was started |
| `total` | integer | Number of jobs opened |

References: `template` to one `tpl:Template` (other end `runs`), `requestedBy` to one
carrier (other end `requestedTemplateRuns`). The jobs of a run are at its end `jobs`.

A run has no state and no counters for finished jobs. Its progress is the state of its
jobs. `store` and `fail` never write to the run, so jobs that finish at the same time do
not compete for it.

### `tpl:Generated`

Attached to a `dms:Document` that was made from a template. It records what made the
document. The type requires `dms:Document`.

| Attribute | Type | Meaning |
|---|---|---|
| `templateVersion` | integer | Version of the template when the result was stored |
| `dataHash` | string | The job's `dataHash` |
| `engine` | string | The template's `engine` and the tool version in brackets, for example `typst (templates@0.1.0)` |

Reference: `template` to at most one `tpl:Template` (other end `generated`).

## Profiles and the carrier

| Profile | For | Rights |
|---|---|---|
| `tpl:user` | People who use templates | Read `tpl:Template` and `tpl:Asset` in the room `tpl` while the template is active. Read `tpl:Job` and `tpl:Run` where `requestedBy` is the user. Read `tpl:Generated` in every room. |
| `tpl:author` | People who write templates | Everything in `tpl:user`. Read, write, create and delete `tpl:Template` and `tpl:Asset` in the room `tpl`, in every status. |
| `tpl:renderer` | The drone that renders | Read `tpl:Job`, `tpl:Template` and `tpl:Asset` in the room `tpl`. |
| `tpl:keeper` | Only the carrier `tpl:system` | Read, write and create `tpl:Job` and `tpl:Run` in the room `tpl`. Read `tpl:Template` and `tpl:Asset`. Read, create and write `dms:Document` and `tpl:Generated` in every room. Read every type in every room. |

No profile lets a person or a drone write a job, a run or a generated document. These
writes happen only inside the operations `request`, `startRun`, `store` and `fail`. Those
operations act as the module's carrier `tpl:system`, which holds `tpl:keeper`.

`tpl:user` does not include the right to create a `dms:Document`. A user needs that right
from elsewhere, in the room where the document goes.

### Why the carrier reads every type

A job is linked to the objects it concerns (`subjects`). The document is linked to the
same objects (`dms:Document.concerns`). The carrier writes these links, and writing a link
needs read access to the linked object. The objects can be of any type in any room. So
`tpl:keeper` reads every type in every room.

This right is not passed on to callers. The operations first check, in the caller's
identity, that the caller can read each object. The data are read in the caller's identity
too. The carrier only writes what the caller was allowed to see.

## Filters and aspects

Named filters:

| Filter | Type | Condition |
|---|---|---|
| `@tpl:openJobs` | `tpl:Job` | `state = 'open'` |
| `@tpl:failedJobs` | `tpl:Job` | `state = 'failed'` |
| `@tpl:activeTemplates` | `tpl:Template` | `status = 'active'` |

`@tpl:openJobs` is the drone's work list.

Aspects:

- `templates`: templates grouped by `kind`, then `status`. A template shows its file, the
  texts as `sample.json` and `description.md`, its assets as a folder and its jobs as a
  tab.
- `runs`: the runs. A run shows `filter`, `requestedAt`, `total`, the name of its template
  and the numbers of its jobs that are done, failed and open, counted from the jobs. Its
  jobs are a tab.
- `jobs`: jobs grouped by `state`. A job shows its attributes, the texts as `data.json`
  and `error.txt`, and its subjects as a tab.

## The data of a document

The attribute `dataRule` of the template says how the data are read. It is JSON.

### Default: the object's attributes

An absent or blank `dataRule`, or `{}`, gives the attributes of the object:

- the attributes of all parts the caller can read, merged into one JSON object;
- if two parts have an attribute of the same name, the first part wins;
- plus `id`, the object's id.

### `follow`: objects at reference ends

```json
{"follow": {"customer": "customer", "items": "items[]"}}
```

Each entry reads the objects at a reference end and puts them under the key. Each of
these objects is read like the main object: merged attributes plus `id`.

- `"end"` gives the first object at the end, or `null` if there is none.
- `"end[]"` gives a list of all objects at the end.

Objects the caller cannot read are left out. An end with more than 100 objects is refused
with `tpl.too_many_objects`; use an operation for long lists.

Example from the tests. The invoice `I` has the parts `sales:Invoice` (`number` `R-1`,
`total` `1447.04`) and `base:Thing` (`number` `ignored`, `note` `x`). It references one
customer and three lines; the caller cannot read the third line. The rule above gives:

```json
{
  "id": "I",
  "number": "R-1",
  "total": 1447.04,
  "note": "x",
  "customer": { "id": "C", "name": "Beispiel AG" },
  "items": [ { "id": "L1", "text": "A" }, { "id": "L2", "text": "B" } ]
}
```

### `op`: an operation computes the data

```json
{"op": "sales:invoiceData", "params": {"invoice": "$id", "all": "$ids"}}
```

The operation of another module is called in the caller's identity. `op` must have the
form `ns:operation`. `params` is optional and must be a JSON object. In the parameters, at
any depth:

- the string `"$id"` is replaced by the id of the first object (or `null` without objects);
- the string `"$ids"` is replaced by the list of all object ids of the job.

For the job about `I`, the call above is `sales:invoiceData` with
`{"invoice": "I", "all": ["I"]}`. The answer must be a JSON object; it becomes the data.

A rule with `op` does not use `follow`. A rule without `op` accepts no key other than
`follow`.

### Several objects

A job can concern several objects. Without `op`, the data are then
`{"items": [...]}` with one entry per object, each read as described above. Without any
object the data are `{}`.

### Rights, storage and hash

- The data are read with the rights of the person asking, at the time of the request.
  What that person cannot read is not in the data.
- The data are stored with the job as the text `tpl:data`. The drone renders from this
  text. It does not read the objects again.
- The text is the JSON with object keys in sorted order and no extra white space. Equal
  data give equal text.
- `dataHash` is `sha256:` followed by the hex SHA-256 of this text. The same data give the
  same hash on any day.
- A data text larger than 4 MiB is refused with `tpl.data_too_large`.

### The title pattern

`titlePattern` gives the title of the job and of the document. `{name}` is replaced by the
top-level field `name` of the data:

- a string or a number is inserted;
- a missing field or any other value gives nothing;
- a `{` without a closing `}` stays as it is.

Runs of white space become one space, and the title is cut to 200 characters. A template
without `titlePattern` uses its `name`.

| Pattern | Data | Title |
|---|---|---|
| `Rechnung {number}` | `{"number": "R-1"}` | `Rechnung R-1` |
| `{n}. Mahnung {missing} {o}` | `{"n": 3, "o": {}}` | `3. Mahnung` |
| `offen {` | any | `offen {` |

## Operations for people

Operations are called as `tpl:request` and `tpl:startRun`. Both run these checks in the
caller's identity before anything is written:

1. The template can be read and is a `tpl:Template`. Otherwise `tpl.not_found`.
2. The template has the status `active`. A template in another status can be used only by
   someone who may write it. Otherwise `tpl.template_inactive`.
3. The template has content. Otherwise `tpl.no_content`.
4. The `dataRule` is valid. Otherwise `tpl.bad_data_rule`.
5. Every object can be read. Otherwise `tpl.not_found`.
6. The caller may create a `dms:Document` in the room of the first object. Otherwise
   `tpl.no_target_rights`.

Check 6 exists because of where the document goes. The document is filed in the room of
the first object. It holds data read with the caller's rights, and everyone who reads that
room can see it. So only someone who could file a document there may ask for one. A
request without objects targets the module room `tpl`, with the same check.

### `request`

Opens one job for one document.

| Parameter | Type | Meaning |
|---|---|---|
| `template` | string, required | Id of the template |
| `object` | string, optional | Id of the object the document is about |
| `objects` | list of strings, optional | Ids of several objects, at most 50; duplicates are dropped |
| `title` | string, optional | Title instead of the one from `titlePattern`, cut to 200 characters |

`object`, if given and not already in `objects`, is put first. The first object decides
the target room.

Request and answer:

```json
{ "template": "T", "object": "I" }
```

```json
{ "job": "J", "title": "Rechnung R-1", "dataHash": "sha256:…" }
```

`title` is `null` if the job has no title.

The job is created in the room `tpl` with `state` `open`, `attempts` `0`, the template's
current version, the data text and the target room. It is linked to the template, the
caller (`requestedBy`) and the objects (`subjects`).

Errors: `tpl.bad_params`, `tpl.not_found`, `tpl.template_inactive`, `tpl.no_content`,
`tpl.bad_data_rule`, `tpl.too_many_objects`, `tpl.no_target_rights`, `tpl.data_too_large`,
`tpl.no_module_room`. An error of the data operation is passed on.

### `startRun`

Opens one job per object of a query, grouped in a run. Each job concerns one object.

| Parameter | Type | Meaning |
|---|---|---|
| `template` | string, required | Id of the template |
| `type` | string, required | Type of the objects, for example `sales:Invoice` |
| `filter` | string | Name of a filter, `ns:name` with or without a leading `@` |
| `where` | string | A filter expression |
| `limit` | integer 1 to 50, optional | Objects per call; default 50 |
| `after` | string, optional | Continue after this object id |
| `run` | string, optional | Id of a run to continue |

Exactly one of `filter` and `where` must be given.

The query runs in the caller's identity, so the run covers only objects the caller may
read. For each object of the page, the operation checks the target room, reads the data
and prepares a job. An object for which this fails is not an error of the call. It is
listed in `skipped` with the error id, and no job is opened for it.

Request and answer (from the tests: the caller may not file documents in the room of
`I2`):

```json
{ "template": "T", "type": "sales:Invoice", "filter": "sales:overdue" }
```

```json
{
  "run": "RUN",
  "jobs": ["J0"],
  "skipped": [ { "object": "I2", "errorId": "tpl.no_target_rights" } ],
  "next": null
}
```

Paging: one call handles one page of the query. `next` is the query's key for the next
page, or `null` at the end. To continue, call again with the same `template`, `type` and
condition, with `after` set to `next` and `run` set to the run's id. Without `run`, each
call creates a new run.

A run can be continued only by the caller who started it, with the same template and the
same condition. Any other call with `run` answers `tpl.not_found`.

A new run is created in the room `tpl` with the condition in `filter` (a filter name is
stored with a leading `@`) and `total` `0`. Each call adds the number of jobs it opened to
`total`. Skipped objects are not counted.

Errors: `tpl.bad_params` (missing `template` or `type`, both or neither of `filter` and
`where`, `limit` out of range), `tpl.not_found` (template or run), `tpl.template_inactive`,
`tpl.no_content`, `tpl.bad_data_rule` (the rule itself). An error of the query is passed
on.

## The drone job contract

This section is what a drone must implement to render jobs of this module.

The drone's account needs the profile `tpl:renderer`. With it the drone reads jobs,
templates and assets. It writes nothing directly: results and failures go through `store`
and `fail`.

### The loop

1. List the filter `@tpl:openJobs` (type `tpl:Job`).
2. Lock a job. The lock is the kernel's; it keeps two drones from working on the same job.
3. Call `tpl:jobInput` with `{"id": <job>}`.
4. Run the worker named in `worker` with `task` and the inputs. For each input, read the
   content of `object` and pass it under `name`.
5. On success, upload the worker's file to the kernel and call `tpl:store` with the upload
   handle.
6. On an error, call `tpl:fail`.

A drone may repeat any of these calls after a lost answer. `jobInput` answers the same for
the same job. `store` answers the same document for a job already done. A call for a job
that is closed otherwise answers 409 `tpl.job_closed`; the drone then drops the job.

### `jobInput`

Parameters: `id`, the id of the job (required).

```json
{ "id": "J" }
```

Answer:

```json
{
  "worker": "templates",
  "task": {
    "engine": "typst",
    "output": "pdf",
    "data": { "number": "R-1" },
    "locale": "de-DE",
    "today": "2026-11-29",
    "name": "Rechnung R-1",
    "pdfStandard": "a-3b"
  },
  "inputs": [
    { "name": "template", "object": "T" },
    { "name": "fonts/Brand.otf", "object": "A2" },
    { "name": "logo.png", "object": "A1" }
  ]
}
```

- `worker`: always `templates`, the worker in `worker/` of this repository.
- `task`: the worker's task, to be passed on unchanged. See
  [Task](README.md#task) in the README.

  | Field | Source | If absent |
  |---|---|---|
  | `engine` | the template's `engine` | `typst` |
  | `output` | the template's `output` | `pdf` |
  | `data` | the job's text `tpl:data`, parsed | always present; text that is not JSON gives `tpl.broken_job` |
  | `locale` | the template's `locale` | `de-DE` |
  | `today` | the job's `documentDate` | empty string |
  | `name` | the job's `title` | `document` |
  | `pdfStandard` | the template's `pdfStandard` | field left out |

- `inputs`: a list of `{name, object}`. `object` is the id of an object whose content the
  drone reads. The first entry is always `template`: the template itself. The assets
  follow, sorted by name, each under its asset `name`.

The operation runs in the drone's identity, without the carrier. It reads the template as
it is now, not as it was when the job was opened.

Errors:

| Error id | Status | When |
|---|---|---|
| `tpl.bad_params` | 400 | `id` is missing or not a string |
| `tpl.not_found` | 404 | The drone cannot read the object, or it is not a job |
| `tpl.job_closed` | 409 | The job is not `open` |
| `tpl.broken_job` | 400 | The job has no template, or its data are not JSON |
| `tpl.too_many_assets` | 400 | The template has more than 100 assets |
| `tpl.bad_asset` | 400 | An asset is called `template` |

### `store`

Files the worker's result and closes the job.

| Parameter | Type | Meaning |
|---|---|---|
| `id` | string, required | Id of the job |
| `status` | string, required | Must be `done` |
| `upload` | string, required | Handle of a completed upload of the drone with the file |
| `mediaType` | string, required | Media type of the file, for example `application/pdf` |
| `filename` | string, optional | File name; default is the job's title plus an extension |
| `texts` | optional | Accepted and ignored |
| `metrics` | object, optional | Returned in the answer, not stored |
| `toolVersion` | string, optional | Recorded on the job and in `tpl:Generated`; default `templates` |

The default extension is `pdf` for `application/pdf`, `docx` for
`application/vnd.openxmlformats-officedocument.wordprocessingml.document` and `bin` for
any other media type.

Request and answer:

```json
{
  "id": "J",
  "status": "done",
  "upload": "upl_d",
  "mediaType": "application/pdf",
  "toolVersion": "templates@0.1.0",
  "metrics": { "pages": 1 }
}
```

```json
{ "job": "J", "document": "D", "metrics": { "pages": 1 } }
```

What the operation writes, as the carrier `tpl:system`, in one order:

- a `dms:Document` in the job's `targetRoom` (the module room if the job has none), with
  the job's `title` (default `Document`) and `documentDate`;
- the file as the document's content. In the example the file name is `Rechnung R-1.pdf`;
- `tpl:Generated` attached to the document, with the template's version at this moment,
  the job's `dataHash` and `engine` (in the example `typst (templates@0.1.0)`), and linked
  to the template;
- a link `dms:Document.concerns` from the document to each subject of the job;
- on the job: `state` `done`, `toolVersion`, and the link `result` to the document.

The order is valid only if the job still has the version the operation read
(`expectVersions`). Two reports of the same job at the same time cannot both be written.

The drone must be able to read the job. The module does not check the lock; that is left
to the kernel.

Idempotence: for a job that is already `done`, `store` writes nothing and answers the job
and its document. `id` and `status` are still required. `upload` and `mediaType` are not
looked at in that case, and `metrics` are not repeated:

```json
{ "job": "J", "document": "D0" }
```

Errors:

| Error id | Status | When |
|---|---|---|
| `tpl.bad_params` | 400 | `id`, `status`, `upload` or `mediaType` is missing; `status` is not `done` |
| `tpl.not_found` | 404 | The drone cannot read the object, or it is not a job |
| `tpl.job_closed` | 409 | The job is `failed` |
| `tpl.broken_job` | 400 | The job has no template |

An error of the kernel, for example an unknown upload handle, is passed on.

### `fail`

Records a failure.

| Parameter | Type | Meaning |
|---|---|---|
| `id` | string, required | Id of the job |
| `status` | string, required | `failed` or `retry` |
| `errorId` | string, required | The worker's error id |
| `description` | string, required | The worker's description |
| `hint` | string, optional | The worker's hint |

- `failed` closes the job: `state` becomes `failed`.
- `retry` keeps the job `open`, so that it stays in `@tpl:openJobs`. Each call adds one to
  `attempts`. The third attempt closes the job as `failed`.

Use `retry` for errors that may pass, such as an exceeded time budget. Use `failed` for
errors that will come again, such as a template that does not compile.

Request and answer, first attempt:

```json
{ "id": "J", "status": "retry", "errorId": "worker.budget", "description": "too slow" }
```

```json
{ "job": "J", "state": "open", "attempts": 1 }
```

The same call for a job with `attempts` `2` answers `"state": "failed"` and
`"attempts": 3`.

A final failure:

```json
{
  "id": "J",
  "status": "failed",
  "errorId": "template.compile_failed",
  "description": "main.typ:3:1: unknown variable",
  "hint": "fix line 3"
}
```

Every call stores `errorId` on the job and replaces the text `tpl:error` with
`<errorId>: <description>`, followed by the hint on a second line:

```
template.compile_failed: main.typ:3:1: unknown variable
fix line 3
```

Like `store`, the order is valid only if the job still has the version the operation read.

Errors:

| Error id | Status | When |
|---|---|---|
| `tpl.bad_params` | 400 | `id`, `status`, `errorId` or `description` is missing; `status` is neither `failed` nor `retry` |
| `tpl.not_found` | 404 | The drone cannot read the object, or it is not a job |
| `tpl.job_closed` | 409 | The job is `done` or `failed` |

## Errors

An error of the module is a JSON object:

```json
{
  "error_id": "tpl.job_closed",
  "description": "the job is no longer open",
  "params": { "id": "J", "state": "done", "hint": "the job was already reported; nothing to do" },
  "hint": "the job was already reported; nothing to do",
  "status": 409
}
```

`hint` names the next step. `status` is the HTTP status.

| Error id | Status | Meaning |
|---|---|---|
| `tpl.bad_params` | 400 | A parameter is missing or has the wrong type or value; `params.param` names it |
| `tpl.not_found` | 404 | A template, object, job or run does not exist or cannot be read |
| `tpl.no_module_room` | 404 | The room `tpl` is missing in the tenant |
| `tpl.job_closed` | 409 | The job is no longer open |
| `tpl.template_inactive` | 422 | The template is not active and the caller may not write it |
| `tpl.no_content` | 422 | The template has no file |
| `tpl.bad_data_rule` | 422 | `dataRule` is not valid, or the data are not a JSON object |
| `tpl.data_too_large` | 422 | The data text is larger than 4 MiB |
| `tpl.too_many_objects` | 422 | More than 50 objects in `objects`, or more than 100 at a followed end |
| `tpl.no_target_rights` | 400 | The caller may not create a `dms:Document` where the document would go |
| `tpl.too_many_assets` | 400 | The template has more than 100 assets |
| `tpl.bad_asset` | 400 | An asset is called `template` |
| `tpl.broken_job` | 400 | The job lacks its template, or its data are not JSON |
| `tpl.order_result` | 400 | The kernel did not report an object the operation created |
| `tpl.unknown_operation` | 400 | The component was called with an operation it does not have |

## Limits

| Limit | Value | Where |
|---|---|---|
| Objects in `objects` of one `request` | 50 | `MAX_OBJECTS` |
| Jobs opened by one `startRun` call | 50 | `MAX_OBJECTS`; `limit` may lower it |
| Data of one job, as JSON text | 4 MiB | `MAX_DATA_BYTES` |
| Assets of one template | 100 | `jobInput` |
| Objects at one followed reference end | 100 | data rule `follow` |
| Title | 200 characters | `titlePattern` and the parameter `title` |
| Attempts of one job | 3 | `MAX_ATTEMPTS` |

## Building, packing, tests

The operations are a WebAssembly component for the target `wasm32-wasip2`:

```sh
cd ops
cargo build --release --target wasm32-wasip2 -p tpl-ops
# result: target/wasm32-wasip2/release/tpl_ops.wasm
```

The kernel's `pack.mjs` packs the module: the catalog part built from `i3cm/`, the
component, the files in `i3cm/i18n/` and the sources. The module requires `dms`, so the
packer needs the `dms` module repository to resolve `dms:Document`. Pass it with
`--module`:

```sh
node <kernel>/pack.mjs <kernel types dir> . \
  --wasm ops/target/wasm32-wasip2/release/tpl_ops.wasm \
  --version <x.y.z> --out <dir> \
  --module <dms repo>
```

The tests of the operations run natively, without a kernel. They use a fake `Host` that
serves prepared objects and records the orders:

```sh
cd ops
cargo test -p tpl-logic
```

## Known limitations

- No synchronous rendering yet. Every document goes through a drone, including a single
  letter and a preview.
- The template version in `tpl:Generated` is the version at store time. The job records
  the version at request time in `templateVersion`, but the drone reads the current
  template. If the template changes between request and rendering, the document is made
  from the newer file. If it changes between rendering and `store`, the recorded version
  is newer than the file that was rendered.
- `texts` from the drone are ignored. `metrics` are returned to the drone but not stored.
- No tests against a running kernel yet. The tests cover the logic against a fake host.
