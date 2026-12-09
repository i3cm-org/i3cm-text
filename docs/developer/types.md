# Types of the module `tpl`

The types are declared in TypeScript (`i3cm/types/templates.ts`) and compiled into the kernel's
catalog by `typecat`. All are in the namespace `tpl`. Templates, assets and settings live in
the room `tpl` (active templates also in `tpl/active`); jobs and runs in the requester's room
below `tpl/requests`. Display names are in `i3cm/i18n/en.ftl` and `de.ftl`. The full attribute
tables with every rule are in [MODULE.md, Types](../../MODULE.md#types); this page is the
overview a developer needs.

| Type | Content | What it is |
|---|---|---|
| `tpl:Template` | the template file | a document template |
| `tpl:Asset` | the file | a file a template uses; part of its template |
| `tpl:Job` | — | one document to make |
| `tpl:Attempt` | — | exists only for a right of the drone; never attached |
| `tpl:Run` | — | a batch: one job per object of a query |
| `tpl:Settings` | — | the tenant's settings of the module |
| `tpl:Generated` | — | attached to a `dms:Document` made from a template |
| `tpl:UpgradeFailure` | — | a mark of `upgradeStock` for a job or run it could not move |

```mermaid
erDiagram
  Template ||--o{ Asset : "assets / template (partOf)"
  Template ||--o{ Job : "jobs / template"
  Template ||--o{ Run : "runs / template"
  Run |o--o{ Job : "jobs / run"
  Job }o--o{ AnyObject : "subjects / templateJobs"
  Job |o--o| Document : "result / templateJob"
  Document ||--o| Generated : "carries"
  Generated }o--o| Template : "template / generated"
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
| `pdfStandard` | string, optional | must be writable on the job's route; compared exactly, in lower case |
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

## `tpl:Job`

One document to make. Only the module's carrier writes jobs, inside the module's operations.

| Attribute | Notes |
|---|---|
| `state` | `open`, `done`, `failed`; indexed |
| `worker` | `templates`, `templates-office`, `templates-latex`; chosen at the request; indexed |
| `requestedAt`, `documentDate` | the document date is the parameter `documentDate` or the UTC day of the request |
| `templateHash` | the template's state at the request ([0010](../decisions/0010-template-hash.md)) |
| `dataHash` | `sha256:` and the hex SHA-256 of the data text |
| `attempts` | failures reported through `fail` |
| `title`, `targetRoom`, `errorId`, `toolVersion` | optional |

Texts, addressed as `tpl:data` and `tpl:error`: `data` (`application/json`, marked `noGrep`;
cleared when the job ends) and `error` (`text/plain`, the last error).

References: `template`, `subjects` (any objects; other end `templateJobs`), `requestedBy` (a
carrier), `result` (a `dms:Document`), `run`.

## `tpl:Attempt`

A type that exists only for a right. It requires `tpl:Job`, has one optional attribute `note` and
is never attached. The profile `tpl:renderer` may create it, which lets the drone lock open jobs
without the right to write them, and marks the drone: `store` and `fail` accept only a caller who
may create `tpl:Attempt` on the job. A drone must never really attach one: the job could then no
longer be locked, and the module cannot detach it.

## `tpl:Run`

A batch: one job per object of a filter, for serial letters and dunning runs. Attributes
`filter` (the condition), `requestedAt`, `total` (jobs opened) and `cursor` (where the next page
starts, `!complete` after the last page). A run has no state of its own; its progress is the state
of its jobs, and `store` and `fail` never write to it.

## `tpl:Settings`

Kept by the profile `tpl:admin`. One attribute: `dataOperations`, a list of operation names
(`ns:…Data`) that data rules may call. The module reads at most 10 settings objects, without a
condition, and joins their lists.

## `tpl:Generated`

Attached to the `dms:Document` that `store` files. It records what made the document:
`templateHash`, `dataHash`, `engine` (the template's engine with the tool version, for example
`typst (templates@0.1.0)`), and the reference `template`.

## `tpl:UpgradeFailure`

Written by `upgradeStock` in the room `tpl` for a job or run whose move failed, only after a real
failed attempt: `objectId` (indexed), `step` (`jobs` or `runs`) and `cause` (the kernel's error
id). Read by `tpl:admin`; deleted by a run with `retryFailed`. It cannot be frozen.

## Profiles

| Profile | For | Rights in short |
|---|---|---|
| `tpl:user` | people who use templates | read active templates and their assets (room `tpl/active`) |
| `tpl:requester` | assigned only by the module, at the holder's request room | read own jobs and runs; delete own jobs (finished ones only, through the hook `guardJobDelete`) |
| `tpl:author` | people who write templates | everything of `user`; read, write, create, delete templates and assets in every status |
| `tpl:admin` | people who keep the settings | read, write, create, delete `tpl:Settings`; read `tpl:UpgradeFailure`; call `upgradeStock` |
| `tpl:renderer` | drones | read jobs, templates, assets; create `tpl:Attempt` |
| `tpl:keeper` | only the carrier `tpl:system` | write jobs and runs; create and write `dms:Document` and `tpl:Generated` in every room; read every type; place active templates; create request rooms and assign `requester`; move old jobs; write and delete `tpl:UpgradeFailure` |

Since 0.2.0 no right carries a condition; rights come from rooms
([0021](../decisions/0021-rights-through-rooms-without-conditions.md)). The rows and the request rooms are in
[MODULE.md, Rooms and rights](../../MODULE.md#rooms-and-rights).

## Filters and aspects

| Filter | Condition |
|---|---|
| `@tpl:openJobs` | `state = 'open' and worker = 'templates'` |
| `@tpl:openOfficeJobs` | `state = 'open' and worker = 'templates-office'` |
| `@tpl:openLatexJobs` | `state = 'open' and worker = 'templates-latex'` |
| `@tpl:failedJobs` | `state = 'failed'` |
| `@tpl:activeTemplates` | `status = 'active'` |

A job is in exactly one of the three work filters. The aspects `templates`, `runs` and `jobs`
present templates (by kind and status, with file, `sample.json`, `description.md` and an assets
folder), runs (with counts of done, failed and open jobs) and jobs (by state, with `data.json`
and `error.txt`).
