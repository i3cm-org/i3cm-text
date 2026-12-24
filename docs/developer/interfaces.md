# Interfaces

The contracts between the parts: the worker interface, the contract for callers, the contract for
drones, the data model of a document, repeated calls with `Idempotency-Key`, and all error ids.

- [The worker interface](#the-worker-interface)
- [The contract for callers](#the-contract-for-callers)
- [The contract for drones](#the-contract-for-drones)
- [The data model](#the-data-model)
- [The template hash](#the-template-hash)
- [Repeating a call: Idempotency-Key](#repeating-a-call-idempotency-key)
- [Error ids](#error-ids)

## The worker interface

All three workers implement the kernel's world `i3cm:worker@0.1.0` (`worker*/wit/worker.wit`, a
copy of the kernel's file):

```
export run: func(task: string, inputs: list<input-ref>) -> result<output, error>
import host: read-input, write-output, log, run-tool, fetch-tool-file
```

### Task

The task is a JSON object. `tpl:renderInput` builds it from the template and the document; a drone
passes it on unchanged. The workers and their task are unchanged against 0.2. All workers take
the same fields:

| Field | Values | Default | From (module) |
|---|---|---|---|
| `engine` | `typst`, `docx`, `odt`, `latex` (each worker accepts its own) | `typst` | template `engine` |
| `output` | `pdf`, `docx`, `odt` | by engine | template `output` |
| `data` | any JSON | `{}` | text `tpl:renderingData` of the document |
| `locale` | locale tag | `de-DE` | template `locale` |
| `today` | `YYYY-MM-DD`, a real date | **required** | `documentDate` of the `dms:Document` |
| `pdfStandard` | depends on the worker | none | template `pdfStandard` |
| `eInvoice` | `factur-x-en16931`, `factur-x-basic`; `templates` with `typst` → `pdf` only | none | template `eInvoice` |
| `name` | base name of the output file | `document` | `title` of the `dms:Document` |

What each worker accepts:

| Worker | `engine` → `output` | `pdfStandard` |
|---|---|---|
| `templates` | `typst` → `pdf`; `docx` → `docx`; `odt` → `odt`; `docx` → `pdf` only with `docx-pdf` | Typst: `a-1b`, `a-2b`, `a-2u`, `a-2a`, `a-3b`, `a-3u`, `a-3a`, `a-4`, `ua-1`; DOCX → PDF: `a-2b` |
| `templates-office` | `docx` or `odt` → `pdf` | `a-1b`, `a-2b`, `a-3b` |
| `templates-latex` | `latex` → `pdf` | `a-2b`, `a-3b` |

Anything else is `worker.bad_task`. The worker has no clock: a task without a valid `today` is
refused, never filled with a default ([0014](../decisions/0014-deterministic-engines.md)).

### Inputs and outputs

- Input `template`: the template file. Required (`worker.bad_input`).
- Every other input is an asset, under the name the template uses.
- Output: one file, `<name>.pdf`, `.docx` or `.odt`. `name` is made plain: characters other than
  letters, digits, `-`, `_`, `.` become `_`, cut to 100 characters, leading dots removed, empty
  becomes `document`.
- Metrics: `bytes`; for Typst also `pages`. `tool-version`, for example
  `templates 0.1.0, typst 0.15.1`, `templates-office <version>, LibreOffice`,
  `templates-latex <version>, pdfLaTeX`.
- Errors carry `error-id`, `description` and `hint`.

The worker `templates` calls no tools and runs anywhere, also in the kernel's preview. The other
two call `run-tool` and run only in a drone; in a preview they answer `worker.needs_tools`. Their
fixed command lines, time limits and file placement are in
[operator/workers-and-drones.md](../operator/workers-and-drones.md).

## The contract for callers

Whoever asks for documents (a person, an agent, another module) uses these operations and nothing
else. Callers do not read `tpl:Rendering`; the document itself they read like any `dms:Document`.
Parameters, answers and errors in full:
[MODULE.md, Operations for people](../../MODULE.md#operations-for-people).

| Operation | Answer | For |
|---|---|---|
| `request {template, object?, objects?, data?, room?, title?, documentDate?, mark?}` | `{document, title, dataHash, state}` | whoever reads the template and may create `dms:Document` and `tpl:Rendering` (`tpl:issuer`) in the target room |
| `startRun {template, type, filter? \| where?, after?, limit?, run?, documentDate?}` | `{run, documents, failed, skipped, next}` | as `request`, one document per object |
| `state {document}` | `{state, attempts?, requestedAt?, errorId?, template?, frozen}` | whoever reads the part `dms:Document` |
| `runState {run, after?}` | `{total, open, failed, done, gone?, next}` | whoever reads the run |
| `retry {document? \| documents?}` | `{retried, refused}` | `tpl:steward` in the document's room |
| `discard {document? \| documents?}` | `{discarded, released, refused}` | `tpl:steward` in the document's room, or whoever asked for the document |

What a caller can rely on:

- **The document exists from the request on.** `document` is the id of a `dms:Document` in the
  target room, with title and date and without content. `request` creates it in the caller's own
  order, with the caller's rights; a module that calls `tpl:request` through `call` inside an
  operation of its own gets all its documents in its operation, all or none. It appears in every list of documents the
  room's readers see. The content comes when a drone has rendered it.
- **`state` of the answer is `open` or `failed`.** A limit of the processing (data over 4 MiB,
  more than 100 objects at a followed reference end) does not refuse the request: the document is
  created in the state `failed`, with `dataHash` `null`, an `errorId` and a task for the role
  `tpl:steward`. Refused are only rights, target and form (the errors of `request`).
- **Progress is asked, not read.** `state` answers `open`, `failed`, `done` (the document carries
  `tpl:Generated`) or `none` (the document was not made from a template), never data or the error
  text. `runState` counts the documents of a run, at most 500 per call; `next` is the position to
  pass as `after`, `null` at the end, and `gone` (documents deleted since) is in the last answer
  only. The caller adds the numbers of the pages up.
- **A failed document ends in one of two ways:** `retry` (same data, the template as it is
  now), or `discard` (the document is deleted; one someone put a file into stays, without the module's
  parts, and is listed in `released`). `retry` and `discard` take at most 50 documents and check
  all of them before they write: `refused` lists `{document, errorId}` for what a check refused; a
  kernel error such as `lock.held` fails the whole call and nothing is written.
- **A document that waits or has failed cannot be frozen** (`tpl.rendering_pending`, 409) and is
  deleted through `discard`: a direct delete needs the right to delete `tpl:Rendering` too, which
  no profile for people gives.
- **Repeats:** `request` and a first `startRun` create anew when repeated; send an
  `Idempotency-Key` (see [below](#repeating-a-call-idempotency-key)).

### The contract for a module that asks

A module that asks for documents marks them with a part type of its own and finds them again by
it ([0031](../decisions/0031-documents-created-with-the-callers-rights.md)). In full:
[MODULE.md, The mark of a requesting module](../../MODULE.md#the-mark-of-a-requesting-module).

- It declares the part type on `dms:Document` (`@requires(Document)`) and gives it with `request`
  as `mark: {type, values?, links?}`. The module `tpl` checks only its form and refuses a type of
  `tpl`, `dms:Document`, `tasks:Task`, a link with a reference of `tpl` (such as
  `tpl:Rendering.requestedBy`) and more than 20 links; the kernel checks the rest in the
  caller's order and its errors come back unchanged.
- `tpl` never touches the mark afterwards. `store` takes `tpl:Rendering` off in the same order
  that sets the content and attaches `tpl:Generated` with `generatedAt`; a document with
  `tpl:Rendering` cannot be frozen. A document that fails for good keeps the mark; ask `tpl:state`.
- Its drone finds finished documents with a named filter of its own module on `dms:Document`,
  for example `channel.exists() and generatedAt.exists()` (`channel` a required attribute of the
  mark), and needs `tpl:generatedReader` where the documents lie; without it the condition is
  never true.
- With `data`, or when it creates the document itself (checked by the hook `checkRendering`), the
  template's data rule does not apply.
- Whoever calls needs `tpl:issuer`, `create` on `dms:Document` and `tpl:user` in the target room,
  also the module's carrier when the operation writes as its carrier. `checkRendering` runs at
  the end of the whole operation in the identity of its caller (a person, say) and accepts as
  requester that caller or the identity that created the document (the module's carrier).
  It then asks the template's rights of that caller only if the caller created the document: a
  module that asks with its carrier on behalf of a person must itself check the person's rights
  on the template and on the target room before it calls.
- A document with the mark is discarded by `tpl:discard` only once the mark is off, or if the
  module's carrier `tpl:system` may delete the mark's type: the caller would need `delete` on
  every type, `tpl:Rendering` included, and no profile but the carrier's may hold that.

## The contract for drones

A drone that renders documents of this module implements this loop and nothing else. Its account
needs the profile `tpl:renderer`: it reads the part `tpl:Rendering` of a document wherever the
document lies (not the document itself), templates and assets, and may create `tpl:Attempt`,
which gives it the lock. It writes nothing directly, never attaches a `tpl:Attempt`, sets no
content itself and does not touch tasks.

1. Lock by the work filter of the worker it runs (type `tpl:Rendering`): `@tpl:openRenderings`
   (`templates`), `@tpl:openOfficeRenderings` (`templates-office`), `@tpl:openLatexRenderings`
   (`templates-latex`). The lock holds the whole document and keeps two drones off it. The id is
   the id of the document.
2. Call `tpl:renderInput` with `{"id": "<document>"}`.
3. Run the worker named in `worker` with `task`. For each entry of `inputs`
   (`{name, object, sha256}`), read the content of `object`, compare it with `sha256` and pass it
   under `name`. The first entry is always `template`; assets follow sorted by name. A checksum
   that differs fails the document under an error id of the drone.
4. On success, upload the file to the kernel and call `tpl:store` with the pickup ticket (`tk_…`)
   of the upload, the media type, and `toolVersion` and `metrics` from the worker, **with an
   `Idempotency-Key`**. The ticket goes into the order unchanged; the module does not read the
   file, so its size is bounded only by the kernel's upload.
5. On a worker error, call `tpl:fail` with the worker's `errorId`, `description` and `hint`,
   **with an `Idempotency-Key`**: `retry` for errors that may pass (a time budget), `failed` for
   errors that will come again (a template that does not compile).

`renderInput {id}` answers `{worker, task, inputs}`, `store` answers `{document, metrics?}`,
`fail` answers `{document, state, attempts}`; `state` is `released` when the document holds a
file from elsewhere (the module took its parts off).

What the drone does with an answer:

| Answer | Meaning | Drone does |
|---|---|---|
| a `tpl.…` error of `renderInput` or `store` other than the next two rows, including `tpl.template_changed`, `tpl.content_present`, `tpl.broken_rendering` (also a worker the template does not give) and `tpl.data_too_large` | the document cannot be made this way | `fail` with `status` `failed` and the answer's `errorId`, `description`, `hint` |
| `tpl.not_found` (404), `tpl.rendering_closed` (409), `tpl.document_frozen` (409) | made, discarded, deleted, failed already or no longer changeable | drop it; no `fail` |
| `tpl.not_a_renderer` (400) | the account lacks `tpl:renderer`, or a `tpl:Attempt` is attached to the document | not a failure of the document: log a configuration error; no `fail` |
| `ticket.invalid` | the pickup ticket expired or was used | upload again, `store` with the new ticket and a **new** `Idempotency-Key`; no `fail` |
| other kernel errors (`lock.held`, `order.retry`, `version.changed`, `object.not_found`, any 5xx) | not a failure of the document | release the lock, try again later; no `fail` |

Repeats after a lost answer:

- `renderInput` answers the same for the same document.
- `store` and `fail` are repeated with the same `Idempotency-Key` and body; the kernel then gives
  the first answer and writes nothing. The module cannot enforce the header.
- Without the header, a second `store` answers `tpl.not_found`: the first one took
  `tpl:Rendering` off, so the drone reads nothing of the document any more. The document is made;
  the drone drops it. A second `fail` without the header counts one more attempt.
- A document can vanish under a drone (`discard`, or a delete by someone who may delete every
  type). The next call answers `tpl.not_found`; nothing is left behind.

```json
{ "id": "D", "status": "failed", "errorId": "tpl.template_changed",
  "description": "the template was changed after the document was requested",
  "hint": "report it with tpl:fail; the role tpl:steward retries it with the template as it is now, or discards it" }
```

Against 0.2: the filters, `renderInput` (was `jobInput`), the id (the document, not a job) and
the answers (`document` instead of `job`) changed; the three worker components did not. A drone
configured for 0.2 finds no work after the upgrade: its filters no longer exist. The order of the
change-over is in [operator/workers-and-drones.md](../operator/workers-and-drones.md).

## The data model

All engines take the data as one JSON value. In the module, the template's `dataRule` (JSON)
decides how the data are read when a document is requested:

| Rule | Data |
|---|---|
| absent, blank or `{}` | the attributes of all readable parts of the object merged (first part wins), plus `id` |
| `{"follow": {"customer": "customer", "items": "items[]"}}` | as above, plus the objects at the named reference ends: `"end"` the first or `null`, `"end[]"` a list; at most 100 per end |
| `{"op": "sales:invoiceData", "params": {"invoice": "$id", "all": "$ids"}}` | the JSON object the operation answers; `$id` and `$ids` are replaced by the first and all object ids |
| several objects without `op` | `{"items": [ … ]}`, one entry per object |
| no object | `{}` |

Rules that hold for every form:

- Data are read in the caller's identity, at the request. Objects the caller cannot read are left
  out without notice ([0011](../decisions/0011-data-read-at-request.md)).
- A data operation must be named `ns:…Data`, belong to another module and be on the tenant's
  allow-list ([0012](../decisions/0012-data-operations-allow-list.md)).
- The data are stored on the document as the text `tpl:renderingData` of `tpl:Rendering`, as
  canonical JSON (sorted keys, no extra white space), with `dataHash` = `sha256:` + hex SHA-256.
  The drone renders from this text and does not read the objects again. `store` ends the text;
  the hash stays in `tpl:Generated`. On a failed document the text stays, so that `retry` can
  repeat without reading anew; only `tpl:steward` and the drone read it.
- Data over 4 MiB, or more than 100 objects at a followed end, do not refuse the request: the
  document is created in the state `failed`, without data and without `dataHash`.
- An e-invoice template needs data in a fixed invoice form (`invoice`, `seller`, `buyer`, `lines`,
  `payment`); the worker computes every amount. The form is in
  [README.md, E-invoices](../../README.md#e-invoices-factur-x--zugferd).

Inside a template the data appear as described in
[template-language.md](template-language.md): `data` in Typst, top-level keys plus `data`,
`today` and `locale` in DOCX, ODT and LaTeX.

The title of the document comes from `titlePattern`: `{field}` or a path of up to three keys
`{a.b.c}`; strings and numbers are inserted, anything else gives nothing; the result is cut to
200 characters. A document always has a title, set at the request: the parameter `title`, else the
result of the pattern, else the template's name, else `Document`; blank counts as missing.

## The template hash

A document waiting for its rendering records `templateHash` in `tpl:Rendering`: `sha256:` + the hex SHA-256 of a text written in a fixed order:

```
tpl-template-v1
file <sha256 of the template file>
engine <value>
output <value>
pdfRoute <value>
pdfStandard <value>
locale <value>
eInvoice <value>            (only when set)
asset "<name>" <sha256>     (one line per asset, sorted by name)
```

Unset attributes count as their defaults. `renderInput` and `store` recompute it and answer
`tpl.template_changed` when it differs. Name, status, `titlePattern`, `dataRule`, `kind`,
`forType` and the texts do not count. Why not the object version:
[0010](../decisions/0010-template-hash.md).

## Repeating a call: Idempotency-Key

The kernel accepts the header `Idempotency-Key` (1 to 255 visible characters, for example a UUID)
on `POST /v1/modules/tpl/ops/{op}`. A repeat with the same key, operation and body returns the
stored answer with `Idempotent-Replay: true` and writes nothing. The same key with another body
is `409 idempotency.conflict`; a repeat while the first still runs is
`409 idempotency.in_progress`. Only successful answers are stored, for a limited time (the
kernel's limits name it; 24 hours in the current kernel).

| Call | A repeat without the header | Header |
|---|---|---|
| `request` | creates a second document | required if the call may be repeated |
| `startRun` without `run` | creates a second run | required if the call may be repeated |
| `startRun` with `run` | answers `tpl.run_cursor` instead of the lost answer | recommended |
| `fail` | counts one more attempt | required |
| `store` | answers `tpl.not_found`: the rendering part is gone | required |
| `renderInput`, `state`, `runState` | answers the same | not needed |
| `retry`, `discard` | lists the document in `refused` (`tpl.rendering_open` or `tpl.not_found`) | not needed |

Make one key per intended call, keep it until there is an answer, and repeat with the same key and
an unchanged body. A new intention (a second failure of the same document, a `store` with a new
ticket) gets a new key.

## Error ids

Every error has a stable id, a description and a `hint` naming the next step. Module errors are
JSON `{"error_id", "description", "params", "hint", "status"}`; kernel errors pass through
unchanged.

### Module (`tpl.…`)

New in version 0.3.0: `tpl.rendering_closed` (replaces `tpl.job_closed`), `tpl.rendering_open`,
`tpl.rendering_pending`, `tpl.marker_type`, `tpl.content_present`, `tpl.document_frozen`, `tpl.foreign_type`, `tpl.no_data` and
`tpl.broken_rendering` (replaces `tpl.broken_job`). Gone: `tpl.job_open`, `tpl.job_closed`,
`tpl.broken_job`, `tpl.result_too_large` and `tpl.no_upload`. `tpl.data_too_large` and
`tpl.too_many_objects` at a followed end no longer refuse a request; they are the `errorId` of a
document created in the failed state.

In version 0.4.0: no new id. `request` no longer answers `tpl.rendering_open`,
`tpl.content_present` or `tpl.document_frozen` (asking again with `document` is gone). The hooks
`guardRendering` and `checkRendering` answer `tpl.not_found`, `tpl.no_target_rights`,
`tpl.content_present`, `tpl.broken_rendering` (with `params.reason` `template`, `worker` or
`requestedBy`: not exactly one requester, or neither the operation's caller nor the document's
creator), `tpl.template_inactive`, `tpl.template_changed`, `tpl.no_data` and
`tpl.data_too_large`; `renderInput` answers `tpl.broken_rendering` for a worker the template does
not give and `tpl.data_too_large`.

| Id | Status | Meaning |
|---|---|---|
| `tpl.bad_params` | 400 | a parameter is missing or wrong; `params.param` names it |
| `tpl.not_found` | 404 | template, object, document or run does not exist or cannot be read; for a drone also: the document carries no `tpl:Rendering` (any more) |
| `tpl.no_module_room` | 404 | the room `tpl`, `tpl/active` or `tpl/requests` is missing |
| `tpl.rendering_closed` | 409 | `renderInput`, `store`, `fail`: the document has failed already |
| `tpl.rendering_open` | 409 | `retry` on a document still waiting |
| `tpl.rendering_pending` | 409 | the hook `guardFreeze`: a document that carries `tpl:Rendering`, waiting or failed, cannot be frozen |
| `tpl.marker_type` | 409 | the hook `guardMarker`: an order that names `tpl:Attempt` or `tpl:Resolve` in a create or attach is refused |
| `tpl.content_present` | 409 | the document has a content already; the module never overwrites one; `guardRendering`: also `tpl:Generated` |
| `tpl.document_frozen` | 409 | the document is frozen and cannot be changed |
| `tpl.foreign_type` | 409 | `discard`: the document carries a type the module's carrier may not delete, and the caller may not delete it either |
| `tpl.template_changed` | 409 | the template changed after the request |
| `tpl.run_cursor` | 409 | `after` is not the run's cursor |
| `tpl.upgrade_object_failed` | 409 | `upgradeStock` could not bring one object over; nothing of the call written; `params.next` passes it over |
| `tpl.upgrade_systemic` | 409 | `upgradeStock`: the same error id (not `lock.held`) hit three objects in one run; the run stops; fix the cause and run again without `next` and without `retryFailed` |
| `tpl.requester_reserved` | 409 | an agent a person invited started a run: the module may not assign `tpl:requester` to it |
| `tpl.upgrade_mark_failed` | 409 | `upgradeStock` could not write the failure mark; `params.next` passes the object over without one |
| `tpl.template_inactive` | 422 | template not active and the caller may not write it |
| `tpl.no_content` | 422 | the template has no file |
| `tpl.bad_data_rule` | 422 | invalid `dataRule`, or the data are not a JSON object |
| `tpl.operation_not_allowed` | 422 | data operation of the template not on the allow-list (also for a `request` with `data`) |
| `tpl.bad_template` | 422 | engine, output, route, standard or e-invoice do not fit |
| `tpl.target_ambiguous` | 422 | the first object lies in several rooms and not exactly one is readable and allows filing; `params.rooms`, `params.count` |
| `tpl.no_data` | 422 | `retry`: the failed document holds no data (it failed at a limit of the request); discard it and ask for a new one. `checkRendering`: a rendering without data |
| `tpl.data_too_large` | 422 | data text over 4 MiB; not a refusal of `request` or `startRun` but the `errorId` of the failed document; a refusal of `checkRendering` and `renderInput` |
| `tpl.too_many_objects` | 422 | more than 50 objects or documents in one call (refused, `params.param` names the parameter); more than 100 at a followed end (the `errorId` of the failed document) |
| `tpl.no_target_rights` | 422 | the caller may not create `dms:Document` and `tpl:Rendering` in the target room; `guardRendering`: the attaching identity may not write the document |
| `tpl.wrong_type` | 422 | an object lacks the template's `forType` |
| `tpl.bad_asset` | 422 | asset unreadable, unnamed, duplicate or called `template` |
| `tpl.too_many_assets` | 422 | more than 100 assets |
| `tpl.not_a_renderer` | 400 | `renderInput`, `store` or `fail` by a caller who may not create `tpl:Attempt` on the document |
| `tpl.broken_rendering` | 400 | the document lacks template, date or data, its data are not JSON, or it names another worker than its template gives; from `checkRendering` with `params.reason` |
| `tpl.order_result` | 400 | the kernel did not report a created object |
| `tpl.unknown_operation` | 400 | the component has no such operation |

### Workers (`worker.…`, `office.…`)

| Id | Meaning |
|---|---|
| `worker.bad_task` | the task is not valid: engine, output, standard, e-invoice or `today` |
| `worker.bad_input` | no input `template` |
| `worker.needs_tools` | the host offers no tools (preview) |
| `office.timeout` | LibreOffice did not finish within 120 s |
| `office.convert_failed` | LibreOffice failed or wrote no PDF; the description carries the last five lines of its error output |
| `office.tool_error` | the host could not run the tool or fetch the file |

### Typst engine (`template.…`)

| Id | Meaning |
|---|---|
| `template.compile_failed` | Typst reported errors (`file:line:column: message`) |
| `template.pdf_failed` | PDF export failed, for example a violated standard |
| `template.too_large` | template over the size limit |
| `template.too_many_pages` | more pages than the limit |
| `template.bad_option` | `today` not a date, unknown standard, or a standard not allowed with an e-invoice or LaTeX |
| `template.attachment` | the template attaches files |
| `template.bad_asset` | reserved or invalid asset name, a non-UTF-8 `.typ` asset, a WebAssembly asset |
| `template.bad_font` | a font asset that is not a font |

### DOCX and ODT engine (`docx.…`, also for ODT)

| Id | Meaning |
|---|---|
| `docx.bad_archive` | not an archive, missing main part, duplicate or unsafe entry, entry type not allowed |
| `docx.external_link` | the template refers to something outside the package |
| `docx.too_large` | an archive or output limit was exceeded |
| `docx.bad_xml` | malformed XML, a DTD, an unknown entity, nesting over 256 |
| `docx.unclosed_tag` | a tag does not close in its paragraph |
| `docx.render_failed` | syntax error, undefined value, filter or `image()` error, fuel exhausted |
| `docx.broken_structure` | a block spans structural boundaries |
| `docx.write_failed` | writing the output failed |
| `docx.pdf_failed` | the built-in DOCX to PDF failed |

### LaTeX engine and worker (`latex.…`)

| Id | Meaning |
|---|---|
| `latex.bad_template` | not UTF-8, no `\documentclass`, or it sets `\DocumentMetadata` |
| `latex.render_failed` | tag syntax, undefined value, filter or `image()` error, fuel |
| `latex.too_large` | template, filled source, carried files or PDF over a limit |
| `latex.bad_asset` | a picture asset named like TeX's own files or with a hidden segment |
| `latex.compile_failed` | pdfLaTeX stopped or wrote no PDF; first TeX error line, at most 200 characters |
| `latex.timeout` | a pass took more than 60 s |
| `latex.pdf_standard` | the PDF lacks the PDF/A mark that was asked for |
| `latex.tool_error` | the host could not run the tool or fetch a file |

### E-invoices (`einvoice.…`)

| Id | Meaning |
|---|---|
| `einvoice.bad_profile` | unknown profile |
| `einvoice.missing` | a required field is missing; the description names it |
| `einvoice.bad_data` | wrong form or a broken EN 16931 rule; the description names the rule |
| `einvoice.amount_mismatch` | an amount in the data differs from the computed one |
| `einvoice.pdf_layout` | the PDF has not the layout the post-processing expects (a renderer fault) |
