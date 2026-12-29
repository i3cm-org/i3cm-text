# Interfaces

The contracts between the parts: the worker interface, the contract for callers, the contract for
drones, the data model of a document, repeated calls with `Idempotency-Key`, and all error ids.

- [The worker interface](#the-worker-interface)
- [The contract for callers](#the-contract-for-callers)
- [The contract for drones](#the-contract-for-drones)
- [The data model](#the-data-model)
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
| `request {template, object?, objects?, data?, room?, title?, documentDate?, mark?}` | `{document, title, dataHash, state}` | whoever reads the series and may create `dms:Document` and `tpl:Rendering` (`tpl:issuer`) in the target room |
| `startRun {template, room, type?, where? \| filter? \| objects?, documentDate?, mark?, run?, after?}` | `{run, total, more, next?}` | as `request`, plus `tpl:runner`, in the target room |
| `cancelRun {run}`, `retryRun {run}` | `{run, cancelled}`, `{run, done}` | the run's requester, or `tpl:steward` there |
| `state {document}` | `{state, edition?, number?, failure?, requestedAt?, template?, frozen}` | whoever reads the part `dms:Document` |
| `runState {run, after?}` | `{stage, total, created, open, failed, done, released, gone?, failure?, missing?, next}` | whoever reads the run |
| `retry {document? \| documents?, edition?}` | `{retried, refused}` | `tpl:steward` in the document's room |
| `discard {document? \| documents?}` | `{discarded, released, refused}` | `tpl:steward` in the document's room, or whoever asked for the document |

What a caller can rely on:

- **A series is found by its `purpose`**, and `request` always takes the **edition in force**. A
  series without one answers `tpl.no_current`; a retired one `tpl.series_retired`; one of 0.4 not
  yet brought over `tpl.not_converted`.
- **The document exists from the request on.** `document` is the id of a `dms:Document` in the
  target room, with title and date and without content, created in the caller's own order. A new
  edition published later never changes it.
- **`state` of the answer is `open` or `rejected`.** A limit of the processing (data over 4 MiB,
  more than 100 objects at a followed reference end) does not refuse the request: the document
  carries `rejectedWith`, `dataHash` is `null`, and the module reports it as failed within a
  minute (schedule `failRejected`). Refused are only rights, target and form.
- **Progress is asked, not read.** `state` answers `open`, `rejected`, `failed`, `done` or `none`,
  with the edition and its number, never data. `runState` counts the documents of a run, at most
  500 per call.
- **Failures are counted by the kernel.** Attempts below the limit are not shown. A failed document
  is resolved in the kernel's failure list (`tpl:admin`); `retry` and `discard` refuse it with
  `tpl.kernel_resolves`. `retry` serves documents the kernel does not hold (rejected from the
  stock), `discard` documents still waiting.
- **A waiting document cannot be frozen** (the kernel's `object.no_freeze`) and is deleted through
  `discard`.
- **Repeats:** `request` and a first `startRun` create anew when repeated; send an
  `Idempotency-Key` (see [below](#repeating-a-call-idempotency-key)). **`startRun` is called only
  with an `Idempotency-Key`**; an automatic caller must send it.

### The contract for a module that asks

A module that asks for documents marks them with a part type of its own and finds them again by
it ([0031](../decisions/0031-documents-created-with-the-callers-rights.md)). In full:
[MODULE.md, The mark of a requesting module](../../MODULE.md#the-mark-of-a-requesting-module).

- It finds its series by `purpose` and asks with `tpl:request`, which names the edition in force.
- It declares the part type on `dms:Document` (`@requires(Document)`) and gives it with `request`
  or `startRun` as `mark: {type, values?, links?}`. The module `tpl` checks only its form and
  refuses a type of `tpl`, `dms:Document`, `tasks:Task`, a link with a reference of `tpl` and more
  than 20 links; the kernel checks the rest and its errors come back unchanged.
- `tpl` never touches the mark afterwards. `store` takes `tpl:Rendering` off in the same order that
  sets the content and attaches `tpl:Generated` with `generatedAt`. A document that fails keeps
  the mark; ask `tpl:state`.
- Its drone finds finished documents with a named filter of its own module on `dms:Document`, for
  example `channel.exists() and generatedAt.exists()`, and needs `tpl:generatedReader` where the
  documents lie.
- **Creating the document itself**: `create` with `dms:Document`, `tpl:Rendering`, the links
  `template`, `edition` and `requestedBy` and the text `tpl:renderingData`, in one order.
  **`edition` must be the edition in force** (`checkRendering`, `tpl.edition_not_current`); no
  `templateHash`. `request` is the simpler way.
- **Batch runs with a mark**: `startRun` with `mark`; the tenant gives the carrier `tpl:system`
  `create` on the mark's type in the target rooms (else `tpl.mark_denied`). Every document of the
  run carries the mark and points to the run (`tpl:Rendering.run`, then `tpl:Generated.run`). The
  module keeps the run's id from the answer. **The run is complete** when it carries
  `tpl:RunReport` with `outcome` `created` (`runState.stage` `created`) and `created` equals
  `total`; `cancelled` and `failed` runs keep the documents made so far.
- Whoever calls needs `tpl:issuer`, `create` on `dms:Document` and `tpl:user` (and for a run
  `tpl:runner`) in the target room, also the module's carrier when the operation writes as its
  carrier.

## The contract for drones

Two kinds of drones work for the module. In full:
[MODULE.md, The drone contract](../../MODULE.md#the-drone-contract).

**Renderers** (one configuration per worker; profile `tpl:renderer`):

| | `templates` | `templates-office` | `templates-latex` |
|---|---|---|---|
| Filter | `@tpl:toRender` | `@tpl:toRenderOffice` | `@tpl:toRenderLatex` |

1. Lock by the filter (type `tpl:Rendering`); the kernel leaves out documents with an open failure
   or in their waiting time.
2. `tpl:renderInput {id}` → `{worker, task, inputs}`; the first input `template` is the edition.
3. Run the worker. On success upload the file and call `tpl:store` with the ticket and an
   `Idempotency-Key`.
4. On an error, roll back, then report to the kernel: `POST /v1/objects/{id}/fail` with
   `{"type": "tpl:Rendering", "message": "<errorId>: <description>", "final", "tool",
   "toolVersion", "log"}`. For an error of `renderInput`, `final` is its `params.final`.

Final error ids of `renderInput`: `tpl.rejected`, `tpl.broken_rendering`, `tpl.template_changed`,
`tpl.no_current`, `tpl.data_too_large`, `tpl.no_data`. Dropped without a report: `tpl.not_found`,
`tpl.rendering_closed`, `tpl.document_frozen`. `tpl.not_a_renderer` is a configuration error.

**The operations drone `templates-run`** (profile `tpl:producer`): filter `@tpl:runPending` on
`tpl:RunPending`; step `tpl:stepRun {id, tx?, portion}` → `{more, tx, progress}`; clean-up
`tpl:failRun {id, tx?, kind, error}` → `{}`; no done operation. An error of `stepRun` with
An error that ends the run for good `stepRun` reports to the kernel itself (final, under the
drone's lock) and answers `{"more": false}`; only when that report fails does it answer the error
with `params.final: true` → `failRun` with `kind: "failed"`, then the kernel's `fail` with `final`;
otherwise `kind: "retry"` and `fail` without `final`. Final ids: `tpl.missing_data`,
`tpl.not_readable`, `tpl.mark_denied`, `tpl.no_target_rights`, `tpl.bad_run`. `tx` is always
empty.

Neither drone account holds a write right. Each locks its work by filter through the right to
create a marker type (`tpl:Attempt` for documents, `tpl:RunAttempt` for runs) and reports failed
attempts to the kernel's `fail` under that lock: one counted attempt per lock and object, a repeat
answers `"counted": false`.

## The data model

All engines take the data as one JSON value. In the module, the edition's `dataRule` (JSON)
decides how the data are read when a document is requested:

| Rule | Data |
|---|---|
| absent, blank or `{}` | the attributes of all readable parts of the object merged (first part wins), plus `id` |
| `{"follow": {"customer": "customer", "items": "items[]"}}` | as above, plus the objects at the named reference ends: `"end"` the first or `null`, `"end[]"` a list; at most 100 per end |
| `{"op": "sales:invoiceData", "params": {"invoice": "$id", "all": "$ids"}}` | the JSON object the operation answers; `$id` and `$ids` are replaced by the first and all object ids |
| several objects without `op` | `{"items": [ … ]}`, one entry per object |
| no object | `{}` |

Rules that hold for every form:

- Data are read in the caller's identity, at the request (for a run, with the operations drone's
  rights when its documents are created). Objects the reader cannot read are left out without
  notice ([0011](../decisions/0011-data-read-at-request.md)).
- A data operation must be named `ns:…Data`, belong to another module and be on the tenant's
  allow-list ([0012](../decisions/0012-data-operations-allow-list.md)).
- The data are stored on the document as the text `tpl:renderingData` of `tpl:Rendering`, as
  canonical JSON (sorted keys, no extra white space), with `dataHash` = `sha256:` + hex SHA-256.
  The drone renders from this text. `store` ends the text; the hash stays in `tpl:Generated`.
- Data over 4 MiB, or more than 100 objects at a followed end, do not refuse the request: the
  document is created with `rejectedWith`, without data and without `dataHash`.
- An e-invoice edition needs data in a fixed invoice form (`invoice`, `seller`, `buyer`, `lines`,
  `payment`); the worker computes every amount. The form is in
  [README.md, E-invoices](../../README.md#e-invoices-factur-x--zugferd).

Inside a template the data appear as described in
[template-language.md](template-language.md): `data` in Typst, top-level keys plus `data`,
`today` and `locale` in DOCX, ODT and LaTeX.

The title of the document comes from the edition's `titlePattern`: `{field}` or a path of up to
three keys `{a.b.c}`; strings and numbers are inserted, anything else gives nothing; the result is
cut to 200 characters. A document always has a title, set at the request: the parameter `title`,
else the result of the pattern, else the series' name, else `Document`.

## Repeating a call: Idempotency-Key

The kernel takes a header `Idempotency-Key` on `POST /v1/modules/tpl/ops/{op}`. A repeat with the
same key, operation and body returns the stored answer and writes nothing; only successful answers
are stored. Required for `request`, a first `startRun` and `store`; recommended for `publish`,
`retry`, `discard` and continuing a selection. The operations drone uses its own key
`op:<id>:<lock>:<portion>` for `stepRun`. See
[MODULE.md, Repeating a call](../../MODULE.md#repeating-a-call).

## Error ids

Every error has a stable id, a description and a `hint` naming the next step. Module errors are
JSON `{"error_id", "description", "params", "hint", "status"}`; kernel errors pass through
unchanged.

### Module (`tpl.…`)

The full table with statuses is in [MODULE.md, Errors](../../MODULE.md#errors). By area:

| Area | Ids |
|---|---|
| Parameters, existence | `tpl.bad_params`, `tpl.not_found`, `tpl.no_module_room`, `tpl.not_requester` |
| Series and editions | `tpl.not_converted`, `tpl.series_retired`, `tpl.no_current`, `tpl.edition_not_current`, `tpl.no_draft`, `tpl.draft_exists`, `tpl.publish_only`, `tpl.edition_frozen`, `tpl.series_published`, `tpl.asset_protected`, `tpl.purpose_taken`, `tpl.check_failed`, `tpl.broken_template`, `tpl.asset_name`, `tpl.bad_asset`, `tpl.too_many_assets`; findings of `check`: `tpl.no_file`, `tpl.bad_sample`, `tpl.placeholders_unchecked` |
| Requests and data | `tpl.wrong_type`, `tpl.no_target_rights`, `tpl.target_ambiguous`, `tpl.too_many_objects`, `tpl.data_too_large`, `tpl.no_data`, `tpl.bad_data_rule`, `tpl.operation_not_allowed` |
| Documents | `tpl.rejected`, `tpl.rendering_closed`, `tpl.rendering_open`, `tpl.kernel_resolves`, `tpl.not_retryable`, `tpl.content_present`, `tpl.document_frozen`, `tpl.foreign_type`, `tpl.marker_type`, `tpl.template_changed`, `tpl.broken_rendering`, `tpl.not_a_renderer` |
| Runs | `tpl.bad_run`, `tpl.run_too_large`, `tpl.run_by_module_only`, `tpl.not_readable`, `tpl.mark_denied`, `tpl.missing_data` |
| Stock | `tpl.upgrade_object_failed`, `tpl.upgrade_mark_failed`, `tpl.upgrade_systemic` |
| Deleting | `tpl.referenced` (live references still point at the object; `references`, `hidden`, never the referencing ids), `tpl.not_deletable` (the kernel's trial would not delete it now; `cause`), and in `refused` of `discard` or `held` of `upgradeStock` also the trial's error ids `lock.held`, `object.frozen`, `blockers.unavailable`, `tpl.blockers_failed` |
| Other | `tpl.order_result`, `tpl.unknown_operation` |

`tpl.render_failed` is the error id of a failure whose message has no id in front. No longer
answered since 0.5: `tpl.template_inactive`, `tpl.rendering_pending` (the kernel's
`object.no_freeze`), `tpl.run_cursor`, `tpl.requester_reserved`, `tpl.no_content`,
`tpl.bad_template`.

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
