# Types of the module `tpl`

The types are declared in TypeScript (`i3cm/types/templates.ts`) and compiled into the kernel's
catalog by `typecat`. All are in the namespace `tpl`. Templates, assets, the configuration and the
marks of `upgradeStock` live in the room `tpl` (active templates also in `tpl/active`); runs in
the requester's room below `tpl/requests`; documents where they go, in the room of the first
object they concern. Display names are in `i3cm/i18n/en.ftl` and `de.ftl`. The full attribute
tables with every rule are in [MODULE.md, Types](../../MODULE.md#types); this page is the
overview a developer needs.

| Type | Content | What it is |
|---|---|---|
| `tpl:Template` | the template file | a document template |
| `tpl:Asset` | the file | a file a template uses; part of its template |
| `tpl:Rendering` | — | attached to a `dms:Document` still to be made from a template, or failed |
| `tpl:Generated` | — | attached to a `dms:Document` made from a template |
| `tpl:Attempt` | — | exists only for a right of the drone; never attached |
| `tpl:Resolve` | — | exists only for a right of the role `tpl:steward`; never attached |
| `tpl:Run` | — | a batch: one document per object of a query |
| `tpl:Config` | — | the tenant's configuration of the module |
| `tpl:UpgradeFailure` | — | a mark of `upgradeStock` for an object it could not bring over |
| `tpl:Job`, `tpl:Settings` | — | the stock of 0.2; no code creates them, `upgradeStock` takes them apart; removed with 0.4 |

```mermaid
erDiagram
  Template ||--o{ Asset : "assets / template (partOf)"
  Template ||--o{ Run : "runs / template"
  Document ||--o| Rendering : "carries while waiting or failed"
  Document ||--o| Generated : "carries once made"
  Rendering }o--|| Template : "template / renderings"
  Generated }o--o| Template : "template / generated"
  Run |o--o{ Document : "renderedDocuments / templateRun"
  Document }o--o{ AnyObject : "concerns (dms)"
```

## `tpl:Template`

The content is the template file: Typst source, a DOCX or ODT file with tags, or LaTeX source.

| Attribute | Values | Notes |
|---|---|---|
| `name` | string, indexed | |
| `kind` | `letter`, `invoice`, `dunning`, `minutes`, `report`, `other`; indexed | for grouping |
| `engine` | `typst`, `docx`, `odt`, `latex` | default `typst` |
| `output` | `pdf`, `docx`, `odt` | default `pdf` |
| `pdfRoute` | `office`, `worker`; optional | DOCX/ODT to PDF only; default `office` (LibreOffice) |
| `pdfStandard` | string, optional | must be writable on the worker's route; compared exactly, in lower case |
| `eInvoice` | `factur-x-en16931`, `factur-x-basic`; optional | only `typst` → `pdf`; the PDF is PDF/A-3b |
| `locale` | string, optional | default `de-DE` |
| `dataRule` | JSON string, optional | how the data are read; see [interfaces.md](interfaces.md#the-data-model) |
| `forType` | string, optional, indexed | the template is only for objects of this type |
| `titlePattern` | string, optional | title and file name, `{field}` or `{a.b.c}` from the data |
| `purpose` | string, optional, indexed | `<ns>:<purpose>`, set by a module that brings the template |
| `status` | `draft`, `active`, `retired`; indexed | only `active` templates are usable by people who cannot write them |

Texts: `description` (`text/markdown`) and `sample` (`application/json`, example data).

Valid `engine` and `output` pairs, and the worker each pair goes to:

| `engine` | `output` | `pdfRoute` | Worker |
|---|---|---|---|
| `typst` | `pdf` | any | `templates` |
| `docx` | `docx` | any | `templates` |
| `docx` | `pdf` | not set or `office` | `templates-office` |
| `docx` | `pdf` | `worker` | `templates` (only a build with `docx-pdf`) |
| `odt` | `odt` | any | `templates` |
| `odt` | `pdf` | not set or `office` | `templates-office` |
| `odt` | `pdf` | `worker` | refused (`tpl.bad_template`) |
| `latex` | `pdf` | any | `templates-latex` |

## `tpl:Asset`

A file the template uses, under the name the template uses (`logo.png`, `fonts/Brand.otf`,
`parts/header.typ`). The reference `template` is declared `@partOf`: an asset is part of its
template. A template may have at most 100 assets; names must be set, unique among its assets and
not `template`.

## `tpl:Rendering`

A part type on a `dms:Document` (`@requires(Document)`): a document still to be made from a
template, or one whose making failed. `request` creates the document without content and with
this part in one `create` of the caller's own order (the caller needs `create` on it, from
`tpl:issuer`); `startRun` does the same through the module's carrier; `store` takes it off when
it sets the content. After it is created, only the module's carrier writes it. A module that
attaches it in an order of its own is checked by the hooks `guardRendering` and
`checkRendering` ([0031](../decisions/0031-documents-created-with-the-callers-rights.md)). It moves with its document (`@movesWithHost`): filing or a
placement rule of another module needs no right on it
([0023](../decisions/0023-part-type-on-the-document-instead-of-a-job-queue.md)).

| Attribute | Notes |
|---|---|
| `state` | `open`, `failed`; indexed. There is no `done`: a made document carries `tpl:Generated` instead |
| `worker` | `templates`, `templates-office`, `templates-latex`; chosen at the request; indexed |
| `requestedAt` | when it was requested |
| `templateHash` | the template's state at the request ([0010](../decisions/0010-template-hash.md)) |
| `dataHash` | `sha256:` and the hex SHA-256 of the data text; missing when no data are kept (a limit was reached at the request) |
| `attempts` | failures reported through `fail` |
| `errorId` | optional, indexed; the last error |

Texts, addressed as `tpl:renderingData` and `tpl:renderingError`: `renderingData`
(`application/json`, the data read at the request or given by the caller) and `renderingError` (`text/plain`,
`<errorId>: <description>`, the hint on a second line). Both are excluded from `grep` and from the
full-text search: the data can hold personal data, the error fragments of them. The names are not
`data` and `error` because the kernel resolves a text type by its name, and `tpl:Job`, kept until
0.4, declares `tpl:data` and `tpl:error`.

References: `template` (other end `renderings`) and `requestedBy` (a carrier; optional, empty for
a request of 0.2 whose account could not be read).

Not on the part, because the document has it: the title (`dms:Document.title`), the date
(`documentDate`), the target room (the room the document lies in) and the objects concerned
(`dms:Document.concerns`). The lock is the kernel's; there is no attribute for it.

## `tpl:Attempt` and `tpl:Resolve`

Two types that exist only for a right. Both require `tpl:Rendering`, have one optional attribute
`note` and are never attached. The operations ask the kernel whether the caller may create the
type on the document:

- `tpl:Attempt`: the profile `tpl:renderer` may create it. That lets the drone lock documents
  that carry `tpl:Rendering` without the right to write them, and marks the drone: `renderInput`,
  `store` and `fail` accept only such a caller.
- `tpl:Resolve`: the profile `tpl:steward` may create it. `retry` and `discard` accept such a
  caller.

Because both require `tpl:Rendering`, the answer is "no" as soon as the part is taken off. The hook
`guardMarker` (`before` on `create`, which the kernel also runs on attach) refuses to create or
attach either type, for everyone (`tpl.marker_type`); `may` does not ask hooks, so the right
stays. A marker type attached all the same, by a path that runs no hooks, is taken off by every
order of the module that takes `tpl:Rendering` off, and by `retry`
([0025](../decisions/0025-marker-types-for-locking-and-resolving.md)).

## `tpl:Run`

A batch: one document per object of a filter, for serial letters and dunning runs. Attributes
`filter` (the condition), `requestedAt`, `total` (documents created) and `cursor` (where the next
page starts, `!complete` after the last page). References `template`, `requestedBy` and
`renderedDocuments` (to `dms:Document`, other end `templateRun`), linked by `startRun` in the
order that creates the documents. The run keeps no counters besides `total`, and `store` and
`fail` never write to it. Its owner does not read the renderings of documents in other rooms, so
the progress comes from the operation `runState`
([0027](../decisions/0027-a-run-holds-its-documents.md)).

## `tpl:Config`

The configuration of the module in a tenant: one object in the room `tpl`, kept by the profile
`tpl:admin`. It extends `base:ModuleConfig`, so the kernel knows it as the module's configuration
type. One attribute: `dataOperations`, a list of operation names (`ns:…Data`) that data rules may
call. Without the object no data operation is allowed
([0026](../decisions/0026-configuration-type-replaces-settings.md)).

## `tpl:Generated`

Attached to the document by `store`. It records what made the document: `templateHash`,
`dataHash`, `engine` (the template's engine with the tool version, for example
`typst (templates@0.1.0)`), `generatedAt` (optional, indexed: when `store` set the content;
missing on documents made before 0.4), and the reference `template`. It moves with its document
(`@movesWithHost`). Read by the carrier and by `tpl:generatedReader`: a module that asked for
documents finds its finished ones by its mark and `generatedAt.exists()`.

## `tpl:UpgradeFailure`

Written by `upgradeStock` in the room `tpl` for an object it could not bring over, only after a
real failed attempt: `objectId` (indexed), `step` and `cause` (the kernel's error id). The same
object carries a `tasks:Task` for the role `tpl:admin`. Read by `tpl:admin`; deleted, with its
task, by a run with `retryFailed`. It cannot be frozen.

## `tpl:Job` and `tpl:Settings`

The types of 0.2, still declared so that `upgradeStock` can read the stock and take it apart. A
later version removes them once no tenant holds a job (`jobType: "free"` in the report of
`upgradeStock`, [0032](../decisions/0032-job-type-goes-once-no-tenant-holds-a-job.md)). `tpl:Job` was one document to make, with the texts `tpl:data` and `tpl:error`;
`tpl:Settings` held `dataOperations`. Until `upgradeStock` has run, `request` reads the allowed
data operations from `tpl:Config` and from remaining `tpl:Settings` objects.

## Tasks

The module attaches `tasks:Task` (module `tasks`) in two places and nowhere else
([0024](../decisions/0024-tasks-only-for-final-failures.md)):

| Where | `subject` | `role` | Ends by |
|---|---|---|---|
| a document whose rendering failed for good (`state` `failed`) | `<template name>: <errorId>` | `tpl:steward` | `retry` (task taken off, or left as it is where other tasks link to it), `discard` (document deleted, or task taken off) |
| a mark of `upgradeStock` | `upgradeStock: <step> – <cause>` | `tpl:admin` | `upgradeStock` with `retryFailed` (mark deleted) |

The subject never holds the document's title or the worker's description: whoever reads tasks
reads the subject, also on documents they may not read. A failure that may still be retried is no
task. A task someone else attached to the document stays untouched, and the module then attaches
none of its own.

## Profiles

| Profile | For | Rights in short |
|---|---|---|
| `tpl:user` | people who use templates | read active templates and their assets (room `tpl/active`) |
| `tpl:issuer` | people and accounts who ask for documents | create `tpl:Rendering`, without a fixed room: where the profile is assigned; nothing to read |
| `tpl:generatedReader` | the drone of a module that looks for its finished documents | read `tpl:Generated`, without a fixed room: where the profile is assigned |
| `tpl:requester` | assigned only by the module, at the holder's request room | read own runs (and jobs of 0.2 until they are brought over) |
| `tpl:author` | people who write templates | everything of `user`; read, write, create, delete templates and assets in every status |
| `tpl:admin` | people who keep the configuration | read, write, create, delete `tpl:Config`; read `tpl:Settings`, `tpl:UpgradeFailure` and the tasks on the marks, in the room `tpl`; call `upgradeStock` |
| `tpl:steward` | people responsible for the making of documents | read `tpl:Rendering` and `tasks:Task` and create `tpl:Resolve`, without a fixed room: where the profile is assigned; read templates and assets in `tpl` |
| `tpl:renderer` | drones | read `tpl:Rendering` in every room, templates and assets; create `tpl:Attempt` |
| `tpl:keeper` | only the carrier `tpl:system` | read every type; create, write and delete documents (those of runs; the caller creates its own), `tpl:Rendering`, `tpl:Generated`, tasks; runs; request rooms and `requester`; the configuration; the stock of earlier versions |

To ask for a document a caller needs, in the target room, `create` on `dms:Document` (from `dms`),
`tpl:issuer` and read access to the template (`tpl:user`). Asking and finding finished documents
are separate rights ([0030](../decisions/0030-requesting-separate-from-reading-generated.md)).

`tpl:steward` is assigned per room: at each room where documents are made, so that its holder
sees and ends only the failed documents of those rooms. An assignment at a room makes every right
of the profile act at that room, so the row for templates does not reach the room `tpl` that way;
to read the templates the profile is assigned once more at the root with the profile's own rooms
(`profileRooms`), where the rows without a room act nowhere. See
[MODULE.md, Assigning `tpl:steward`](../../MODULE.md#assigning-tplsteward).

People without `tpl:steward` do not read `tpl:Rendering`, also not on their own documents: a
right in every room would show the data of every waiting document. They ask `state` and
`runState`.

No right carries a condition; rights come from rooms
([0021](../decisions/0021-rights-through-rooms-without-conditions.md)). The rows and the request rooms are in
[MODULE.md, Rooms and rights](../../MODULE.md#rooms-and-rights).

## Filters and aspects

| Filter | Type | Condition |
|---|---|---|
| `@tpl:openRenderings` | `tpl:Rendering` | `state = 'open' and worker = 'templates' and _frozen = false` |
| `@tpl:openOfficeRenderings` | `tpl:Rendering` | `state = 'open' and worker = 'templates-office' and _frozen = false` |
| `@tpl:openLatexRenderings` | `tpl:Rendering` | `state = 'open' and worker = 'templates-latex' and _frozen = false` |
| `@tpl:failedRenderings` | `tpl:Rendering` | `state = 'failed'` |
| `@tpl:activeTemplates` | `tpl:Template` | `status = 'active'` |

An open document is in exactly one of the three work filters; a frozen one in none.
`@tpl:failedRenderings` lists failed documents; a steward sees only those of its rooms. The
aspects `templates`, `runs` and `renderings` present templates (by kind and status, with file,
`sample.json`, `description.md`, an assets folder and a tab `renderings`), runs (with `filter`,
`requestedAt`, `total`, the template's name and a tab `documents`; no counters, see `runState`)
and documents waiting or failed (by state, then error, with `data.json` and `error.txt`).

Pages, display types for tasks and a work view for failed documents are not part of this version.
