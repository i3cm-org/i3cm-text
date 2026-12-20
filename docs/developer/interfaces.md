# Interfaces

The contracts between the parts: the worker interface, the drone job contract, the data model of
a document, repeated calls with `Idempotency-Key`, and all error ids.

- [The worker interface](#the-worker-interface)
- [The drone job contract](#the-drone-job-contract)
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

The task is a JSON object. `tpl:jobInput` builds it from the template and the job; a drone passes
it on unchanged. All workers take the same fields:

| Field | Values | Default | From (module) |
|---|---|---|---|
| `engine` | `typst`, `docx`, `odt`, `latex` (each worker accepts its own) | `typst` | template `engine` |
| `output` | `pdf`, `docx`, `odt` | by engine | template `output` |
| `data` | any JSON | `{}` | job text `tpl:data` |
| `locale` | locale tag | `de-DE` | template `locale` |
| `today` | `YYYY-MM-DD`, a real date | **required** | job `documentDate` |
| `pdfStandard` | depends on the worker | none | template `pdfStandard` |
| `eInvoice` | `factur-x-en16931`, `factur-x-basic`; `templates` with `typst` → `pdf` only | none | template `eInvoice` |
| `name` | base name of the output file | `document` | job `title` |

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

## The drone job contract

A drone that renders jobs of this module implements this loop. Its account needs the profile
`tpl:renderer`.

1. List the work filter of the worker it runs (type `tpl:Job`): `@tpl:openJobs` (`templates`),
   `@tpl:openOfficeJobs` (`templates-office`), `@tpl:openLatexJobs` (`templates-latex`).
2. Lock a job with the kernel's lease. The lease keeps two drones off the same job.
3. Call `tpl:jobInput` with `{"id": "<job>"}`.
4. Run the worker named in `worker` with `task`. For each entry of `inputs`
   (`{name, object, sha256}`), read the content of `object`, compare it with `sha256` and pass it
   under `name`. The first entry is always `template`; assets follow sorted by name. A checksum
   that differs fails the job under an error id of the drone.
5. On success, upload the file to the kernel and call `tpl:store` with the ticket (`tk_…`) of the
   upload, the media type, and `toolVersion` and `metrics` from the worker.
6. On a worker error, call `tpl:fail` with the worker's `errorId`, `description` and `hint`:
   `retry` for errors that may pass (a time budget), `failed` for errors that will come again (a
   template that does not compile).

Which answers are failures of the job:

| Answer | Meaning | Drone does |
|---|---|---|
| any `tpl.…` error of `jobInput` or `store`, including `tpl.template_changed` and `tpl.result_too_large` | the job cannot succeed | `fail` with `status` `failed` and the answer's `errorId`, `description`, `hint` |
| `tpl.job_closed` (409) | the job was closed already | drop the job |
| kernel errors (`lock.held`, `order.retry`, `version.changed`, any 5xx) | not a failure of the job | release the lease, try again later; no `fail` |

`jobInput` answers the same for the same job; `store` answers the document filed before for a job
already done. `fail` counts every call, so it must carry an `Idempotency-Key`.

```json
{ "id": "J", "status": "failed", "errorId": "tpl.template_changed",
  "description": "the template was changed after the document was requested",
  "hint": "report the job as failed; request the document again" }
```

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
- The data are stored with the job as canonical JSON (sorted keys, no extra white space), at most
  4 MiB, with `dataHash` = `sha256:` + hex SHA-256. The drone renders from this text and does not
  read the objects again. The text is cleared when the job ends; the hash stays on the job and on
  `tpl:Generated`.
- An e-invoice template needs data in a fixed invoice form (`invoice`, `seller`, `buyer`, `lines`,
  `payment`); the worker computes every amount. The form is in
  [README.md, E-invoices](../../README.md#e-invoices-factur-x--zugferd).

Inside a template the data appear as described in
[template-language.md](template-language.md): `data` in Typst, top-level keys plus `data`,
`today` and `locale` in DOCX, ODT and LaTeX.

The title of a job and document comes from `titlePattern`: `{field}` or a path of up to three keys
`{a.b.c}`; strings and numbers are inserted, anything else gives nothing; the result is cut to
200 characters.

## The template hash

A job records `templateHash`: `sha256:` + the hex SHA-256 of a text written in a fixed order:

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

Unset attributes count as their defaults. `jobInput` and `store` recompute it and answer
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
| `request` | opens a second job | required if the call may be repeated |
| `startRun` without `run` | creates a second run | required if the call may be repeated |
| `startRun` with `run` | answers `tpl.run_cursor` instead of the lost answer | recommended |
| `fail` | counts one more attempt | required |
| `store` | answers the document filed before | recommended |
| `jobInput` | answers the same | not needed |

Make one key per intended call, keep it until there is an answer, and repeat with the same key and
an unchanged body. A new intention (a second failure of the same job) gets a new key.

## Error ids

Every error has a stable id, a description and a `hint` naming the next step. Module errors are
JSON `{"error_id", "description", "params", "hint", "status"}`; kernel errors pass through
unchanged.

### Module (`tpl.…`)

`tpl.job_open`, `tpl.target_ambiguous`, `tpl.requester_reserved`, `tpl.upgrade_object_failed`,
`tpl.upgrade_mark_failed`, `tpl.upgrade_systemic`
and the rooms `tpl/active` and `tpl/requests` are new in version 0.2.0.

| Id | Status | Meaning |
|---|---|---|
| `tpl.bad_params` | 400 | a parameter is missing or wrong; `params.param` names it |
| `tpl.not_found` | 404 | template, object, job or run does not exist or cannot be read |
| `tpl.no_module_room` | 404 | the room `tpl`, `tpl/active` or `tpl/requests` is missing |
| `tpl.job_closed` | 409 | the job is no longer open |
| `tpl.template_changed` | 409 | the template changed after the request |
| `tpl.run_cursor` | 409 | `after` is not the run's cursor |
| `tpl.job_open` | 409 | a job that is not `done` or `failed` was to be deleted |
| `tpl.upgrade_object_failed` | 409 | `upgradeStock` could not move one object; nothing of the call written; `params.next` passes it over |
| `tpl.upgrade_systemic` | 409 | `upgradeStock`: the same error id (not `lock.held`) hit three objects in one run; the run stops; fix the cause and run again without `next` and without `retryFailed` |
| `tpl.requester_reserved` | 409 | an agent a person invited asked for a document: the module may not assign `tpl:requester` to it |
| `tpl.upgrade_mark_failed` | 409 | `upgradeStock` could not write the failure mark; `params.next` passes the object over without one |
| `tpl.template_inactive` | 422 | template not active and the caller may not write it |
| `tpl.no_content` | 422 | the template has no file |
| `tpl.bad_data_rule` | 422 | invalid `dataRule`, or the data are not a JSON object |
| `tpl.operation_not_allowed` | 422 | data operation not on the allow-list |
| `tpl.bad_template` | 422 | engine, output, route, standard or e-invoice do not fit |
| `tpl.target_ambiguous` | 422 | the first object lies in several rooms and not exactly one is readable and allows filing; `params.rooms`, `params.count` |
| `tpl.result_too_large` | 422 | result over 16 MiB |
| `tpl.data_too_large` | 422 | data text over 4 MiB |
| `tpl.too_many_objects` | 422 | more than 50 objects, or more than 100 at a followed end |
| `tpl.no_target_rights` | 422 | the caller may not create a document in the target room |
| `tpl.wrong_type` | 422 | an object lacks the template's `forType` |
| `tpl.bad_asset` | 422 | asset unreadable, unnamed, duplicate or called `template` |
| `tpl.too_many_assets` | 422 | more than 100 assets |
| `tpl.not_a_renderer` | 400 | `store` or `fail` by a caller who may not create `tpl:Attempt` |
| `tpl.broken_job` | 400 | the job lacks template or date, or its data are not JSON |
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
