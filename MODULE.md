# The i3cm module `tpl`

The module `tpl` brings document templates into an i3cm tenant. A template is an object.
A document is asked for with an operation. It exists as a `dms:Document` from that moment
on, at first without content; a drone renders it and the module sets the file as its content.

This file describes the module as the code in `i3cm/` and `ops/` implements it. The
rendering itself is described in [README.md](README.md).

> **This file describes 0.4.0-alpha.1, for kernel 0.12.7 or later and the modules `base`, `dms`
> and `tasks`.** Since 0.3 there is no job queue: the document is created when it is requested
> and carries the part type `tpl:Rendering` until it is made. Since 0.4 the caller creates it with
> its own rights, which needs the new profile `tpl:issuer`: **after the update nobody can ask for a
> document until the tenant administrator assigns it** (see
> [Upgrading from 0.3.0-alpha](#upgrading-from-030-alpha)). The stock of 0.2.x is brought over
> with the operation `upgradeStock` (see [Upgrading from 0.2.x](#upgrading-from-02x)).

Contents:

- [How a document is made](#how-a-document-is-made)
- [Layout](#layout)
- [Types](#types)
- [The states of a document](#the-states-of-a-document)
- [Rooms and rights](#rooms-and-rights)
- [Profiles and the carrier](#profiles-and-the-carrier)
- [Tasks](#tasks)
- [Hooks](#hooks)
- [Upgrading from 0.3.0-alpha](#upgrading-from-030-alpha)
- [Upgrading from 0.2.x](#upgrading-from-02x)
- [Upgrading from 0.1.x](#upgrading-from-01x)
- [`upgradeStock`](#upgradestock)
- [Filters and aspects](#filters-and-aspects)
- [Pages](#pages)
- [The data of a document](#the-data-of-a-document)
- [Operations for people](#operations-for-people)
- [The mark of a requesting module](#the-mark-of-a-requesting-module)
- [Base templates of other modules](#base-templates-of-other-modules)
- [The drone contract](#the-drone-contract)
- [Errors](#errors)
- [Limits](#limits)
- [Building, packing, tests](#building-packing-tests)
- [Known limitations](#known-limitations)

## How a document is made

1. An author saves a template as a `tpl:Template`. The template file is the object's
   content. Files the template uses (logo, fonts, includes) are `tpl:Asset` objects.
2. Someone calls `tpl:request` with the template and the objects the document is about.
   The operation reads the data with the caller's rights (or takes the data the caller gives)
   and the caller's own order creates the `dms:Document` at once, in the room where it goes,
   without content. The document carries the part type `tpl:Rendering`: the data, a hash of the
   template's state and the name of the worker that will render it. A module that asks can
   attach a part type of its own in the same order (its mark, see
   [The mark of a requesting module](#the-mark-of-a-requesting-module)).
3. A drone takes open renderings by lock: from the filter `@tpl:openRenderings` if it runs
   the worker `templates`, from `@tpl:openOfficeRenderings` if it runs the worker
   `templates-office`, from `@tpl:openLatexRenderings` if it runs the worker
   `templates-latex`. The lock holds the document. The drone asks `tpl:renderInput` for the
   worker's task and inputs and runs the worker.
4. The drone hands the file to `tpl:store`. The operation sets it as the document's
   content, takes `tpl:Rendering` off and attaches `tpl:Generated` with `generatedAt`, in one
   order. A worker error goes to `tpl:fail` instead.
5. A document that fails for good stays, without content, in the state `failed`, and gets a
   `tasks:Task` for the role `tpl:steward`. The steward ends it with `tpl:retry` or
   `tpl:discard`; whoever needs the document then asks for a new one.

`tpl:startRun` does step 2 for many objects at once, through the module's carrier: one document
per object, held by a `tpl:Run`. `tpl:state` and `tpl:runState` tell how far a document or a run is.

There is no queue next to the documents: what waits is the document itself. The module does
not render. Every document goes through a drone.

## Layout

| Path | Content |
|---|---|
| `i3cm/module.ts` | Module name and version, required modules, rooms, placement rule, profiles, carrier, operations, hooks, filters |
| `i3cm/types/templates.ts` | The types |
| `i3cm/aspects/templates.ts` | The aspects `templates`, `runs` and `renderings` |
| `i3cm/i18n/de.ftl`, `i3cm/i18n/en.ftl` | Names, labels and the texts of the pages |
| `i3cm/ui/` | The browser code: page and node templates (`tpl.html`) and the components of the pages, one class per file; `tpl.ts` defines the tags |
| `ops/logic/` | Crate `tpl-logic`: the operations, written against a small `Host` trait |
| `ops/component/` | Crate `tpl-ops`: the WebAssembly component that connects `tpl-logic` to the kernel |
| `ops/wit/module.wit` | The kernel's interface for module code (world `module`, `i3cm:module@0.11.0`), a copy from the kernel |
| `test/` | Node tests: the declaration of pages and the template file (`module.test.mjs`), the components (`ui/`) |

The module is called `tpl`, version `0.4.0-alpha.1`, for kernel 0.12.7 or later (`minKernel`). It
requires the modules `base`, `dms` and `tasks`. It has three rooms: `tpl`, `tpl/active` and
`tpl/requests` (see [Rooms and rights](#rooms-and-rights)), and three pages in the browser frame
(see [Pages](#pages)).

The three workers are in `worker/` (`templates`), `worker-office/` (`templates-office`)
and `worker-latex/` (`templates-latex`). They are described in [README.md](README.md). They are
unchanged against 0.2: only what a drone does around them changed (see
[The drone contract](#the-drone-contract)).

## Types

All types are in the namespace `tpl`.

### `tpl:Template`

A document template. The object has content: the template file. That is a Typst source
(`engine` `typst`), a Word document with tags (`engine` `docx`), an OpenDocument text
with tags (`engine` `odt`) or a LaTeX source with tags (`engine` `latex`).

| Attribute | Type | Meaning |
|---|---|---|
| `name` | string, indexed | Name of the template |
| `kind` | `letter`, `invoice`, `dunning`, `minutes`, `report`, `other`; indexed | Kind of document |
| `engine` | `typst`, `docx`, `odt`, `latex` | The engine that fills the template. All formats are offered alike |
| `output` | `pdf`, `docx`, `odt` | Format of the result |
| `pdfRoute` | `office`, `worker`; optional | Only for `output` `pdf` from `docx` or `odt`: `office` (the default) converts with LibreOffice in the worker `templates-office`; `worker` uses the built-in converter of the worker `templates`, which exists for `docx` only and only in a worker build with the feature `docx-pdf` |
| `eInvoice` | `factur-x-en16931`, `factur-x-basic`; optional | Embeds an electronic invoice (EN 16931, CII) in the PDF as Factur-X / ZUGFeRD, in this profile. Only with `engine` `typst` and `output` `pdf`; the PDF is PDF/A-3b. See [E-invoices](#e-invoices) |
| `pdfStandard` | string, optional | PDF standard, passed to the worker as it is. It must be one the template's worker can write, see the checks of `request` |
| `locale` | string, optional | Locale for numbers, money and dates |
| `dataRule` | string, optional | JSON: how the data are read, see [The data of a document](#the-data-of-a-document) |
| `forType` | string, optional, indexed | The template is made for objects of this type; `request` and `startRun` refuse others. Empty means any type |
| `titlePattern` | string, optional | Title and file name of generated documents; `{field}` or `{a.b.c}` takes a value from the data, see [The title pattern](#the-title-pattern) |
| `purpose` | string, optional, indexed | What the template is for, set by the module that brings it, for example `accounting:invoice`. One template per purpose and room by convention; the kernel does not enforce it. See [Base templates of other modules](#base-templates-of-other-modules) |
| `status` | `draft`, `active`, `retired`; indexed | A template that is not `active` can be used only by someone who may write it |

Texts:

- `description` (`text/markdown`): a description for people.
- `sample` (`application/json`): example data, for previews and checks.

Reference ends on a template: `assets`, `renderings`, `runs`, `generated` (and `jobs`, for the
jobs of 0.2 until `upgradeStock` has taken them apart).

Possible combinations of `engine` and `output` are `typst` with `pdf`, `latex` with `pdf`,
`docx` with `docx` or `pdf`, and `odt` with `odt` or `pdf`. ODT to PDF goes only through LibreOffice: `odt`
with `pdf` and `pdfRoute` `worker` is not possible. `request` and `startRun` refuse
anything else with `tpl.bad_template`.

### `tpl:Asset`

A file a template uses. The object has content: the file.

| Attribute | Type | Meaning |
|---|---|---|
| `name` | string, indexed | The name the template uses for the file, for example `logo.png` or `fonts/Brand.otf` |

Reference: `template` to one `tpl:Template` (other end `assets`). An asset is part of its
template.

### `tpl:Rendering`

A document still to be made from a template. It is a part type on a `dms:Document`
(it requires `dms:Document`): `request` creates the document without content and with this
part in an order of the caller, with the caller's own rights; `startRun` creates the documents of
a run through the module's carrier; `store` takes the part off. A module can also attach it in an
order of its own: the hooks `guardRendering` and `checkRendering` hold such a document to the
same rules (see [Hooks](#hooks)). There is no state `done`: a document is made when
the part is gone and `tpl:Generated` is attached.

| Attribute | Type | Meaning |
|---|---|---|
| `state` | `open`, `failed`; indexed | `open`: waiting for a drone. `failed`: failed for good, see [The states of a document](#the-states-of-a-document) |
| `worker` | string, indexed | The worker that renders the document, chosen at the request: `templates`, `templates-office` or `templates-latex` |
| `requestedAt` | date and time | When the document was requested |
| `templateHash` | string | Hash of the template's state at the request, see [The template hash](#the-template-hash) |
| `dataHash` | string, optional | `sha256:` and the hex SHA-256 of the data text. Missing when no data are kept, because a limit of the processing was reached at the request |
| `attempts` | integer | Number of reported failures |
| `errorId` | string, optional, indexed | Error id of the last failure |

Texts:

- `renderingData` (`application/json`): the data of the document, read with the rights of
  whoever asked for it, at the request, or given by the caller (`data`).
- `renderingError` (`text/plain`): the last error.

The operations address these texts as `tpl:renderingData` and `tpl:renderingError`. Both are
left out of `grep` and of the full-text search: the data can hold personal data, and an error
description can quote parts of them. They are not called `data` and `error` because the kernel
finds a text type by its name, and `tpl:Job`, kept until 0.4, declares `tpl:data` and
`tpl:error`.

References:

| Reference | Target | Other end |
|---|---|---|
| `template` | one `tpl:Template` | `renderings` |
| `requestedBy` | at most one `base` carrier | `requestedRenderings` |

`requestedBy` is empty only for a request of 0.2 whose account could not be read when
`upgradeStock` brought it over.

What is not on the part, because the document has it: the title (`dms:Document.title`), the
date (`dms:Document.documentDate`), the objects concerned (`dms:Document.concerns`) and the
room. The lock is the kernel's lock on the document; the part has no attribute for it.

The part moves with its document (`@movesWithHost`): filing the document elsewhere needs no
right on `tpl:Rendering`.

### `tpl:Attempt` and `tpl:Resolve`

Two types that exist only for a right. Both require `tpl:Rendering`, so they could be attached
only to a document that carries it. Each has one optional attribute, `note` (string). They are
never attached; no objects of these types exist. The operations ask the kernel whether the
caller may create the type on the document.

- `tpl:Attempt` marks the drone. The profile `tpl:renderer` may create it. That lets the drone
  lock documents with `tpl:Rendering` without the right to write them, and `renderInput`,
  `store` and `fail` accept only a caller that may create it on the document.
- `tpl:Resolve` marks who may end a failed document. The profile `tpl:steward` may create it;
  `retry` and `discard` check for it.

Because both require `tpl:Rendering`, the kernel answers "may not" as soon as the part is
taken off. After a `store` the drone can no longer prove its role on that document; see
[Repeating a call](#repeating-a-call) for what that means for a repeated `store`.

Neither type is ever attached: the hook [`guardMarker`](#guardmarker) refuses to create or
attach either (`tpl.marker_type`). A hook does not change what the kernel answers to "may
create", so the right still marks drone and steward. Should a marker type be attached all the
same (by a path of the kernel that runs no hooks), every order of the module that takes
`tpl:Rendering` off takes it off first.

The same right lets its holder lock a document without writing it: a steward can lock the
documents with `tpl:Rendering` in its rooms, open ones too, and drones then get `lock.held`;
a drone can lock a failed document, and `retry` or `discard` then get `lock.held`. Neither
gains a right by it; the lock runs out.

### `tpl:Run`

A batch: one document per object of a filter. Used for serial letters and dunning runs.

| Attribute | Type | Meaning |
|---|---|---|
| `filter` | string | The condition the run was started with |
| `requestedAt` | date and time | When the run was started |
| `total` | integer | Number of documents created |
| `cursor` | string, optional | Where the next page starts: the `next` of the last `startRun` call for this run. `!complete` once the last page was taken |

References:

| Reference | Target | Other end |
|---|---|---|
| `template` | one `tpl:Template` | `runs` |
| `requestedBy` | one `base` carrier | `requestedTemplateRuns` |
| `renderedDocuments` | `dms:Document`, several | `templateRun` |

The run holds its documents: the link is kept at the run, not at the document. `startRun`
links each document in the order in which it writes the run anyway. `store` and `fail` never
write to the run, so documents that finish at the same time do not compete for it. And because
the link is kept at the run, it can also point to a frozen document.

A run has no state and no counters besides `total`. Its progress is the state of its
documents, told by the operation [`runState`](#runstate): the owner of a run does not read the
part `tpl:Rendering` of documents in other rooms and could not count them.

The run lies in the request room of the account that started it. Its end `jobs` holds the
jobs of 0.2 until `upgradeStock` has taken them apart.

### `tpl:Config`

The configuration of the module in a tenant, kept by its administrators (profile `tpl:admin`).
It extends `base:ModuleConfig`, so the kernel knows it as the module's configuration type:
there is one object per tenant, in the room `tpl`. It is kept through the object API; the
kernel also serves a module's configuration under `/v1/modules/tpl/config`.

| Attribute | Type | Meaning |
|---|---|---|
| `dataOperations` | list of strings, optional | The operations (`ns:…Data`) that data rules of templates may call |

A data operation runs with the rights of whoever asks for a document, and the template's
author chooses it. So the tenant decides which operations are fit for that. See
[`op`: an operation computes the data](#op-an-operation-computes-the-data).

A new tenant has no `tpl:Config` until an administrator creates it, on the page "Template
settings" (see [Pages](#pages)) or through the object API. Without it no data operation is
allowed. In a tenant that comes from 0.2, `upgradeStock` creates it from the
`tpl:Settings` objects.

### `tpl:Generated`

Attached to a `dms:Document` that was made from a template. It records what made the
document. The type requires `dms:Document` and moves with it (`@movesWithHost`).

| Attribute | Type | Meaning |
|---|---|---|
| `templateHash` | string | The hash of the template state the document was made from; equal to the `templateHash` of the rendering |
| `dataHash` | string | The `dataHash` of the rendering |
| `engine` | string | The template's `engine` and the tool version in brackets, for example `typst (templates@0.1.0)` |
| `generatedAt` | date and time, optional, indexed | When `store` set the content. Missing on documents made before 0.4; `upgradeStock` does not add it |

Reference: `template` to at most one `tpl:Template` (other end `generated`).

`tpl:Generated` is read by the carrier, `tpl:steward` through the document's views and by
whoever holds `tpl:generatedReader` where the document lies: the drone of a module that asked
finds its finished documents by its mark and `generatedAt.exists()` (see
[The mark of a requesting module](#the-mark-of-a-requesting-module)).

### `tpl:UpgradeFailure`

A mark that [`upgradeStock`](#upgradestock) writes for a job or run it could not bring over. It
lies in the room `tpl` and carries a `tasks:Task` for the role `tpl:admin` (see
[Tasks](#tasks)). The carrier writes and deletes it; `tpl:admin` reads it. It cannot be frozen.

| Attribute | Type | Meaning |
|---|---|---|
| `objectId` | string, indexed | The id of the job or run that could not be brought over |
| `step` | string | The step of `upgradeStock`: `jobs` or `runs` |
| `cause` | string, optional | The kernel's error id of the failed write |

### Types of 0.2, kept until 0.4

Two types are still declared so that `upgradeStock` can take the stock of 0.2 apart. No code
creates them any more. A later version removes them; the report of `upgradeStock` says with
`jobType: "free"` that a tenant holds no job any more (see [`upgradeStock`](#upgradestock)).

- `tpl:Job`: a document job of 0.2, with the texts `tpl:data` and `tpl:error` and the
  references `template`, `subjects`, `requestedBy`, `result` and `run`. `upgradeStock` turns
  open jobs into documents waiting for their rendering and deletes the others.
- `tpl:Settings`: the settings of 0.2 (`dataOperations`). `upgradeStock` moves them into
  `tpl:Config`. It could not become the configuration type itself: the kernel does not change
  the supertype of a type that has objects.

## The states of a document

| State | Recognised by | What ends it |
|---|---|---|
| waiting | `tpl:Rendering` with `state` `open`, no content | `store`: made. `fail`: stays waiting (the counter goes up) or fails. `discard`: deleted |
| failed | `tpl:Rendering` with `state` `failed`, no content, as a rule a `tasks:Task` | `retry`: waiting again. `discard`: deleted |
| filled from elsewhere | `tpl:Rendering`, and a content someone else put in | `discard`: the module's parts taken off, the document stays |
| made | content, `tpl:Generated`, no `tpl:Rendering` | nothing; it is a document like any other |

A document fails for good when a drone reports `failed`, when a third attempt fails, or when a
limit of the processing is reached at the request (see [`request`](#request)).

What follows from the document existing before its content:

- **It is visible.** A document that waits or has failed shows in every document list of
  `dms` that someone may read, with its title and without a file. `dms` prepares a document
  (rendering, text extraction, content hash) only when `store` sets the content.
- **The title is set at the request**, because `dms` requires one. In this order: the
  parameter `title`; the result of the title pattern; the template's name; `Document`. A blank
  value counts as missing. The title is cut to 200 characters.
- **Deleting goes through `discard`.** The kernel deletes an object only for someone who holds
  `delete` on `*` or on every explicit type of it. A person with `delete` on `dms:Document`
  holds none on `tpl:Rendering` (nor on a task the module attached), so a direct delete is
  refused. `discard` deletes a waiting or failed document as the carrier.
- **Freezing is refused.** A frozen document takes no content. The hook
  [`guardFreeze`](#guardfreeze) refuses to freeze a document while it carries `tpl:Rendering`
  (`tpl.rendering_pending`). The module itself never freezes.
- **A file from someone else ends the rendering.** Whoever puts a file into a waiting document
  ends its rendering; the file wins and the module steps back. `renderInput` and `store` answer
  `tpl.content_present`, and when the drone then reports with `fail`, the module takes off its
  own parts (`tpl:Rendering` with its texts, links and marker types, and its own task) and
  leaves the document with its file; `fail` answers `state` `released`. The module never
  overwrites a content. Before a drone gets to it, `retry` refuses such a
  document, and `discard` releases it the same way.
- **The task is not the state.** Someone with rights on tasks can take the task of a failed
  document off (`tasks` lets nobody close a task with a role). The state of the module hangs on
  `tpl:Rendering` alone: every operation works on a failed document without a task, and the filter
  `@tpl:failedRenderings` still lists it.
- **Moving a failed document: fix first, then move.** `tpl:Rendering` and `tpl:Generated`
  move with the document. A failed document also carries `tasks:Task`, which does not, and
  the steward sees it only in the rooms the profile is assigned at. See
  [Known limitations](#known-limitations).

## Rooms and rights

The module grants every right through rooms. No right carries a condition (`when`), and no
profile denies anything.

| Room | Holds |
|---|---|
| `tpl` | Templates in every status with their assets, `tpl:Config`, the marks of `upgradeStock` (`tpl:UpgradeFailure`), the documents of requests without objects, and after an upgrade the documents of jobs whose target room was gone |
| `tpl/active` | In addition: the active templates. The placement rule `activeTemplate` places a template there when its `status` becomes `active` and takes that placement back when the status changes. Assets are parts of their template and follow it |
| `tpl/requests` | One request room per account that started a run, below it. A request room that holds nothing but assignments goes in the step `requestRooms` of `upgradeStock` |

Documents lie where they go: in the room the caller names, else in the room of the first object
they concern, from the request on (see [Where the document goes](#where-the-document-goes)). The module has no room of its
own for documents that wait.

The kernel creates the three rooms when it loads the module, parents first; the module needs no
hook for that. `tpl/active` and `tpl/requests` lie below `tpl`, and `tpl` below `root`. A right
at a room acts in every room below it.

### Request rooms

A request room is a room below `tpl/requests` whose name is the id of an account. It holds
the account's runs (and, until `upgradeStock` has taken them apart, its jobs of 0.2). The
account holds the profile `tpl:requester` at that room (an assignment with
`profileRooms: false`), so it reads its own runs there and nobody else's.

Only `startRun` does room work. `request` creates one document in its target room and
touches no request room; it never answers `tpl.requester_reserved`.

`startRun` does the room work last, after every check and every read, right before it
creates the run, and only if it creates a run:

1. It looks for the account's room as the carrier: rooms named by the account's id that
   lie in `tpl/requests`.
2. If there is none, it creates it (one order). Creating a room holds the tenant's
   room-tree lock until the end of the operation.
3. It looks again. If another room of the same name appeared in the meantime, it deletes
   its own empty room and takes the other one. If that delete fails, the call fails and
   nothing is created; repeat it.
4. It asks, in the caller's identity, whether the caller reads the room. If not, the
   carrier assigns `tpl:requester` to the caller at the room (an assignment object with
   `profile` `tpl:requester` and `profileRooms: false`, linked to the caller as `holder`), in
   the same order that creates the run and its documents.

An agent a person invited cannot be given `tpl:requester` by the module (the kernel answers
`grant.reserved`); its `startRun` answers `tpl.requester_reserved` and writes nothing. See
[Known limitations](#known-limitations).

If an account has more than one request room (only possible if someone created one by
hand), the room with the smallest id is taken, the same for every call. Rooms are not
merged.

Because the room work takes the room-tree lock, a concurrent call can end with the kernel's
error `order.retry`. That error is safe to repeat: call `startRun` again, unchanged (with the
same `Idempotency-Key`, see [Repeating a call](#repeating-a-call)).

**An account that reads its request room for another reason does not get `tpl:requester`.**
The check in step 4 looks at the effect, not at the account's assignments. An account that
reads room objects (for example through a right on `base:Room`) or holds another profile at
its request room is therefore not assigned `tpl:requester`, and does not see its runs unless
another profile lets it read `tpl:Run`. In that case the tenant administrator assigns
`tpl:requester` to the account at its request room by hand. This is the only case where
`tpl:requester` is assigned by hand.

### Never assign `tpl:requester` by hand elsewhere

**Only the module assigns `tpl:requester`, at the holder's own request room. Never assign
it by hand at another room.** An assignment of `tpl:requester` with `profileRooms: false`
at one of these rooms lets its holder read the runs of every account and, until
`upgradeStock` has taken them apart, the jobs of 0.2 with the data text of open ones:

- at `tpl/requests` (all request rooms lie below it);
- at `tpl` (the request rooms lie below it);
- at `root`.

The rights of `tpl:requester` name no room, so they act only at the room of the assignment
and below. An assignment with the profile's rooms (`profileRooms: true`) gives no run: a right
without a room acts nowhere then.

### Where the document goes

With `room` (`request` only), the document goes to that room if the caller may create it there
(see below); otherwise `tpl.no_target_rights`. Without `room`, it goes to the room of the first
object, in three steps:

1. In the caller's identity: the first object can be read. Otherwise `tpl.not_found`.
2. As the carrier: the rooms the object lies in. (A caller who may not read room objects
   sees none of them.) In the caller's identity: the rooms among them where the caller may
   create a `dms:Document` with `tpl:Rendering` (`may(room, "create@dms:Document+tpl:Rendering")`:
   the right from `dms` and the profile `tpl:issuer`). Asking that needs no read access to the
   room objects. None: `tpl.no_target_rights`.
3. If the caller may file in one of the rooms, that room is the target. If in several, the
   target is the one room among them the caller reads. If there is not
   exactly one such room, the call fails with `tpl.target_ambiguous` (422). `params.rooms`
   lists the rooms that qualify (never a room the caller cannot read), `params.count` their
   number, also `0`. The operation does not choose.

An object in one room goes to that room. An object in several rooms of which the
caller may file in exactly one goes to that room. An object in several rooms the caller may
file in, and a caller who reads none or more than one of them, gives `tpl.target_ambiguous`
(with `count` `0` if it reads none). `startRun` lists such an
object in `skipped` with `errorId` `tpl.target_ambiguous`.

Without objects the target is the room `tpl`, if the caller may create a `dms:Document` with
`tpl:Rendering` there. Asking that needs no read access to the room object `tpl`.

The room is decided at the request and the document is created there at once. In 0.2 it was
decided at the request too, but the document appeared only with its file.

## Profiles and the carrier

| Profile | For | Rights |
|---|---|---|
| `tpl:user` | People who use templates | Read `tpl:Template` and `tpl:Asset` in the room `tpl/active`, that is active templates and their assets. Own runs come with `tpl:requester`. |
| `tpl:issuer` | People and accounts who ask for documents (`assign: "person"`) | Create `tpl:Rendering`. No room: the right acts only where the profile is assigned, so the tenant assigns it at the rooms where documents are made. It reads neither `tpl:Rendering` nor `tpl:Generated`. See [Who may ask for a document](#who-may-ask-for-a-document). |
| `tpl:generatedReader` | The drone of a module that looks for its finished documents (`assign: "account"`) | Read `tpl:Generated`. No room: assigned at the rooms where that module's documents lie. |
| `tpl:requester` | Assigned only by the module, at the holder's own request room (`assign: "data"`) | Read `tpl:Run` and `tpl:Job`. No room: the rights act only where the profile is assigned. See [Never assign `tpl:requester` by hand elsewhere](#never-assign-tplrequester-by-hand-elsewhere). |
| `tpl:author` | People who write templates | Everything in `tpl:user`. Read, write, create and delete `tpl:Template` and `tpl:Asset` in the room `tpl` and below, in every status. |
| `tpl:admin` | People who keep the module's configuration and bring the stock over | Read, write, create and delete `tpl:Config` and `base:ModuleConfig` in the room `tpl`; read `tpl:Settings`, `tpl:UpgradeFailure` and `tasks:Task` there (the marks of `upgradeStock` with their tasks). Whoever may create `tpl:Config` in `tpl` may call [`upgradeStock`](#upgradestock). |
| `tpl:steward` | People responsible for the process of making documents | Read `tpl:Template` and `tpl:Asset` in the room `tpl` and below. Read `tpl:Rendering` and `tasks:Task`, create `tpl:Resolve`: these rights name no room and act only where the profile is assigned. See [Assigning `tpl:steward`](#assigning-tplsteward). |
| `tpl:renderer` | The drone that renders (`assign: "account"`) | Read `tpl:Rendering` in `root` and below, so wherever a document lies. Read `tpl:Template` and `tpl:Asset` in the room `tpl` and below. Create `tpl:Attempt` in `root` and below. |
| `tpl:keeper` | Only the carrier `tpl:system` (`assign: "account"`) | See the rows below. |

The rows of `tpl:keeper`:

| Row | Right | Why |
|---|---|---|
| K1 | read `*` in `root` | links to the objects a document concerns; finding request rooms; reading for `renderInput`, `state` and `runState`; see below |
| K2 | read, create, write `dms:Document` and `tpl:Generated` in `root` | creates the documents of a run (and, in `upgradeStock`, of open jobs of 0.2) without content where the caller may file documents, sets their content, attaches `tpl:Generated`. `request` does not use it: the caller creates its document |
| K3 | create, write, delete `tpl:Rendering` in `root`; delete `tpl:Attempt` and `tpl:Resolve` in `root` | attaches the part (`create`), writes state, counter and texts (`write`), takes it off (`delete`); takes off a marker type attached by mistake |
| K4 | place `tpl:Template` in `tpl/active` | the placement rule `activeTemplate` (it takes its own placement back without `remove`) |
| K5 | create, delete `base:Room` in `tpl/requests` | creates request rooms, deletes an empty one of its own; the step `requestRooms` of `upgradeStock` deletes request rooms that hold nothing but assignments |
| K6 | grant `base:Assignment` in `tpl/requests` | assigns `tpl:requester` at a request room, and ends the assignments of a request room `requestRooms` deletes |
| K7 | write, create `tpl:Run` in `tpl` | runs, with the end `renderedDocuments`; `discard` ends that link before it deletes a document of a run |
| K8 | create, write, delete `tasks:Task` in `root`; delete `tasks:Deadline` in `root` | attaches the task of a final failure (also to a document the caller created failed at a limit, in a second order of `request`) and takes it off. `write` unlinks the ends a person set on the task first; a deadline is taken off before the task |
| K9 | delete `dms:Document` in `root` | `discard`; the code deletes only documents that carry `tpl:Rendering` and have no content, and only if the carrier may delete every type of the document (else the caller deletes, see [`retry` and `discard`](#retry-and-discard)) |
| K10 | create, delete `tpl:UpgradeFailure` in `tpl` | `upgradeStock` marks objects it could not bring over and deletes the marks with `retryFailed` |
| K11 | create, write `tpl:Config` and `base:ModuleConfig` in `tpl`; delete `tpl:Settings` in `tpl` | `upgradeStock` moves the settings of 0.2 into the configuration |
| K12 | delete `tpl:Job` in `tpl`; place `tpl:Run` in `tpl/requests`; remove `tpl:Run` in `tpl` | `upgradeStock` takes the jobs of 0.2 apart and moves the runs of 0.1 into request rooms. Goes with 0.4 |

The unit tests remove each row in turn and check that some case fails.

Who writes:

- **The caller** creates the document it asks for, in its own order (`request`): `dms:Document`,
  `tpl:Rendering` with its links and data, and the mark of a module that asks. Creating an object
  with a part lets the creator link from it and write its texts in the same order without a
  `write` right on the part; `tpl:issuer` gives only `create`.
- **The carrier** `tpl:system` (`tpl:keeper`) does everything else: it creates the documents of a
  run (`startRun`), attaches the task of a document that failed at a limit, sets the content
  (`store`), records failures (`fail`), ends failed documents (`retry`, `discard`; for a
  document with a type it may not delete, the caller deletes) and brings the stock over
  (`upgradeStock`). These operations check with the caller's identity and then read and write
  as the carrier, because a caller often reads only one part of a document.

No profile lets a person or a drone write a rendering, a run or a generated document after it
was created.

**People without `tpl:steward` do not read `tpl:Rendering`**, not even on a document they
asked for. Rights hold per part and room: a read right for users would show the data of every
waiting document in a room, also of documents made from objects the person does not read.
Whoever reads the document sees it without content and asks [`state`](#state) how far it is,
or [`runState`](#runstate) for a run.

An author's right to create templates at `tpl` reaches `tpl/active`, so an author can create
a template directly in `tpl/active`. Such a template is readable by every user whatever its
status: the placement rule only manages the placement it made itself; a placement made by
hand stays. `request` and `startRun` still reject such a draft for users with
`tpl.template_inactive`. The same holds for an asset created with the room `tpl/active`: it
stays readable to users when its template goes back to `draft` or `retired`. This happens by
mistake more easily than on purpose (for example a client that creates an object "in the room
of the template" and takes `room` from the template's object view, which for an active
template may name `tpl/active`). Create templates and assets in the room `tpl`; the rule
places templates in `tpl/active` once they are active.

Only `tpl:keeper` and `tpl:generatedReader` name `tpl:Generated`. Neither `tpl:user`, `tpl:author`
nor `tpl:issuer` reads it.

`tpl:admin` does not include `tpl:user` or `tpl:author`. It decides which data
operations templates may call and brings the stock over.

`tpl:user` does not include the right to create a `dms:Document`. A user needs that right
from elsewhere, in the room where the document goes.

### Who may ask for a document

Whoever asks for a document (`request`) or starts a run (`startRun`) needs, in the room where
the document goes:

- `create` on `dms:Document` (from `dms`, for example `dms:clerk`);
- `create` on `tpl:Rendering` (`tpl:issuer`, assigned there);
- read access to the template (`tpl:user`, or `tpl:author` for drafts).

`tpl:issuer` reads no part of the document it creates beyond what other profiles give: not the
data of `tpl:Rendering`, not `tpl:Generated`. The caller asks [`state`](#state) how far a
document is. The right to find finished documents is separate (`tpl:generatedReader`), so that
whoever may ask reads no part of other people's documents and the drone of a module that looks
for finished documents may not ask.

`assign` of a profile is a hint for user interfaces; the kernel does not check it. An agent or
drone account that asks gets `tpl:issuer` assigned through the API.

**No profile but the carrier's may hold `delete` on `tpl:Rendering`**, not even in a profile of
the tenant's own or through `*`: with it, the part could be taken off a document the carrier made
and attached anew past [`checkRendering`](#checkrendering).

**The carrier of another module.** A module that calls `tpl:request` in an operation whose order
runs as its own carrier makes that carrier the caller. The carrier then needs the three rights
above in the target room: either its module declares the rows in its own carrier profile (it
then names `tpl` in `requires`), or the tenant assigns `tpl:issuer` and `tpl:user` to the
carrier's account. A module that calls with the person's handle needs nothing: the person needs
the rights.

### Assigning `tpl:steward`

The steward sees the failed documents of a room, with their data and their error, and ends
them with `retry` or `discard`. The tenant decides room by room who that is. So the rights of
the profile on `tpl:Rendering`, `tasks:Task` and `tpl:Resolve` name no room, and the profile
is assigned twice:

1. **At each room where documents are made** (the target rooms), with `profileRooms: false`.
   An assignment at a room makes every right of the profile act at that room and below. There
   the steward reads the part `tpl:Rendering` of every document (waiting ones too) and the
   part `tasks:Task` of every object, and may create `tpl:Resolve`. It sees and ends only the
   failed documents of these rooms.
2. **Once at `root`, with the profile's rooms** (`profileRooms: true`), to read the templates.
   Each right then acts at the room it names: the row on `tpl:Template` and `tpl:Asset` at
   `tpl`. The rows without a room act nowhere in this assignment, so it shows no document and
   no task.

The second assignment is needed because of the first: at a target room the row on templates
acts at that room too, where no template lies. A steward without it still can `retry` and
`discard`: `retry` checks the template as the carrier. But it could not look at the template
that failed.

The profile gives no `write` on `tasks:Task`. The task of a failed document ends when the
module takes it off. Whoever shall work on tasks otherwise gets that from the profiles of the
module `tasks`.

Until someone holds `tpl:steward` at a room, nobody sees the failed documents there except
through `state`. They can then be ended only by the person who asked (`discard`).

### Why the carrier reads every type

A document is linked to the objects it concerns (`dms:Document.concerns`). The carrier
writes these links, and writing a link needs read access to the linked object. So
`tpl:keeper` has `read` on `*` in every room.

A narrower right does not work:

- The module does not know the types of these objects in advance. A template can be made
  for objects of any module. A profile needs fixed type names.
- A condition cannot work either. The carrier must read the object before the link exists.

This right is not passed on to callers. `request` links in the caller's own order, so the kernel
checks the links against the caller. `startRun` first checks, in the caller's identity, that the
caller can read each object, and reads the data in that identity too. So the carrier links only
objects the requester could read when asking. `state` and
`runState` read as the carrier too, but answer only the state, never data or an error text.

## Tasks

The module attaches a `tasks:Task` in two places. Both tasks name a role, not a person.

**A failed document.** When `tpl:Rendering` goes to `failed`, the same order attaches
`tasks:Task` to the document: `status` `open`, `role` `tpl:steward`, and as `subject` the
template's name and the error id, for example `Invoice: template.compile_failed`, cut to 200
characters. A failure that `fail` reports with `retry` below the third attempt is no task.

- The subject never holds the document's title or the worker's description. Whoever reads
  tasks in a room reads the subject, also on documents they may not read; a title can name a
  person, and a description can quote values of the data. The details are in the text
  `tpl:renderingError`, which only the steward and the drone read.
- The task ends by being taken off: `retry` takes it off, `discard` deletes it with the document (or takes it off, for a document someone put a
  file into).
- People may work on the task in the meantime, as the profiles of `tasks` allow: assign
  themselves, set an editor or an escalation, link it to other objects, attach a deadline. The
  module clears that away when it takes the task off: it unlinks the ends `assignees`, `editor`,
  `parent`, `series`, `current`, `escalateTo` and `concerns` of the task, takes a `tasks:Deadline`
  off, then the task.
- `tasks` refuses to link a task with a role into a series or under a whole. Its upgrade to
  0.7.0-alpha.11 removes the series links made earlier; a link under a whole (`parent`/`subtasks`)
  is unlinked by hand. A task still linked so is left as it is: a new failure does not update
  such a task, so find the document with the filter `@tpl:failedRenderings` (see
  [Known limitations](#known-limitations)).
- A later final failure of the same document opens the module's task again with the new
  subject.
- If the document carries a task of someone else already, the module attaches none and later
  takes none off. It recognises its own task by `role` `tpl:steward`.
- If someone takes the module's task off, the document stays `failed` and in
  `@tpl:failedRenderings`; the module attaches the task again only at a new final failure.

**A mark of `upgradeStock`.** A `tpl:UpgradeFailure` is created together with a `tasks:Task`:
`subject` `upgradeStock: <step> – <cause>`, `status` `open`, `role` `tpl:admin`, in the room
`tpl`. The id of the object is in `objectId` of the mark, not in the subject. A run with
`retryFailed` deletes the marks and with them the tasks.

The tasks show as ordinary rows in the task list of the module `tasks`; a row does not open a
page of this module yet. The steward works on the page "Handle failed documents" (see
[Pages](#pages)), which lists the failed documents of the steward's rooms through the filter
`@tpl:failedRenderings`. The marks of `upgradeStock` have no page; an administrator reads the
task, fixes the cause and runs `upgradeStock` with `retryFailed`.

## Hooks

The module has five hooks with four handlers. `guardFreeze` and `guardMarker` are `before` hooks
that refuse every time they run, without impersonating. `guardRendering` (`before`) and
`checkRendering` (`commit`) check `tpl:Rendering` wherever it is created or attached, so that a
document made past `tpl:request` is held to the same rules; they read the document with the
carrier's handle (whoever attaches the part need not read it) and ask for rights with the handle
of the order's identity. Hooks read only. Every handler is marked `hookOnly`: the kernel refuses
a direct call with `module.hook_only`. The module has no lifecycle hook
(`activate`, `upgrade`): nothing holds a new version back in a tenant, and the stock of
earlier versions is brought over by the operation [`upgradeStock`](#upgradestock).

### `guardFreeze`

A `before` hook on freezing an object that carries `tpl:Rendering`, in the identity of the
order that freezes. It refuses the whole order with `tpl.rendering_pending` (409); `params.id`
names the document. The kernel runs it only for objects that carry the part, so it refuses
every time it runs.

A frozen document takes no content. One frozen while it waits could never be made, and nobody
could end it. The hook applies to everyone, administrators and the carrier included. Once the
document is made (`tpl:Generated`) or discarded, nothing holds a freeze back.

A document that was frozen anyway (before this version, or by a path of the kernel that runs
no hooks) is still handled: `store` and `fail` answer `tpl.document_frozen` and the drone
drops it; `retry` and `discard` refuse it with the same id; `state` reports
`frozen: true`; and the work filters of the drones leave frozen documents out.

### `guardMarker`

A `before` hook on `create` for `tpl:Attempt` and for `tpl:Resolve`. The kernel runs a type's
`create` hooks when an object is created with the type and when the type is attached to an
existing object. The hook refuses the whole order with `tpl.marker_type` (409); `params.type`
names the type.

The two types only mark a right (see [`tpl:Attempt` and `tpl:Resolve`](#tplattempt-and-tplresolve)).
Attached, a marker type would make the kernel answer "may not create" on that document to
every drone or steward. The hook keeps them from being attached and leaves the right, and what
`may` answers, as it is. It applies to everyone, administrators and the carrier included.

### `guardRendering`

A `before` hook on `create` for `tpl:Rendering`, in the identity of the order. It checks only
when the part is attached to an existing object (`op.op` is `attach`), in this order:

1. The order's identity reads the document (`read@dms:Document`); otherwise `tpl.not_found`.
2. It may write the document (`write@dms:Document`); otherwise `tpl.no_target_rights`.
   Attaching a part asks only for `create` on the part, not for `write` on the document; without
   this check, whoever holds `tpl:issuer` could take over an empty document of someone else.
3. The document has no content and no `tpl:Generated` (read as the carrier); otherwise
   `tpl.content_present`. Without it, a finished document could be kept from being frozen.

When an object is created with the part, the hook does nothing and reads nothing: whoever creates
it may write it, and it has no content. It applies to everyone, the carrier included; no
operation of the module attaches `tpl:Rendering` to an existing document.

### `checkRendering`

A `commit` hook on `create` for `tpl:Rendering`: the kernel runs it once per object at the end of
the operation, on its end state (values, links and texts as the operation left them). A refusal
fails the whole operation. It does nothing

- when the object no longer carries `tpl:Rendering` (taken off again in the same operation);
- when the operation runs as the module's carrier, or the carrier created the document (`startRun`,
  `upgradeStock`): those were checked when they were made.

The kernel runs a commit hook in the identity of the **operation's** caller, not of the order that
wrote: when a person calls an operation of another module that calls `tpl:request` with its
carrier, the hook runs as the person, while the document was created by that carrier. So the hook
looks at who created the document (`created_by`): it leaves out what the module's carrier
created, and it accepts as requester the operation's caller or the creator.

Leaving out the carrier's documents is safe because nobody but the carrier takes the part off a
document: a document the carrier created keeps `tpl:Rendering` until its content is set, so
nobody can attach a part of their own to it past this hook, and once it has content
`guardRendering` refuses attaching. **No profile but the carrier's may hold `delete` on
`tpl:Rendering`**; a tenant who gives it to anyone opens that way.

Otherwise it checks, reading the document as the carrier, with the same errors as `request`:

| Check | Error |
|---|---|
| `template` names exactly one `tpl:Template` | `tpl.broken_rendering`, `params.reason` `template` |
| the caller reads the template (asked only when the caller also created the document; otherwise the kernel's check of the link, in the identity of the order that wrote, stands for it) | `tpl.not_found` |
| the template is active; a draft only when the caller created the document and may write the template | `tpl.template_inactive` |
| `templateHash` is the template's hash now | `tpl.template_changed` |
| `worker` is the worker the template gives | `tpl.broken_rendering`, `params.reason` `worker` |
| `requestedBy` names exactly one account: the operation's caller or the identity that created the document | `tpl.broken_rendering`, `params.reason` `requestedBy` |
| the text `renderingData` is there and at most 4 MiB | `tpl.no_data`, `tpl.data_too_large` |

A document created already failed (at a limit of the processing) carries no data; the last check
is left out for it. For a `request` the checks run a second time; that is the price of one check
for every path.

## Upgrading from 0.3.0-alpha

The caller now creates the document with its own rights, and needs the new profile `tpl:issuer`
for that. **After the update nobody can ask for a document until the tenant administrator has
assigned `tpl:issuer`.** Documents already waiting are still rendered; only new requests stop.

1. **Stop the tenant's drones** (operator).
2. **Install the package and restart the kernel** (operator).
3. **Call `tpl:upgradeStock` in each tenant** until an answer has no `more` (tenant
   administrator). Read the last answer: `failed`, `jobType`, `requestRooms` and
   `renderingRooms`. A `next` of 0.3 is not accepted; start without it. A run over a stock that is
   partly brought over writes only what is missing.
4. **Assign `tpl:issuer`** at the rooms where documents are made (`renderingRooms` names those
   where documents wait now), to the persons and accounts that ask. To the carrier of a module
   that asks with its carrier, assign `tpl:issuer` and `tpl:user`, unless that module's own
   carrier rows give the rights (see [Who may ask for a document](#who-may-ask-for-a-document)).
5. **Assign `tpl:generatedReader`** to the drone account of a module that looks for its finished
   documents, at the rooms where they lie.
6. **Start the drones** (operator).

What else changed for callers: `request {document}` is gone (`tpl.bad_params`; use `tpl:retry`,
or `tpl:discard` and a new request); `request` takes `room`, `data` and `mark`; `store` sets
`tpl:Generated.generatedAt`; `renderInput` checks the worker and the size of the data.

From 0.2.x, first bring the stock over with 0.3.0-alpha.2 or this version (`upgradeStock` until
`jobType: "free"`); a later version without the type `tpl:Job` can no longer take jobs apart.

## Upgrading from 0.2.x

Steps for the operator (1, 2 and 6) and the tenant administrator (3 to 5):

1. **Stop the tenant's drones.** Then none of them holds a lock on an open job.
2. Upgrade the kernel to 0.12.7 or later, install `dms` 0.6.0-alpha.2 or later and `tasks`
   0.7.0-alpha.11 or later (the versions the module is built against), then `tpl` 0.3.x.
3. In each tenant, an account with `tpl:admin` (or a tenant administrator) calls
   `tpl:upgradeStock {}`, then again with the `next` of each answer, **until an answer has no
   `more`**. See [`upgradeStock`](#upgradestock). If the last answer has `failed` above 0, look
   at `failedIds` (and the `tpl:UpgradeFailure` objects in the room `tpl`), clear the cause, and
   run again with `{"retryFailed": true}`. Report the numbers under `jobs.dropped` and
   `jobs.rehomed` to the operator.
4. Assign `tpl:steward` (see [Assigning `tpl:steward`](#assigning-tplsteward)). Without it
   nobody sees the tasks of final failures.
5. Check the assignment of `tpl:renderer` at the drone's account. The profile now reads
   `tpl:Rendering` and creates `tpl:Attempt` in `root`, because documents lie in any room. An
   assignment with the profile's rooms (`profileRooms: true`) follows that. An assignment made
   at the room `tpl` acts only there and below: the drone would find only documents in the room
   `tpl`. Assign again with the profile's rooms.
6. Configure the drones for 0.3 (see [The drone contract](#the-drone-contract)) and start
   them. A drone with the configuration of 0.2 finds no work: its filters no longer exist
   (`filter.unknown`).

Between steps 2 and 3: new requests work at once, as in 0.3. Open jobs of the stock wait
until `upgradeStock` has turned them into documents; no drone finds them any more. Runs can
be continued; `runState` counts their earlier documents only after the upgrade. Data
operations stay allowed: `request` reads the allow-list from `tpl:Config` and from the
`tpl:Settings` of 0.2 until the step `config` has moved them.

What happens to the data:

| Data | What happens |
|---|---|
| Templates, assets, documents with `tpl:Generated` | stay as they are, frozen ones too |
| Open jobs | become documents waiting for their rendering, in their target room; in the room `tpl` if that room is gone |
| Done and failed jobs | are deleted; the document of a done job stays |
| Runs | stay; they get the end `renderedDocuments` to their documents |
| `tpl:Settings` | their content goes into `tpl:Config`, then they are deleted |
| Marks of 0.2 (`tpl:UpgradeFailure`) | get a `tasks:Task` |
| Assignments of every profile | stay; `tpl:steward` is new and to be assigned, `tpl:renderer` to be checked |
| Request rooms, assignments of `tpl:requester` | stay |

Changes against 0.2.x that callers and drones must follow:

1. `request` answers `{document, title, dataHash, state}`. The field `job` is gone; `document`
   is the id of the `dms:Document`, which exists from the request on.
2. `startRun` answers `documents` and `failed` instead of `jobs`.
3. Data over 4 MiB and a followed reference end with more than 100 objects no longer refuse a
   request: the document is created in the state `failed` (see [`request`](#request)).
4. The drone's operation `jobInput` is now `renderInput`; `id` in `renderInput`, `store` and
   `fail` is the id of the document; their answers name `document`.
5. The filters are `@tpl:openRenderings`, `@tpl:openOfficeRenderings`,
   `@tpl:openLatexRenderings` and `@tpl:failedRenderings`, on the type `tpl:Rendering`. The
   filters on `tpl:Job` are gone.
6. A repeated `store` without the same `Idempotency-Key` answers `tpl.not_found`, not the
   document filed before (see [Repeating a call](#repeating-a-call)).
7. `store` no longer reads the file: the limit of 16 MiB and `tpl.result_too_large` are gone.
8. Error ids gone: `tpl.job_closed` (now `tpl.rendering_closed`), `tpl.broken_job` (now
   `tpl.broken_rendering`), `tpl.job_open`, `tpl.result_too_large`, `tpl.no_upload`. New:
   `tpl.rendering_open`, `tpl.rendering_pending`, `tpl.marker_type`, `tpl.content_present`,
   `tpl.document_frozen`, `tpl.foreign_type`, `tpl.no_data`.
9. `tpl:requester` no longer deletes jobs, and the hook `guardJobDelete` is gone: only
   `upgradeStock` takes the jobs of the stock apart.
10. The data of a finally failed document stay, so that `retry` can repeat it. In 0.2 a final
    failure cleared them.
11. Failed jobs of 0.2 are not brought over. Ask for those documents again.

Nothing else changes: templates, engines, the three worker components, e-invoices, data rules,
title patterns and the template hash are as in 0.2.3.

## Upgrading from 0.1.x

Version 0.1.x is brought over in two steps. First to 0.2.3, as the `MODULE.md` of the tag
`v0.2.3` describes under "Upgrading from 0.1.x": kernel 0.12.4 or later, the kernel's command
`upgrade-012`, then `upgradeStock` of 0.2.3 until an answer has no `more`. Then to 0.3, as
described above. `upgradeStock` of 0.3 still has the step `runs`, which moves runs of 0.1 that
lie in the room `tpl` into request rooms.

## `upgradeStock`

Brings the stock of earlier versions over to this version, one bounded part per call. It needs no
lifecycle hook and holds nothing back in the tenant: until it has run, new requests work, and
only the stock waits (see
[decision 0022](docs/decisions/0022-the-stock-moves-by-an-operation.md)).

Who may call it: whoever may create `tpl:Config` in the room `tpl`, that is `tpl:admin` at
`tpl` (or above) and tenant administrators. Others get `rights.denied` (404) and nothing is
written. The operation works as the carrier `tpl:system`.

| Parameter | Type | Meaning |
|---|---|---|
| `next` | object, optional | The `next` of the previous answer, unchanged. Without it the run starts from the beginning. It carries the version of its form (`"v": 2`); a `next` without it (from 0.3) or with another value is refused with `tpl.bad_params`: start again without `next` |
| `retryFailed` | boolean, optional | Delete the failure marks first and try those objects again. Only with a run from the beginning: together with `next` it is refused (`tpl.bad_params`) |
| `limit` | integer 1 to 100, optional | Jobs and runs one call handles at most; default 50 |

Each call does a bounded part: at most `limit` objects, at most 20 pages, request rooms for at
most 20 accounts (step `runs`), no further object after 5 seconds (the kernel stops an order
after 10), and no further open job once the call has copied 8 MiB of data texts. A call that
stops early answers `more` and a `next` that goes on where it stopped. If a call still ends
with the kernel's `module.timeout`, nothing of it was written: repeat it with the same `next`
and a smaller `limit`. The steps, in this order:

1. `clearFailures` (only with `retryFailed`): deletes the `tpl:UpgradeFailure` marks. Their
   tasks end with them.
2. `config`: the `tpl:Settings` objects of 0.2 (at most 10 are read) become the one
   `tpl:Config`, in one order: the configuration is created in the room `tpl`, or updated if
   it exists, with the union of all `dataOperations` (its own first, no duplicates), and the
   settings are deleted. If another call created the configuration at the same moment, the
   kernel answers `config.exists` and the call fails with nothing written; repeat it.
3. `runs`: runs that still lie in the room `tpl` (left from 0.1) move into the request room
   of the account in `requestedBy` (place there, remove from `tpl`). No assignment is made:
   an account gets `tpl:requester` at its next `startRun`.
4. `jobs`: every `tpl:Job` is taken apart where it lies, see the table below.
5. `requestRooms`: a room directly below `tpl/requests` that holds nothing but assignments (no
   run, no job, no room below it) is emptied and deleted in one order: first its assignments,
   then the room. Rooms with a run or a job stay. `startRun` makes the room and the assignment
   again when the account starts a run. `rights.denied`, `order.retry` and `module.…` are passed
   on unchanged; any other failure of the one room passes it over in the next call and keeps it
   (see the counters below).
6. `marks`: marks of 0.2 that carry no task get one (see [Tasks](#tasks)).
7. `report`: counts the failure marks. Only reads, in a call of its own after a call that
   handled something. Its last call also reads what is left of the stock (below).

What the step `jobs` does with a job. Each job is one order, valid only for the version of the
job that was read, and the same order deletes the job. So no job is ever converted twice, and
a call that breaks off leaves nothing behind.

| Job | What happens | Counted as |
|---|---|---|
| `done`, its document exists | if the job has a run, the run is linked to the document (`tpl:Run.renderedDocuments`); the job is deleted. The link is kept at the run, so a frozen document does not stop it | `finished` |
| `done`, its document is gone | the job is deleted | `finished` |
| `open`, with template and data | a document waiting for its rendering is created: in the job's target room; with the job's title, else the template's name, else `Document`; with the job's `documentDate`, else the day of `requestedAt`; `tpl:Rendering` with the job's `worker`, `requestedAt`, `templateHash`, `dataHash`, `attempts` and `errorId`; the data text and, if there is one, the error text copied; linked to the template, to the account that asked if it can still be read, to the job's run, and to each object of the job that can still be read. The job is deleted | `converted` |
| `open`, incomplete: the template is gone, or the data are missing or not a JSON object | the job is deleted | `dropped.incomplete` |
| `failed` | the job is deleted | `dropped.failed` |

- **Target room.** The room the job named, if the carrier can still read it. If the job
  names none or the room is gone, the document goes to the room `tpl` and is counted in
  `rehomed` as well (the job's id in `rehomedIds`, at most 50). File such a document where
  it belongs once it is made.
- Rights are not checked again: the job was made after the checks of 0.2 and carries the
  data read then.
- A job a drone holds locked fails with `lock.held`, a frozen job cannot be deleted
  (`object.frozen`), and on a kernel that protects references a job another object links to
  cannot be deleted either. Each is a failure of one object and is marked, see below. The task of
  the mark of a frozen job says that it holds the type `tpl:Job`: unfreeze it, then run with
  `retryFailed`. A link of someone else is ended by whoever holds it. That is why the drones are
  stopped first.

A run from the beginning over a stock that was brought over writes nothing.

The answer:

```json
{
  "config": { "merged": 1, "removed": 1 },
  "runs": { "moved": 0, "orphans": 0 },
  "jobs": { "converted": 12, "finished": 380, "dropped": { "failed": 3, "incomplete": 1 }, "rehomed": 0 },
  "requestRooms": { "removed": 0, "kept": 0 },
  "marks": { "tasked": 0 },
  "failed": 0,
  "failures": { "marked": 0, "cleared": 0, "unmarked": 0 },
  "more": true,
  "next": { "v": 2, "step": "jobs", "after": "…" }
}
```

The last answer of a run (without `more`) adds what is left of the stock, read only:

```json
{
  "jobs": { "converted": 0, "finished": 0, "dropped": { "failed": 0, "incomplete": 0 }, "rehomed": 0,
            "left": 0, "frozen": 0, "marked": 0 },
  "jobType": "free",
  "renderingRooms": { "rooms": [ { "room": "…", "open": 4, "failed": 1 } ] }
}
```

- `config`: settings objects merged into the configuration and removed, in this call.
- `runs.moved`: runs moved in this call. `runs.orphans`: runs without an account in
  `requestedBy`; they stay in `tpl`, and a later run counts them again.
- `jobs`: as in the table. `dropped` are jobs deleted without a document: for `failed` ones the
  document must be asked for again if it is still wanted. `rehomed` and `rehomedIds`: converted
  jobs whose document lies in the room `tpl`. The tenant administrator reports the numbers
  under `dropped` and `rehomed` to the operator.
- `requestRooms`: request rooms deleted (`removed`) and kept (`kept`) in this call; `more: true`
  when the listing of `tpl/requests` named not all of them (the kernel names the rooms below a
  room on its first page only); the rooms beyond are not handled in this run (see
  [Known limitations](#known-limitations)). A room whose deletion fails with an error of the room
  itself (such as `room.not_empty` or `object.frozen`) makes the call answer
  `tpl.upgrade_object_failed` with a `next` whose `skip` names the room; the call with that
  `next` keeps it (counted in `kept`), without a failure mark and without counting towards a
  systemic stop. If the carrier lacks a right (`rights.denied`), the step stops and the call
  reports it; `order.retry` and `module.…` are passed on unchanged as well.
- `marks.tasked`: marks of 0.2 that got their task in this call.
- `jobs.left`, `jobs.frozen`, `jobs.marked` (last answer only): the jobs still there, those of
  them that are frozen, and the failure marks of the step `jobs`, each counted up to 1000; above,
  `jobs.more: true`. `jobType` is `"free"` when all three are 0, else `"held"`. `"free"` in the
  last answer of a full run is the proof, per tenant, that a later version may remove the type
  `tpl:Job`.
- `renderingRooms` (last answer only): the rooms where documents with `tpl:Rendering` lie, with
  the number of waiting (`open`) and failed ones; at most 1000 documents are read and 50 rooms
  named, above that `more: true`. These are the rooms where the tenant assigns `tpl:issuer`.
- `failed`, `failedIds` (at most 50): objects passed over in this call. In the last answer
  (without `more`) they are the totals of the failure marks in the tenant.
- `failures`: marks written (`marked`) and deleted (`cleared`) in this call, and objects passed
  over without a mark (`unmarked`, listed in `unmarkedIds`).
- `more` and `next`: there is more; call again with `{"next": …}`. The last answer has neither.

**A failing object.** A write that fails aborts the whole call: the kernel has no savepoints
and rolls back everything the call wrote. The call answers `tpl.upgrade_object_failed` (409)
with `params.id`, `params.step`, `params.cause` (the kernel's error id and the start of its
description) and `params.next`: the start of the failed call with the object in `skip`.
Calling again with that `next` passes the object over, writes a mark `tpl:UpgradeFailure`
(`objectId`, `step`, `cause`) with its task and goes on. Later runs pass a marked object over
without trying it, until a run with `retryFailed` deletes the marks. So an object is marked
only after a real failed attempt. If writing the mark fails too, the answer is
`tpl.upgrade_mark_failed` (409) with a `next` in which the entry is `unmarked`; with that
`next` the object is passed over without a mark (and tried again by the next run).

Kernel errors that are not about one object are passed on unchanged and never lead to a mark:
`order.retry` (the room tree is locked by a concurrent call), `module.…` (for example
`module.upgrade_pending`, `module.timeout`), `rights.denied`, `placement.denied`,
`placement.no_target`, `room.…`, `grant.…` and `config.…`. Repeat the call with the same
`next` once the cause is gone. If objects fail three times with the same error id in one run,
the run stops with `tpl.upgrade_systemic` (409, `params.cause`, `params.count`) and nothing of
that call is written: the cause is likely not one object. `lock.held` does not count toward
this: a held lock is a matter of one object, which is marked. After `tpl.upgrade_systemic`,
fix the cause, then run again without `next` and without `retryFailed`; marked objects are
passed over, the rest is tried. Use `retryFailed` only to retry the marked objects. Moving
runs takes the room-tree lock as `startRun` does, so bring the stock over when the tenant is
quiet.

## Filters and aspects

Named filters:

| Filter | Type | Condition |
|---|---|---|
| `@tpl:openRenderings` | `tpl:Rendering` | `state = 'open' and worker = 'templates' and _frozen = false` |
| `@tpl:openOfficeRenderings` | `tpl:Rendering` | `state = 'open' and worker = 'templates-office' and _frozen = false` |
| `@tpl:openLatexRenderings` | `tpl:Rendering` | `state = 'open' and worker = 'templates-latex' and _frozen = false` |
| `@tpl:failedRenderings` | `tpl:Rendering` | `state = 'failed'` |
| `@tpl:activeTemplates` | `tpl:Template` | `status = 'active'` |

`@tpl:openRenderings` is the work list of drones that run the worker `templates` (Typst, and
DOCX or ODT without LibreOffice). `@tpl:openOfficeRenderings` is the work list of drones that
run `templates-office` (DOCX or ODT to PDF with LibreOffice). `@tpl:openLatexRenderings` is the
work list of drones that run `templates-latex` (LaTeX to PDF with pdfLaTeX). A waiting document
is in exactly one of them; a frozen one in none.

`@tpl:failedRenderings` lists the failed documents. A filter shows only what the caller reads:
a steward gets the failed documents of the rooms the profile is assigned at.

Aspects:

- `templates`: templates grouped by `kind`, then `status`. A template shows its file, the
  texts as `sample.json` and `description.md`, its assets as a folder and, as a tab
  `renderings`, the documents made from it that wait or have failed (`state`, `requestedAt`,
  `errorId`). The tab is filled only for someone who reads `tpl:Rendering`.
- `runs`: the runs. A run shows `filter`, `requestedAt`, `total`, the name of its template and
  its documents as a tab. It shows no counters: the progress comes from
  [`runState`](#runstate).
- `renderings`: the documents that wait or have failed, grouped by `state`, then `errorId`. A
  node shows `state`, `requestedAt`, `attempts`, `errorId` and the name of the template, and
  the texts as `data.json` and `error.txt`.

## Pages

The module brings three pages for the browser frame (kernel 0.12.1 or later) and templates for
the nodes of its aspects. Who sees a page is a matter of visibility; every call a page makes is
checked by the server with the caller's rights. Someone who holds only `tpl:user` sees no page
of the module.

| Page | Level | Title | Listed for |
|---|---|---|---|
| `main` | `work` | Maintain templates | whoever may write `tpl:Template` in the room `tpl` (`tpl:author`) |
| `renderings` | `work` | Handle failed documents | holders of `tpl:steward` at any room, guardians and tenant administrators |
| `config` | `moduleadmin` | Template settings | whoever may write `tpl:Config` in the room `tpl` (`tpl:admin`, tenant administrators) |

**Maintain templates** lists every template the caller reads (`GET /v1/types/tpl:Template/objects`
and a batch read), grouped by status (`draft`, `active`, `retired`, the last folded), with a
filter over the name. A row opens the template's node in the aspect `templates`; the node is
found with `POST /v1/aspects/tpl:templates/locate` when the row is clicked. Templates are
created and their attributes (also `status`) changed in the frame's object forms. In the node of
a template the component `<tpl-template-files>` works with its files:

- **Template file:** set or replace it. The file goes up with an upload token
  (`POST /v1/upload-tokens`, then the upload address) and is attached in one order with the
  operation `content` against the version read, which also sets the file name and the media
  type. So it gives a new template its first file and changes the format. The extension decides
  the media type: `.typ`, `.docx`, `.odt`, `.tex`; another file is not sent. If the picked or the
  stored file does not fit `engine`, the page says so (and sends the file anyway: change `engine`
  in the form). A ticket an order did not use is released.
- **Sample data and description:** replace `sample.json` (checked as JSON first) and
  `description.md` with `PUT /v1/aspects/tpl:templates/file`.
- **Assets:** add a file into the folder `assets` (`POST /v1/aspects/tpl:templates/drop`). The page
  first reads the `name` of the template's assets and does not send a file whose name is taken
  (compared exactly, case matters) or is `template`: the same rule by which `request` refuses a
  template. Assets are replaced, deleted and renamed through the API.
- A file that is there already is replaced only after a question.

**Handle failed documents** lists the failed documents the caller reads, through the named
filter (`GET /v1/types/tpl:Rendering/objects?where=@tpl:failedRenderings`, 200 per page, read on
until an empty page) and a batch read with references (50 per call). It shows only attributes of
`tpl:Rendering`: when it was requested, the attempts, the error id and the beginning of the id.
It never shows the title of a document, which the steward usually does not read. The documents
are grouped by template (with its status, and a hint when it is not active, because `retry`
refuses then) and by error id; documents whose template the caller cannot read form a group of
their own.

- **Details** open in the row: the error text, a button that downloads the data
  (`data.json`, read through the frame's authenticated `api`), the address of the document on
  this page and the buttons for this document.
- **Retry** and **Discard** act on the selection (one, a group, all loaded), 50 documents per
  call, one call after the other, each with its own `Idempotency-Key`. `discard` asks first.
  The result names what was retried, deleted and released (a document someone put a file into
  stays) and each refusal with its text; for `tpl.no_data` the page says to discard the
  document, whoever needs it asks for it again. If a call fails as a whole (for example
  `lock.held`), the page stops, keeps the documents not yet handled selected and marks the
  document the error names.
- Opened for a node (`#p=tpl/renderings&a=tpl:renderings&n=<node>`), the page pins that
  document on top and opens it.
- The page offers no `request`: that reads the data again with the rights of the caller.

**Template settings** (transitional: it goes when the kernel's shared settings page shows a
module's configuration to whoever may write it) edits `dataOperations` of `tpl:Config`, one
operation per line; it takes only names `ns:…Data` of another module, the operations a data rule
may name. It reads `GET /v1/modules/tpl/config` and writes with an order: an `update` against the
version read, or, where there is no configuration yet, a `create` of `tpl:Config` in the room
`tpl`. When someone else wrote meanwhile (`version.changed`, `config.exists`), it shows their
state and keeps the input.

**Node templates.** The node of a template shows `kind`, `engine`, `output`, `forType`, its
status and `<tpl-template-files>`; the node of a document in the aspect `renderings` shows its
state, `requested`, `attempts`, `error`, `template` and `<tpl-resolve>` ("Retry" for a failed
document, "Discard" for a waiting or failed one, after a question); the node of a run shows
`<tpl-run-progress>`, which counts with `runState` when asked (at most ten calls in one go).

**Signals.** A failed document carries the signal class `error`, a draft template `draft`, a
retired one `neutral`; waiting documents and active templates carry none. The page shows them
as `<base-signal>` with the text inside.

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

Objects the caller cannot read are left out. A reference end the object does not have is
not an error: it gives `null`, or `[]` with `end[]`. An end with more than 100 objects is
a limit of the processing: the document is created in the state `failed`, with the `errorId`
`tpl.too_many_objects` (see [`request`](#request)). Use an operation for long lists.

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

The operation of another module is called in the caller's identity, with the rights of
the person who asks for the document. `params` is optional and must be a JSON object.

Two conditions hold for `op`:

- The name has the form `ns:…Data`: an operation of another module, not of `tpl`, whose
  name ends in `Data` and is longer than that, for example `sales:invoiceData`. Other
  names are refused with `tpl.bad_data_rule`.
- The operation is on the tenant's allow-list: it is listed in `dataOperations` of the
  tenant's `tpl:Config`. Otherwise `request` and `startRun` answer 422
  `tpl.operation_not_allowed`. Without a configuration no data operation is allowed. The
  list is read by the module's carrier, at each request. Until `upgradeStock` has moved
  them, the `dataOperations` of the `tpl:Settings` objects of 0.2 count as well (at most 10
  are read), so that no operation stops being allowed between the upgrade and that step.

The module cannot tell what an operation does. The allow-list is the tenant's decision
that an operation is fit to run with the requester's rights; the people with the profile
`tpl:admin` keep it.

In the parameters, at any depth:

- the string `"$id"` is replaced by the id of the first object (or `null` without objects);
- the string `"$ids"` is replaced by the list of all object ids of the request.

For a request about `I`, the call above is `sales:invoiceData` with
`{"invoice": "I", "all": ["I"]}`. The answer must be a JSON object; it becomes the data.

A rule with `op` takes only `op` and `params`. A rule without `op` takes only `follow`.
Any other key is refused with `tpl.bad_data_rule`.

### Several objects

A document can concern several objects. Without `op`, the data are then
`{"items": [...]}` with one entry per object, each read as described above. Without any
object the data are `{}`.

### Rights, storage and hash

- The data are read with the rights of the person asking, at the time of the request.
  What that person cannot read is not in the data.
- The data are stored on the document, as the text `tpl:renderingData` of its part
  `tpl:Rendering`. The drone renders from this text. It does not read the objects again.
- The text is read only by whoever reads the part: the drone (`tpl:renderer`) and the
  steward in the rooms the profile is assigned at. Whoever reads the document alone does not
  read it. It is left out of `grep` and of the full-text search.
- The text ends when the document is made (`store`) or discarded. On a failed document it stays, so that `retry` can repeat it.
  Once the document is made only the hash stays, in `tpl:Generated`.
- The text is the JSON with object keys in sorted order and no extra white space. Equal
  data give equal text.
- `dataHash` is `sha256:` followed by the hex SHA-256 of this text. The same data give the
  same hash on any day.
- A data text larger than 4 MiB is not stored: the document is created in the state
  `failed`, with the `errorId` `tpl.data_too_large` and without data (see
  [`request`](#request)).

The document lies in one room, the room of the first object. With `follow`, with an
operation or with several objects, the data can come from objects in other rooms. These
data then land in the target room, where everyone who reads the room sees the document.
The module does not narrow this. The template author scopes the data rule so that a
document holds only what belongs in the room it goes to.

### The template hash

A document is made from the template as it was at the request. The rendering records that state as
`templateHash`: `sha256:` followed by the hex SHA-256 of a text. The hash covers only what
decides the rendering:

- the `sha256` of the template's file, as the kernel gives it in the object view;
- the attributes `engine`, `output`, `pdfRoute`, `pdfStandard` and `locale`, and
  `eInvoice` when it is set;
- for each asset: its `name` and the `sha256` of its file.

The text is written as lines in a fixed order, joined by line feeds, so the hash does not
depend on how JSON keys are ordered:

```
tpl-template-v1
file <sha256 of the template file>
engine <value>
output <value>
pdfRoute <value>
pdfStandard <value>
locale <value>
eInvoice <value>
asset "<name>" <sha256 of the asset file>
```

The `eInvoice` line is written only when the attribute is set and not blank. So the hash
of a template without it is the same as before the attribute existed.

There is one `asset` line per asset, sorted by name. An asset without a name counts with
the name `""`.

The attribute values are the effective ones. An attribute that is not set counts as its
default: `engine` `typst`, `output` `pdf`, `pdfRoute` `office`, `locale` `de-DE`; an unset
`pdfStandard` is empty. So setting a default explicitly changes nothing and does not fail
waiting documents.

`renderInput` and `store` compute the hash again and compare. If it differs, they answer 409
`tpl.template_changed`. A new template file, a change of one of the five attributes, and
an added, removed, renamed or replaced asset change the hash.

Everything else does not count. Renaming or retiring a template, or changing its
`titlePattern`, `dataRule`, `kind`, `forType` or texts, does not fail waiting documents.
`retry` takes the template as it is now and records its new hash.

The object version of the template cannot be used for this. The kernel moves the version
also when a document is linked to the template, so every request would look like a change.

### E-invoices

A template with `eInvoice` makes invoices with an embedded electronic invoice. The worker
`templates` then reads the invoice from the document's data, computes its amounts and writes
the XML. So the data of such a template are not free: the data rule must deliver the
fixed invoice form, with `invoice`, `seller`, `buyer`, `lines` and optionally `payment`.
The form, the computed fields (`lines[].total`, `totals`) and the rules are described in
[README.md](README.md#e-invoices-factur-x--zugferd).

- The default rule and `follow` give the attributes of objects under their own names.
  They fit only if the objects happen to have that form. In general an operation (`op`)
  of the module that owns the invoices builds it.
- The amounts are computed by the worker, not taken from the data. Amounts the data give
  must agree with the computed ones.
- The data pass through JSON. A JSON number with more than 15 significant digits is
  refused by the worker; an operation that delivers large or long amounts sends them as
  text.
- The module does not check the data against the invoice form at the request. Data that
  do not fit fail at the drone, with an error id `einvoice.…` reported through `fail`.
- The invoice number is at `invoice.number`. A `titlePattern` reaches it with a path, for
  example `Rechnung {invoice.number}`.

### The title pattern

`titlePattern` gives the title of the document. `{field}` is replaced by
the top-level field of the data with that name. `{a.b}` and `{a.b.c}` follow a path of
object keys, for example `{invoice.number}`. A path has at most three keys; a deeper one
gives nothing. White space around the whole name inside the braces is ignored:

- a string or a number is inserted;
- a missing field or any other value gives nothing;
- a `{` without a closing `}` stays as it is.

Runs of white space become one space, and the title is cut to 200 characters. A template
without `titlePattern` uses its `name`.

The title is set when the document is created, and a document needs one. A `titlePattern`
that is blank, or whose result is empty, gives the template's `name`; if that is blank too,
the title is `Document`. The parameter `title` of `request` goes before all of them.

| Pattern | Data | Title |
|---|---|---|
| `Rechnung {number}` | `{"number": "R-1"}` | `Rechnung R-1` |
| `{n}. Mahnung {missing} {o}` | `{"n": 3, "o": {}}` | `3. Mahnung` |
| `offen {` | any | `offen {` |
| `Rechnung {invoice.number}` | `{"invoice": {"number": "R-1"}}` | `Rechnung R-1` |
| `{a.b.c.d}` | `{"a": {"b": {"c": {"d": "x"}}}}` | empty: the path is too deep |

## Operations for people

This section is the contract for callers: `request`, `startRun`, `state`, `runState`, `retry`
and `discard`. The contract for drones is a section of its own,
[The drone contract](#the-drone-contract). Operations are called as `tpl:request`,
`tpl:startRun` and so on.

`request` writes in an order of the caller, with the caller's own rights. Every other operation
acts as the module's carrier: it checks with the caller's identity, then reads and writes as the
carrier. The kernel has no savepoints: an order that fails aborts the whole
operation, also if the module caught the error. So every operation reads and checks first and
writes last, and a partial answer (`skipped`, `failed`, `refused`) only ever names what a
check found, never a write that failed.

`request` and `startRun` run these checks in the caller's identity before anything is written:

1. The template can be read and is a `tpl:Template`. Otherwise `tpl.not_found`.
2. The template has the status `active`. A template in another status can be used only by
   someone who may write it. Otherwise `tpl.template_inactive`.
3. The template has content. Otherwise `tpl.no_content`.
4. The `dataRule` is valid. Otherwise `tpl.bad_data_rule`.
5. A data operation named in the rule is on the tenant's allow-list. Otherwise
   `tpl.operation_not_allowed`. The list is `dataOperations` of `tpl:Config`, joined with
   those of `tpl:Settings` objects of 0.2 as long as `upgradeStock` has not moved them.
6. The template has at most 100 assets. Otherwise `tpl.too_many_assets`.
7. Every asset of the template can be read and has a name that is set, unique among the
   assets and not `template`. Otherwise `tpl.bad_asset`. This is checked here so that a
   drone never takes a document it cannot render.
8. The template's `engine` can write its `output`: `typst` and `latex` write `pdf`, `docx`
   writes `docx` or `pdf`, `odt` writes `odt` or `pdf`, and `odt` to `pdf` not with `pdfRoute`
   `worker`. Otherwise `tpl.bad_template`.
9. The template's `pdfStandard`, if set, can be written on its route. Otherwise
   `tpl.bad_template`. A standard the worker cannot write would otherwise fail every document
   later, at the drone.

   | Route | Allowed `pdfStandard` |
   |---|---|
   | Worker `templates-office` (LibreOffice) | none, `a-1b`, `a-2b`, `a-3b` |
   | Worker `templates-latex` (pdfLaTeX) | none, `a-2b`, `a-3b` |
   | Worker `templates`, `docx` to `pdf` (`pdfRoute` `worker`) | none, `a-2b` |
   | Worker `templates`, every other template | none, `a-1b`, `a-2b`, `a-2u`, `a-2a`, `a-3b`, `a-3u`, `a-3a`, `a-4`, `ua-1` |

   The value is compared exactly, in lower case. `A-3b` is refused here, although the
   Typst engine itself reads standards in any case.

10. `eInvoice`, if set, names a known profile (`factur-x-en16931` or `factur-x-basic`),
    the template has `engine` `typst` and `output` `pdf`, and its `pdfStandard` is empty or
    exactly `a-3b` in lower case. Otherwise `tpl.bad_template`.
11. `documentDate`, if given, is a calendar date `YYYY-MM-DD`. Otherwise `tpl.bad_params`.
12. Every object can be read. Otherwise `tpl.not_found`.
13. If the template has a `forType`, every object carries that type. Otherwise
    `tpl.wrong_type`. An empty or blank `forType` means any type.
14. The caller may create a `dms:Document` with `tpl:Rendering` where the document goes
    (`may(room, "create@dms:Document+tpl:Rendering")`, see
    [Who may ask for a document](#who-may-ask-for-a-document)). Otherwise
    `tpl.no_target_rights`; for an object in several rooms possibly
    `tpl.target_ambiguous` (see [Where the document goes](#where-the-document-goes)).

**Refused are only rights, target and form**, and a template that cannot be used (checks 1 to
10). **A limit of the processing does not refuse a request.** If the data are larger than
4 MiB (`tpl.data_too_large`), or a followed reference end holds more than 100 objects
(`tpl.too_many_objects`), the document is created all the same, in the state `failed`: with
`errorId`, the error text and the task for the role `tpl:steward`, with `attempts` `0`,
without data and without `dataHash`. The request was valid; someone responsible decides what
becomes of it. `retry` cannot repeat such a document (`tpl.no_data`): it is discarded, and
whoever needs it asks for a new one once the data rule or the data fit.

Both operations also choose the worker here. A template with `engine` `latex` gets
`templates-latex`. A template with `engine` `docx` or `odt` and `output` `pdf` gets
`templates-office`, unless its `pdfRoute` is `worker`. Every other template gets
`templates`.

| `engine` | `output` | `pdfRoute` | Worker |
|---|---|---|---|
| `typst` | `pdf` | any | `templates` |
| `docx` | `docx` | any | `templates` |
| `docx` | `pdf` | not set or `office` | `templates-office` |
| `docx` | `pdf` | `worker` | `templates` |
| `odt` | `odt` | any | `templates` |
| `odt` | `pdf` | not set or `office` | `templates-office` |
| `odt` | `pdf` | `worker` | refused: `tpl.bad_template` |
| `latex` | `pdf` | any | `templates-latex` |

`docx` to `pdf` with `pdfRoute` `worker` needs a worker `templates` built with the feature
`docx-pdf`. The default build does not have it. The request cannot know the drone's build
and accepts the template; a drone with the default build then fails every such document with
`worker.bad_task`.

Check 14 exists because of where the document goes. The document is created in a room of
the first object. It will hold data read with the caller's rights, and everyone who reads that
room can see it. So only someone who could file a document there, and holds `tpl:issuer` there,
may ask for one. A request without objects targets the module room `tpl`, with the same check.

### `request`

Creates one document, waiting for its rendering.

| Parameter | Type | Meaning |
|---|---|---|
| `template` | string, required | Id of the template |
| `object` | string, optional | Id of the object the document is about |
| `objects` | list of strings, optional | Ids of several objects; duplicates are dropped |
| `data` | object, optional | The data of the document, given by the caller. The template's data rule is then not applied and no data operation runs; `object` and `objects` only name what the document concerns. Not a JSON object: `tpl.bad_params`. The template is checked as without `data`: a data operation it names must still be allowed in the tenant (`tpl.operation_not_allowed`) |
| `room` | string, optional | Id of the room the document goes to, instead of the room of the first object. The caller must be able to create it there; otherwise `tpl.no_target_rights` |
| `title` | string, optional | Title instead of the one from `titlePattern`; trimmed and cut to 200 characters. A blank one is ignored |
| `documentDate` | string, optional | Date of the document, `YYYY-MM-DD`. Default: the UTC day of the request |
| `mark` | object, optional | The part type of the module that asks, attached in the same order, see [The mark of a requesting module](#the-mark-of-a-requesting-module) |

`object`, if given and not already in `objects`, is put first. Without `room`, the first object
decides the target room. `object` and `objects` together may name at most 50 objects; more give
`tpl.too_many_objects`.

Request and answer:

```json
{ "template": "T", "object": "I" }
```

```json
{ "document": "D", "title": "Rechnung R-1", "dataHash": "sha256:…", "state": "open" }
```

`document` is the id of the `dms:Document`. `state` is `open`, or `failed` if a limit of the
processing was reached; `dataHash` is then `null`. `title` is always set (see
[The title pattern](#the-title-pattern)).

`request` has no check of its own against a repeated call: a second call creates a second
document. A client that may send the call again after a lost answer must therefore send the
kernel's header `Idempotency-Key` (see [Repeating a call](#repeating-a-call)).

What the operation writes, in one order of the caller, with the caller's own rights: one
`create` of an object that carries `dms:Document` (`title`, `documentDate`), `tpl:Rendering`
(`state`, `worker`, `requestedAt`, `templateHash`, `dataHash`, `attempts` `0`) and, with `mark`,
the mark's type with its values, in the target room; the links to the template, to the caller
(`requestedBy`), to each object (`dms:Document.concerns`) and those of the mark; and the data as
the text `tpl:renderingData`. The document is not created first and the part attached later:
there is no moment in which it exists without `tpl:Rendering`. The hooks of the kernel run on
that order as on any other, `checkRendering` of this module included.

A document that fails at the request (a limit of the processing) is created by the caller in the
state `failed`, with the text `tpl:renderingError` instead of the data. Its task for the role
`tpl:steward` is attached by the carrier, in a second order of the same operation, because the
caller may not attach it. Both orders hold together or not at all.

`request` with a parameter `document` (asking again for a failed document, up to 0.3) is gone:
it answers `tpl.bad_params` and points to `tpl:retry`, or to `tpl:discard` and a new request.

Errors: `tpl.bad_params`, `tpl.not_found`, `tpl.template_inactive`, `tpl.no_content`,
`tpl.bad_data_rule`, `tpl.operation_not_allowed`, `tpl.too_many_assets`, `tpl.bad_asset`,
`tpl.bad_template`, `tpl.too_many_objects` (more than 50 ids), `tpl.wrong_type`,
`tpl.no_target_rights`, `tpl.target_ambiguous`, `tpl.no_module_room`, `tpl.order_result`,
and those of `checkRendering` (see [Hooks](#hooks)). Errors of the kernel and of the data
operation are passed on: if the data operation fails, the kernel aborts the whole order and the
request is refused with that error. So are the kernel's errors on the mark (for example
`rights.denied` when the caller may not attach it, or an error of the mark module's hooks).

### `startRun`

Creates one document per object of a query, held by a run. Each document concerns one object.

| Parameter | Type | Meaning |
|---|---|---|
| `template` | string, required | Id of the template |
| `type` | string, required | Type of the objects, for example `sales:Invoice` |
| `filter` | string | Name of a filter, `ns:name`. Leading `@` are stripped and one is added, so `sales:overdue` and `@sales:overdue` are the same condition |
| `where` | string | A filter expression |
| `limit` | integer 1 to 50, optional | Objects per call; default 50 |
| `after` | string, optional | Continue after this object id. With `run`, it must equal the run's `cursor` |
| `run` | string, optional | Id of a run to continue |
| `documentDate` | string, optional | Date of the documents, `YYYY-MM-DD`. Default: the UTC day of the call |

Exactly one of `filter` and `where` must be given.

The query runs in the caller's identity, so the run covers only objects the caller may
read. For each object of the page, the operation checks the type (`forType`) and the
target room, reads the data and prepares a document as `request` does. The answer sorts the
objects of the page three ways:

- `documents`: the ids of all documents this call created, the failed ones included.
- `failed`: `{object, document, errorId}` for each document created in the state `failed`,
  because a limit of the processing was reached (`tpl.data_too_large`,
  `tpl.too_many_objects`). These documents are in `documents` too and count in `total`.
- `skipped`: `{object, errorId}` for each object a check refused: `tpl.not_found`,
  `tpl.wrong_type`, `tpl.no_target_rights`, `tpl.target_ambiguous`. Nothing is created for
  it. `errorId` is `null` if the error has no id.

A data rule with `op` is different. If the data operation fails for one object, or does
not answer a JSON object, the whole call fails with that error. Nothing is skipped and
nothing is written. The reason is the kernel: a failed call of an operation aborts the
whole order, even if the module caught the error.

Request and answer (the data of `I1` are too large; the caller may not file documents in the
room of `I2`):

```json
{ "template": "T", "type": "sales:Invoice", "filter": "sales:overdue" }
```

```json
{
  "run": "RUN",
  "documents": ["D0", "D1"],
  "failed": [ { "object": "I1", "document": "D1", "errorId": "tpl.data_too_large" } ],
  "skipped": [ { "object": "I2", "errorId": "tpl.no_target_rights" } ],
  "next": null
}
```

Paging: one call handles one page of the query. `next` is the query's key for the next
page, or `null` at the end. To continue, call again with the same `template`, `type` and
condition, with `after` set to `next` and `run` set to the run's id. Without `run`, each
call creates a new run.

Each page of a run is taken once. The run keeps the `next` of its last call as `cursor`.
A call with `run` must give `after` equal to that cursor. Otherwise it answers 409
`tpl.run_cursor`: the page was taken already, or it is not the next one. The error's
`params.cursor` names the cursor. So a repeated call after a lost answer cannot create the
documents of a page twice.

This protects a continuation only. A first call, without `run`, has no cursor to compare
against: repeated, it creates a second run with the same documents. And a repeated
continuation answers `tpl.run_cursor`, not the lost answer. A client that may send a first
call again must therefore send the kernel's header `Idempotency-Key` with it, and should send
it with each continuation too (see [Repeating a call](#repeating-a-call)). The repeat then
gets the first answer.

When a call takes the last page (`next` is `null`), the run's cursor becomes `!complete`.
A complete run cannot be continued: every further call with that `run` answers
`tpl.run_cursor`. Start a new run for new objects.

A run can be continued only by the caller who started it, with the same template and the
same condition. The condition must be exactly the text stored in the run's `filter`: a
`where` expression is compared literally, character by character. Any other call with
`run` answers `tpl.not_found`. The order of a continuation is valid only if the run still
has the version the operation read (`expectVersions`), so two continuations at the same
time cannot lose a `total`. A `discard` of one of the run's documents ends a link of the run
and so changes its version too: a `startRun` for the same run at that moment answers the
kernel's `version.changed`; repeat the page.

A new run is created in the caller's request room (see [Request rooms](#request-rooms)) with
the condition in `filter` (a filter name is stored with a leading `@`). Each call links the
documents it created to the run (`renderedDocuments`) and adds their number to `total`. Skipped
objects are not counted.

A call without `run` whose page yields no document creates no run and does no room work. It
answers `"run": null`:

```json
{ "run": null, "documents": [], "failed": [], "skipped": [], "next": null }
```

A call with `run` whose page yields no document creates none, but it still moves the run's
`cursor` to `next`, so that the page is not taken again. It answers that run's id and an
empty `documents`.

All documents of a page are created in one order. Each of them runs the hooks of `dms`, and
each failed one the check of `tasks`. Lower `limit` if a page comes near the kernel's time
limit for an operation (see [Known limitations](#known-limitations)).

Errors: `tpl.bad_params` (missing `template` or `type`, both or neither of `filter` and
`where`, `limit` out of range, `documentDate` not a date), `tpl.not_found` (template or
run), `tpl.run_cursor`, `tpl.template_inactive`, `tpl.no_content`, `tpl.bad_data_rule`,
`tpl.operation_not_allowed`, `tpl.too_many_assets`, `tpl.bad_asset`, `tpl.bad_template`,
`tpl.requester_reserved`, `tpl.no_module_room`, `tpl.order_result`. Errors of the kernel, for
example of the query or `order.retry`, and of the data operation are passed on.

### `state`

Tells how far one document is.

```json
{ "document": "D" }
```

```json
{
  "state": "failed",
  "attempts": 3,
  "requestedAt": "2026-12-20T09:15:00Z",
  "errorId": "template.compile_failed",
  "template": "T",
  "frozen": false
}
```

| Field | Meaning |
|---|---|
| `state` | `open` or `failed`: the document carries `tpl:Rendering` in that state. `done`: it carries `tpl:Generated`. `none`: neither; it was not made from a template |
| `attempts`, `requestedAt` | only for `open` and `failed` |
| `errorId` | only if a failure was reported |
| `template` | the id of the template; not for `none` |
| `frozen` | whether the document is frozen |

The operation is for everyone who may read the part `dms:Document` of the document; otherwise
it answers `tpl.not_found`. Reading the object is not enough: someone who reads only a task on
it learns nothing here. The carrier reads; the answer holds neither the data nor the error
text. A task on the document, whoever attached it, does not change the answer.

Errors: `tpl.bad_params`, `tpl.not_found`.

### `runState`

Tells how far a run is.

```json
{ "run": "RUN" }
```

```json
{ "total": 120, "open": 4, "failed": 1, "done": 112, "released": 1, "gone": 2, "next": null }
```

| Field | Meaning |
|---|---|
| `total` | the run's `total`: the documents it created |
| `open`, `failed` | documents of this page that carry `tpl:Rendering` in that state |
| `done` | documents of this page that carry `tpl:Generated` |
| `released` | documents of this page someone put a file into: still linked, without `tpl:Rendering` and `tpl:Generated` |
| `gone` | only in the last answer: `total` minus the documents still linked to the run, that is the deleted ones |
| `next` | where the next page starts, or `null` |

One call counts at most 500 documents of the run. If the run has more, `next` is set: call
again with `{"run": …, "after": <next>}` and add the numbers up. `after` must be the `next` of
the previous answer (`tpl.bad_params` otherwise).

`next` is a position in the run's list of documents. Pages are counted exactly only while no
document of the run is deleted between two calls: a document deleted in between (by `discard`,
for example) moves the later ones up, so one of them may be counted twice or not at all. For
exact numbers count again from the start once nothing is being deleted; `gone` counts deleted
documents in any case.

The operation is for whoever reads the run; otherwise it answers `tpl.not_found`. The carrier
counts, because the owner of a run does not read the part `tpl:Rendering` of its documents.

Errors: `tpl.bad_params`, `tpl.not_found`.

### `retry` and `discard`

End failed documents. `retry` puts a failed document back into the work list, with the data
of its request and the template as it is now; the usual occasion is a corrected template.
`discard` deletes a document that waits or has failed.

| Parameter | Type | Meaning |
|---|---|---|
| `document` | string | Id of one document |
| `documents` | list of strings | Ids of several documents; duplicates are dropped |

At least one document must be given, at most 50 (`tpl.too_many_objects`).

```json
{ "documents": ["D1", "D2", "D3"] }
```

```json
{ "retried": ["D1", "D3"], "refused": [ { "document": "D2", "errorId": "tpl.no_data" } ] }
```

`discard` answers `{discarded, released, refused}` in the same form; `released` lists the
documents someone put a file into, which stay (see below).

Both check every document first and write after that. `refused` names what a check refused;
the other documents are handled. If a write then fails at the kernel (for example
`lock.held` or `version.changed`), the whole call fails with that error and nothing is
written; repeat it, if need be without the document the error names.

Checks for both, per document:

| Check | `refused` with |
|---|---|
| The caller may create `tpl:Resolve` on the document (the role `tpl:steward` in its room). The kernel answers "may not" as well when the document carries no `tpl:Rendering`, so a made document or one the steward does not reach is refused the same way. `discard` also accepts the account that asked for the document (`requestedBy`), if it reads the part `dms:Document` | `tpl.not_found` |
| The document is not frozen | `tpl.document_frozen` |
| `retry` only: the document has no content | `tpl.content_present` |

`retry`, in addition:

- the rendering is `failed`; an open one is refused with `tpl.rendering_open`;
- the data are still there; a document that failed at the request holds none and is refused
  with `tpl.no_data` (discard it; whoever needs it asks for a new one);
- the template can be used and is active, checked as the carrier with the checks of
  `request`; otherwise refused with that error id.

It then writes, one order per document: `templateHash` and `worker` of the template as it is
now, `state` `open`, `attempts` `0`, no `errorId`; the error text ended; marker types attached
by mistake taken off; the module's task taken off (or left as it is, where other tasks link to
it, see [Tasks](#tasks)). The data stay those of the request.

`discard`, in addition: a document someone put a file into is not deleted. The file ended its
rendering; the document is theirs now. `discard` takes off only the module's parts, in one
order: the texts of `tpl:Rendering`, its links `template` and `requestedBy`, marker types
attached by mistake, `tpl:Rendering`, and the module's own task. A task of someone else stays.
The document is listed in `released`.

Any other document is deleted, in a fixed order, after every check:

1. **First the module's own link.** If a run holds the document (its end `templateRun`), the
   carrier ends that link at the run (`unlink`, end `renderedDocuments`).
2. **Then the document is deleted**, with the rendering and the module's task: by the carrier if
   it may delete every type of the document; otherwise by the caller, with its own rights, if it
   may (a document with the mark of a module whose type the carrier may not delete); otherwise
   the document is refused with `tpl.foreign_type`, whose hint names both ways out (give the
   carrier `delete` on that type, or take the type off first). Who deletes is decided before the
   first write; an error of the kernel in that check fails the whole call. The caller's way
   needs `delete` on every type of the document, `tpl:Rendering` included, which nobody but the
   carrier should hold; in practice such a document is refused (see
   [Known limitations](#known-limitations)).

When the carrier deletes, unlink and delete are one order, valid only for the versions of the
document and the run that were read. A run is guarded only in the first order of the call that
touches it (ending a link changes the run's version), so several documents of one run, or a
document several runs hold, are discarded in one call. When the caller deletes, there are two orders in this
order: the carrier's unlink (with those versions), then the caller's delete, valid only for the
version of the document after the first. If either fails, the whole call fails: nothing is
written, and the run's link stands again. `runState` counts the document as `gone` afterwards.

References of other objects to the document are not checked: the kernel ends them when it deletes
the document (see [Known limitations](#known-limitations)).

- `discard` takes open documents too. Nobody can delete a waiting document by hand (see
  [The states of a document](#the-states-of-a-document)), so one that hangs would otherwise
  stay for ever.
- If a drone holds the document locked, the delete answers the kernel's `lock.held` and the
  whole call fails. The module cannot see or break a lock of someone else, so there is no
  `force`. Repeat the call when the lock has run out, or leave the document out; whoever may
  grant rights can break the lock through the kernel.

Errors: `tpl.bad_params` (no document given), `tpl.too_many_objects`. Everything else is in
`refused` or an error of the kernel.

### Repeating a call

The operations of this module are called through `POST /v1/modules/tpl/ops/{op}`. The
kernel takes a header `Idempotency-Key` on that endpoint, and the callers of this module
must use it where a repeated call would otherwise run twice:

| Call | Without the header, a repeat | Header |
|---|---|---|
| `request` | creates a second document | required for a call that may be repeated |
| `startRun` without `run` | creates a second run | required for a call that may be repeated |
| `startRun` with `run` | answers `tpl.run_cursor` instead of the lost answer | recommended |
| `state`, `runState` | answer the same | not needed |
| `retry` | lists the document in `refused` with `tpl.rendering_open` | recommended |
| `discard` | finds the document no more | recommended |
| `renderInput` | answers the same | not needed |
| `store` | answers `tpl.not_found`: the rendering part is gone | required |
| `fail` | adds one more to `attempts`, or answers `tpl.rendering_closed` | required |

A drone sends the header with every `store` and every `fail`. The module cannot enforce
that. After a `store` the drone reads nothing of the document any more: the only part it
reads is taken off, and it can no longer prove its role there. The operation therefore cannot
answer "already stored" to a repeat; it would have to tell that to anyone who names an id.
The kernel's stored answer does it instead.

How the kernel treats the header:

- The key has 1 to 255 visible characters, for example a UUID. Keys belong to the account.
- The first request with a key runs. A repeat with the same key, the same operation and
  the same body returns the stored answer with the header `Idempotent-Replay: true` and
  writes nothing. The answer is stored in the same transaction as the data, so a repeat
  after a crash or a lost connection finds it.
- The same key with another operation or another body is 409 `idempotency.conflict`. A
  repeat while the first request still runs is 409 `idempotency.in_progress`.
- Only successful answers are stored. After an error (4xx or 5xx) the key is free again,
  and the repeat runs as a new request.
- The kernel keeps a stored answer for a limited time (see the kernel's limits). A repeat
  after that runs again.

So a caller makes one key for each call it intends, keeps it until it has an answer, and
sends every repeat of that call with the same key and an unchanged body. A new intention,
such as a second failure of the same document or a `store` with a new upload, gets a new key.

## The mark of a requesting module

A module that asks for documents (for example one that sends invoices) marks its documents with a
part type of its own and finds them again by it. This is the contract:

1. The module declares its part type on `dms:Document`, for example
   `@requires(Document) class Unsent { channel!: string; … }`, and gives it with `request` as
   `mark`, or creates the document itself (point 7).
2. `mark` has the form

   ```json
   { "type": "fibu:Unsent", "values": { "channel": "mail" },
     "links": { "fibu:Unsent.recipient": "P1" } }
   ```

   `values` (an object) and `links` (per reference one id or a non-empty list of ids) are
   optional. The module refuses with `tpl.bad_params` only what is wrong in form (`mark` no
   object, another key than `type`, `values`, `links`; `type` missing or not `ns:Type`; `values`
   or `links` no object; a link neither an id nor a list of ids, or an empty list) and five
   things: a type of the namespace `tpl`, `dms:Document`, `tasks:Task`, a link with a reference
   of the namespace `tpl` (the module sets `tpl:Rendering.template` and `.requestedBy` itself),
   more than 20 links.
   Everything else (the right to attach the type, its required values, the hooks of its module)
   the kernel checks in the caller's order; its errors come back unchanged and nothing is
   written.
3. The module `tpl` never reads or writes the mark otherwise. `store` leaves it as it is.
   `tpl:Rendering` is taken off in the same order that sets the content and attaches
   `tpl:Generated`, and a document that carries `tpl:Rendering` cannot be frozen
   ([`guardFreeze`](#guardfreeze)).
4. The module can call `tpl:request` once per document through `call` inside an operation of its
   own: all documents are then created in its operation, all or none.
5. Its drone finds the finished documents with a named filter of its own module on
   `dms:Document`: a required attribute of the mark with `exists()` and `generatedAt.exists()`,
   for example

   ```ts
   unsentMade: { type: "dms:Document", where: "channel.exists() and generatedAt.exists()" }
   ```

   The kernel reads attributes of part types that can be attached to the filter's type by their
   name, where the reader may read that part. The drone's account therefore needs
   `tpl:generatedReader` in the rooms where the documents lie; without it the condition is never
   true, so nothing unfinished is ever found. There is no condition "has no `tpl:Rendering`".
6. A document that fails for good keeps its mark. The module asks [`tpl:state`](#state).
7. A module that creates the document itself (`create` with `dms:Document`, `tpl:Rendering`, the
   links `template` and `requestedBy` and the text `tpl:renderingData`, in one order) is held to
   the rules of `request` by [`checkRendering`](#checkrendering): template, its state, worker,
   requester and size of the data. `request` is the simpler way.
8. With `data`, or when the module creates the document itself, the template's data rule does
   not apply: the data are what the module gives.
9. Whoever asks needs the rights of [Who may ask for a document](#who-may-ask-for-a-document),
   also the carrier of the module when its operation writes as its carrier.

## Base templates of other modules

A module that needs documents, for example invoices, can bring its base templates along.
The attribute `purpose` is how it finds them again.

`purpose` says what a template is for, in the form `<ns>:<purpose>`, for example
`accounting:invoice`. The module that brings the template sets it. The attribute is
indexed. By convention there is one template per purpose and room; the kernel does not
enforce this.

What the module does when it is activated or upgraded:

1. Query `tpl:Template` in its room with `purpose = '<ns:purpose>'`.
2. If one exists, do nothing. Never overwrite it: an author may have changed it.
3. If none exists, create the template in one order: the `tpl:Template` object with its
   attributes (`name`, `kind`, `engine`, `output`, `purpose`, `status` and the rest), its
   content (the template file), one `tpl:Asset` per file the template uses, each with its
   content and linked to the template.

The step is idempotent: running it again changes nothing. An upgrade of the module
therefore never replaces a template a tenant has adapted.

Recommendation: to bring a new version of a base template, use a new purpose or leave the
change to an author.

The module then asks for documents with `tpl:request`, naming the template it found by
its purpose. All formats are offered alike: a base template may be Typst, DOCX, ODT or
LaTeX.

## The drone contract

This section is what a drone must implement to render documents of this module. It is
separate from the contract for callers above: a drone uses only `renderInput`, `store` and
`fail`.

The drone's account needs the profile `tpl:renderer`, assigned with the profile's rooms. With
it the drone reads the part `tpl:Rendering` of a document, wherever the document lies, reads
templates and assets, and may create `tpl:Attempt`. That right lets it lock documents with
`tpl:Rendering`, and the three operations check for it. The drone does not read the document
itself (`dms:Document`); what it needs from it comes with `renderInput`.

What a drone never does: write anything directly, attach a `tpl:Attempt` (see
[`tpl:Attempt` and `tpl:Resolve`](#tplattempt-and-tplresolve)), set a content itself, or touch
a `tasks:Task`.

The three worker components, their task, their inputs and their error ids are those of 0.2.
Against 0.2 the drone changes this: the filters and their type, `renderInput` instead of
`jobInput`, the id of the document instead of the id of a job, `document` instead of `job`
in the answers, the header `Idempotency-Key` with `store` as well, and the reactions in the
table below.

### The loop

1. Lock by the filter for the worker the drone runs (type `tpl:Rendering`):
   `@tpl:openRenderings` for `templates`, `@tpl:openOfficeRenderings` for `templates-office`,
   `@tpl:openLatexRenderings` for `templates-latex`. The lock is the kernel's and holds the
   whole document; it keeps two drones from working on the same one.
2. Call `tpl:renderInput` with `{"id": <document>}`.
3. Run the worker named in `worker` with `task` and the inputs. For each input, read the
   content of `object`, check it against `sha256` and pass it under `name`.
4. On success, upload the worker's file to the kernel and call `tpl:store` with the ticket
   (`tk_…`) the upload answered, and with an `Idempotency-Key`.
5. On an error of the worker, call `tpl:fail` with an `Idempotency-Key`: `retry` for an error
   that may pass, `failed` for one that will come again.

How a drone reacts to an answer:

| Answer | Meaning | The drone |
|---|---|---|
| An error `tpl.…` of `renderInput` or `store`, other than those in the next two rows; among them `tpl.template_changed`, `tpl.content_present`, `tpl.broken_rendering` | the document cannot be made this way | calls `fail` with `status` `failed` and `errorId`, `description` and `hint` taken from the answer |
| `tpl.not_found` (404), `tpl.rendering_closed` (409), `tpl.document_frozen` (409) | made, discarded, deleted, failed already, or no longer changeable | drops it; no `fail` |
| `tpl.not_a_renderer` (400) | the account lacks `tpl:renderer`, or a `tpl:Attempt` is attached to the document | does not report it as a failure of the document; logs a configuration error |
| `ticket.invalid` of `store` | the upload ran out or was used | uploads again and calls `store` with the new ticket and a **new** `Idempotency-Key`; no `fail` |
| Other errors of the kernel (`lock.held`, `order.retry`, `version.changed`, `object.not_found`, any 5xx) | not a failure of the document | releases its lock and tries again later; no `fail` |

A lost answer: repeat `store` and `fail` with the same `Idempotency-Key` and the same body;
the kernel answers as the first time and writes nothing. `renderInput` answers the same for
the same document anyway. Without the header a repeated `store` answers `tpl.not_found` (the
drone drops the document, which is right: it is made), and a repeated `fail` counts a second
attempt. See [Repeating a call](#repeating-a-call).

A document can vanish under a drone: someone discards it, or deletes it with `delete` on
`*`. The next call then answers `tpl.not_found`. Nothing is left behind.

An example of a failure taken from an answer:

```json
{
  "id": "D",
  "status": "failed",
  "errorId": "tpl.template_changed",
  "description": "the template was changed after the document was requested",
  "hint": "report it with tpl:fail; the role tpl:steward retries it with the template as it is now, or discards it"
}
```

### `renderInput`

Parameters: `id`, the id of the document (required).

```json
{ "id": "D" }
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
    { "name": "template", "object": "T", "sha256": "aa…" },
    { "name": "fonts/Brand.otf", "object": "A2", "sha256": "…" },
    { "name": "logo.png", "object": "A1", "sha256": "bb…" }
  ]
}
```

The answer has the form `jobInput` had in 0.2.

- `worker`: the `worker` of the rendering: `templates`, `templates-office` or
  `templates-latex`. All three are in this repository, in `worker/`, `worker-office/` and
  `worker-latex/`. A drone renders a document only with the worker named here.
- `task`: the worker's task, to be passed on unchanged. See
  [Task](README.md#task) in the README. All workers take the same task.

  | Field | Source | If absent |
  |---|---|---|
  | `engine` | the template's `engine` | `typst` |
  | `output` | the template's `output` | `pdf` |
  | `data` | the text `tpl:renderingData`, parsed | always present; a missing text or one that is not JSON gives `tpl.broken_rendering` |
  | `locale` | the template's `locale` | `de-DE` |
  | `today` | the document's `documentDate` (`dms:Document`) | error `tpl.broken_rendering` |
  | `name` | the document's `title` (`dms:Document`) | `document` |
  | `pdfStandard` | the template's `pdfStandard` | field left out when the attribute is absent or blank |
  | `eInvoice` | the template's `eInvoice`, trimmed | field left out when the attribute is absent or blank |

- `inputs`: a list of `{name, object, sha256}`. `object` is the id of an object whose
  content the drone reads, with its own right. The first entry is always `template`: the
  template itself. The assets follow, sorted by name, each under its asset `name`. An asset
  without a name is left out; `renderInput` relies on the checks made at the request, which
  refuse such a template.
- `sha256` is the checksum of the object's content as the kernel describes it, or `null`
  if the view gives none. The drone compares it with what it fetched. `renderInput` checked
  the template hash a moment earlier, but the content can change between that answer and
  the drone's read. If the checksum differs, the drone fails the document with `fail`, under
  an error id of its own.

The operation checks in the drone's identity: the drone reads the document (its part
`tpl:Rendering`) and may create `tpl:Attempt` on it. Everything else the carrier reads: the
rendering, title and date of the document, whether it has a content, the template, the assets
and the data. It reads the template as it is now and compares its hash with the
`templateHash` of the rendering. A template changed since the request gives
`tpl.template_changed`, so a document is only ever rendered from the template state it was
requested with. The template's status is not checked here: a document asked for while the
template was active is rendered also after the template was retired; the hash decides. Behind
the hook [`checkRendering`](#checkrendering), as a second line for what changed after the
request, it also checks that the rendering names the worker its template gives and that the data
are at most 4 MiB. The drone reports these errors with `fail`, like every error of
`renderInput`.

Errors:

| Error id | Status | When |
|---|---|---|
| `tpl.bad_params` | 400 | `id` is missing or not a string |
| `tpl.not_found` | 404 | The drone cannot read the object, or it carries no `tpl:Rendering` |
| `tpl.not_a_renderer` | 400 | The caller may not create `tpl:Attempt` on the document |
| `tpl.rendering_closed` | 409 | The rendering is `failed` |
| `tpl.content_present` | 409 | The document has a content already |
| `tpl.template_changed` | 409 | The template's hash differs from the `templateHash` of the rendering |
| `tpl.broken_rendering` | 400 | The rendering has no template, the template cannot be read, the document has no date, the data are missing or not JSON, or the rendering names another worker than its template gives |
| `tpl.data_too_large` | 422 | The data text is larger than 4 MiB |
| `tpl.too_many_assets` | 422 | The template has more than 100 assets |
| `tpl.bad_asset` | 422 | An asset is called `template` |

Errors of the kernel are passed on.

### `store`

Sets the worker's result as the document's content.

| Parameter | Type | Meaning |
|---|---|---|
| `id` | string, required | Id of the document |
| `status` | string, required | Must be `done` |
| `upload` | string, required | The kernel's ticket (`tk_…`) for the drone's file, as its upload answered it |
| `mediaType` | string, required | Media type of the file. It must fit the template's `output`, see below |
| `filename` | string, optional | File name; default is the document's title. Sanitised, see below |
| `metrics` | object, optional | Returned in the answer, not stored |
| `toolVersion` | string, optional | Recorded in `tpl:Generated`; default is the `worker` of the rendering |

Other fields, such as `texts` of the worker's result, are ignored: the module stores none.

The file must be what the template promises. Any other media type is refused with
`tpl.bad_params` (`params.param` is `mediaType`).

| Template `output` | Media type |
|---|---|
| `pdf` | `application/pdf` |
| `docx` | `application/vnd.openxmlformats-officedocument.wordprocessingml.document` |
| `odt` | `application/vnd.oasis.opendocument.text` |

**The drone's ticket goes into the order unchanged.** The module never reads the file and
does not upload it again; the kernel attaches the uploaded file as the document's content.
So the module sets no limit on the size of a result: the only bound is the kernel's limit
for an upload. (Up to 0.2 module code read the file, at most 16 MiB.) A ticket that ran out
or was used gives the kernel's `ticket.invalid`.

The file name is made plain, whether it comes from `filename` or from the title:

- `/`, `\`, `:`, `*`, `?`, `"`, `<`, `>`, `|` and control characters become `_`;
- leading dots and trailing dots and spaces are removed;
- the name is cut to 120 characters; an empty name becomes `document`;
- the extension of the media type is appended, unless the name already ends in it (in any
  case).

The extension follows the media type: `pdf`, `docx` or `odt`.

| Name | Extension | File name |
|---|---|---|
| `Rechnung R-1` | `pdf` | `Rechnung R-1.pdf` |
| `../../etc/passwd` | `pdf` | `_.._etc_passwd.pdf` |
| `..` | `pdf` | `document.pdf` |
| `brief.PDF` | `pdf` | `brief.PDF` |
| `a:b*c?d"e<f>g\|h. ` | `pdf` | `a_b_c_d_e_f_g_h.pdf` |

Request and answer:

```json
{
  "id": "D",
  "status": "done",
  "upload": "tk_…",
  "mediaType": "application/pdf",
  "toolVersion": "templates@0.1.0",
  "metrics": { "pages": 1 }
}
```

```json
{ "document": "D", "metrics": { "pages": 1 } }
```

What the operation writes, as the carrier `tpl:system`. It is one order, in this sequence:
all of it is written, or none of it.

1. the file as the document's content, with media type and file name. In the example the
   file name is `Rechnung R-1.pdf`;
2. `tpl:Rendering` taken off: its texts ended (the data served their purpose; only
   `dataHash` stays, in `tpl:Generated`), its links to the template and to the requester
   ended, a marker type attached by mistake taken off, then the part;
3. only then `tpl:Generated` attached, with the `templateHash`, the `dataHash` of the
   rendering, `engine` (in the example `typst (templates@0.1.0)`) and `generatedAt` (the time of
   the call), and linked to the
   template. The sequence matters: both types have an end `template`.

Title, date and the links to the objects concerned (`dms:Document.concerns`) are on the
document since the request and are not touched; neither is the run. With the content, `dms`
prepares the document in the same order. A task someone else attached to the waiting document
stays.

The order is valid only if the document still has the version the operation read
(`expectVersions`). Two reports for the same document at the same time cannot both be written.

`store` checks the template hash again, as `renderInput` does. A template changed since the
request gives `tpl.template_changed` and nothing is written. This check comes before the
check of the media type, which reads the template's `output`: the file is judged against
the template as it was requested, and for a changed template the answer is
`tpl.template_changed`, whatever the media type.

The caller must be able to read the document's part `tpl:Rendering` and must hold the right
to create `tpl:Attempt` on it; otherwise the answer is `tpl.not_found` or 400
`tpl.not_a_renderer`. The module does not check the lock; that is left to the kernel.

A second `store` for the same document, without the `Idempotency-Key` of the first, answers
`tpl.not_found`: the rendering part is gone and the drone reads nothing of the document any
more. Nothing is written and the document is unchanged.

Errors:

| Error id | Status | When |
|---|---|---|
| `tpl.bad_params` | 400 | `id`, `status`, `upload` or `mediaType` is missing; `status` is not `done`; `mediaType` does not fit the template's `output` |
| `tpl.not_found` | 404 | The drone cannot read the object, or it carries no `tpl:Rendering` (also: it is made already) |
| `tpl.not_a_renderer` | 400 | The caller may not create `tpl:Attempt` on the document |
| `tpl.rendering_closed` | 409 | The rendering is `failed` |
| `tpl.content_present` | 409 | The document has a content already; it is not overwritten |
| `tpl.document_frozen` | 409 | The document is frozen |
| `tpl.template_changed` | 409 | The template's hash differs from the `templateHash` of the rendering |
| `tpl.broken_rendering` | 400 | The rendering has no template, or the template cannot be read |

Errors of the kernel are passed on, for example `ticket.invalid` or a document whose
version changed.

### `fail`

Records a failure.

| Parameter | Type | Meaning |
|---|---|---|
| `id` | string, required | Id of the document |
| `status` | string, required | `failed` or `retry` |
| `errorId` | string, required | The worker's error id |
| `description` | string, required | The worker's description |
| `hint` | string, optional | The worker's hint |

If the document holds a file someone else put into it, the call records nothing: the file ended
the rendering, so the module takes off its own parts (`tpl:Rendering` with its texts, links and
marker types, and its own task) in one order and answers `state` `released`; the drone drops
the document. Otherwise:

Every call adds one to `attempts`, whatever the `status`. The operation cannot tell a
repeat of a call from a new failure. The drone must send the header `Idempotency-Key` and
use the same key when it repeats the call (see [Repeating a call](#repeating-a-call));
without it, a `retry` repeated after a lost answer uses up two of the three attempts.

- `failed` ends the rendering: `state` becomes `failed`.
- `retry` ends it as `failed` if `attempts` has now reached 3. Otherwise the document stays
  `open` and remains in its work list. No task is attached.

When the state becomes `failed`, the same order attaches the `tasks:Task` for the role
`tpl:steward` (see [Tasks](#tasks)), unless the document carries a task already (the module's
own task gets the new subject and is opened again). **The data
stay**, so that `retry` can put the document back without reading the objects again. They end
when the document is made or discarded.

Use `retry` for errors that may pass, such as an exceeded time budget. Use `failed` for
errors that will come again, such as a template that does not compile.

Request and answer, first attempt:

```json
{ "id": "D", "status": "retry", "errorId": "worker.budget", "description": "too slow" }
```

```json
{ "document": "D", "state": "open", "attempts": 1 }
```

The same call for a document with `attempts` `2` answers `"state": "failed"` and
`"attempts": 3`.

A final failure:

```json
{
  "id": "D",
  "status": "failed",
  "errorId": "template.compile_failed",
  "description": "main.typ:3:1: unknown variable",
  "hint": "fix line 3"
}
```

Every call stores `errorId` on the rendering and replaces the text `tpl:renderingError` with
`<errorId>: <description>`, followed by the hint on a second line:

```
template.compile_failed: main.typ:3:1: unknown variable
fix line 3
```

Like `store`, the order is valid only if the document still has the version the operation
read, and the caller must hold the right to create `tpl:Attempt` on the document.

Errors:

| Error id | Status | When |
|---|---|---|
| `tpl.bad_params` | 400 | `id`, `status`, `errorId` or `description` is missing; `status` is neither `failed` nor `retry` |
| `tpl.not_found` | 404 | The drone cannot read the object, or it carries no `tpl:Rendering` (also after a `store`) |
| `tpl.not_a_renderer` | 400 | The caller may not create `tpl:Attempt` on the document |
| `tpl.rendering_closed` | 409 | The rendering is `failed` already |
| `tpl.document_frozen` | 409 | The document is frozen |

Errors of the kernel are passed on, for example a document whose version changed.

## Errors

An error of the module is a JSON object:

```json
{
  "error_id": "tpl.rendering_closed",
  "description": "the rendering of the document has failed already",
  "params": { "id": "D", "hint": "nothing to do; drop it" },
  "hint": "nothing to do; drop it",
  "status": 409
}
```

`hint` names the next step. `status` is the HTTP status.

Errors of the kernel are passed on unchanged by every operation. They keep their own ids
and statuses and are not in this table.

| Error id | Status | Meaning |
|---|---|---|
| `tpl.bad_params` | 400 | A parameter is missing or has the wrong type or value; `params.param` names it |
| `tpl.not_found` | 404 | A template, object, document or run does not exist, cannot be read, or is not what the operation works on (for the drone and for `retry` and `discard`: a document without `tpl:Rendering`) |
| `tpl.no_module_room` | 404 | One of the rooms `tpl`, `tpl/active`, `tpl/requests` is missing in the tenant; `params.room` names it |
| `tpl.rendering_closed` | 409 | `renderInput`, `store`, `fail`: the rendering has failed already |
| `tpl.rendering_open` | 409 | `retry`: the document still waits for its rendering |
| `tpl.rendering_pending` | 409 | The hook `guardFreeze`: a document that carries `tpl:Rendering`, waiting or failed, cannot be frozen |
| `tpl.marker_type` | 409 | The hook `guardMarker`: an order that names `tpl:Attempt` or `tpl:Resolve` in a create or attach is refused; `params.type` names the type |
| `tpl.content_present` | 409 | The document has a content already; the module never overwrites one. Also the hook `guardRendering`: `tpl:Rendering` attached to a document with content or `tpl:Generated` |
| `tpl.document_frozen` | 409 | The document is frozen and cannot be changed |
| `tpl.foreign_type` | 409 | `discard`: the document carries a type the carrier may not delete, and the caller may not delete it either; the hint names both ways out |
| `tpl.template_changed` | 409 | The template was changed after the document was requested; the hook `checkRendering`: the rendering names another state of the template than it has now |
| `tpl.run_cursor` | 409 | `startRun` with `run`: `after` is not the run's cursor |
| `tpl.upgrade_object_failed` | 409 | `upgradeStock` could not bring one object over; nothing of the call was written. `params.id`, `params.step`, `params.cause`, `params.next` (with the object in `skip`) |
| `tpl.upgrade_systemic` | 409 | `upgradeStock`: objects failed three times with the same error id (other than `lock.held`) in one run; the run stops. `params.cause`, `params.count`. Fix the cause, then run again without `next` and without `retryFailed` |
| `tpl.upgrade_mark_failed` | 409 | `upgradeStock` could not write the failure mark of an object; nothing of the call was written. `params.next` passes it over without a mark |
| `tpl.requester_reserved` | 409 | `startRun` by an agent a person invited: the module may not assign `tpl:requester` to it; nothing was written |
| `tpl.template_inactive` | 422 | The template is not active and the caller may not write it |
| `tpl.no_content` | 422 | The template has no file |
| `tpl.bad_data_rule` | 422 | `dataRule` is not valid, or the data are not a JSON object |
| `tpl.operation_not_allowed` | 422 | The data operation of the rule is not in `dataOperations` of the tenant's `tpl:Config`; also for a `request` with `data` |
| `tpl.bad_template` | 422 | The template's `engine` cannot write its `output`, `odt` to `pdf` is asked with `pdfRoute` `worker`, its `pdfStandard` cannot be written on its route, or its `eInvoice` is unknown or set without `typst`, `pdf` and an empty or `a-3b` `pdfStandard` |
| `tpl.no_data` | 422 | `retry`: the document holds no data, because it failed at the request. The hook `checkRendering`: a rendering created without the text `tpl:renderingData` |
| `tpl.data_too_large` | 422 | The data text is larger than 4 MiB. In `request` not a refusal: the `errorId` of a document that failed at the request, also in `failed` of `startRun`. A refusal from the hook `checkRendering` and from `renderInput` |
| `tpl.too_many_objects` | 422 | More than 50 ids in one call of `request`, `retry` or `discard`: refused, `params.param` names the parameter. More than 100 objects at a followed reference end: not a refusal, the `errorId` of a document that failed at the request |
| `tpl.no_target_rights` | 422 | The caller may not create a `dms:Document` with `tpl:Rendering` where the document would go (also the room given as `room`); the hook `guardRendering`: the order's identity may not write the document it attaches `tpl:Rendering` to |
| `tpl.wrong_type` | 422 | An object does not carry the template's `forType` |
| `tpl.target_ambiguous` | 422 | The first object lies in several rooms, and not exactly one of them is read by the caller and allows filing a `dms:Document`; `params.rooms`, `params.count` |
| `tpl.bad_asset` | 422 | An asset cannot be read, has no name, shares its name with another asset or is called `template` |
| `tpl.too_many_assets` | 422 | The template has more than 100 assets |
| `tpl.not_a_renderer` | 400 | `renderInput`, `store` or `fail` was called by someone who may not create `tpl:Attempt` on the document |
| `tpl.broken_rendering` | 400 | The rendering lacks its template, the document its date, the data are missing or not JSON, or it names another worker than its template gives. From the hook `checkRendering` with `params.reason`: `template` (not exactly one template), `worker`, `requestedBy` (not exactly one requester, or neither the caller nor the creator of the document) |
| `tpl.order_result` | 400 | The kernel did not report an object the operation created |
| `tpl.unknown_operation` | 400 | The component was called with an operation it does not have |

Error ids of 0.2 that no longer exist: `tpl.job_closed`, `tpl.job_open`, `tpl.broken_job`,
`tpl.result_too_large`, `tpl.no_upload`.

## Limits

| Limit | Value | Where |
|---|---|---|
| Objects of one `request` (`object` plus `objects`) | 50 | `MAX_OBJECTS` |
| Documents created by one `startRun` call | 50 | `MAX_OBJECTS`; `limit` may lower it |
| Documents of one `retry` or `discard` call | 50 | `MAX_OBJECTS` |
| Documents counted by one `runState` call | 500 | `RUN_STATE_PAGE` |
| Data of one document, as JSON text | 4 MiB | `MAX_DATA_BYTES`; beyond it the document fails at the request |
| Assets of one template | 100 | `request`, `startRun`, `renderInput` |
| Objects at one followed reference end | 100 | data rule `follow`; beyond it the document fails at the request |
| Title | 200 characters | `titlePattern` and the parameter `title` |
| Subject of a task | 200 characters | `MAX_SUBJECT` |
| File name before the extension | 120 characters | `store` |
| Attempts of one document | 3 | `MAX_ATTEMPTS` |
| Result file handed to `store` | none in the module | the kernel's limit for an upload |
| Jobs and runs handled by one `upgradeStock` call | 50 by default, `limit` up to 100 | `DEFAULT_LIMIT`, `OBJECTS_PER_CALL` |
| Data texts of open jobs copied by one `upgradeStock` call | 8 MiB, then no further open job | `DATA_BYTES_PER_CALL` |
| Accounts whose request room one `upgradeStock` call finds or creates | 20 | `ROOMS_PER_CALL` |
| Time after which an `upgradeStock` call starts no further object | 5 s | `DEADLINE_MS` |
| Object failures with one error id before a run of `upgradeStock` stops | 3 | `SYSTEMIC_AFTER` |
| Pages read by one `upgradeStock` call | 20 | `PAGES_PER_CALL` |
| Failure marks read by one `upgradeStock` call in the step `report` | 1,000 | `MARKS_PER_REPORT_CALL` |
| Ids in `failedIds`, `unmarkedIds` and `rehomedIds` | 50 | `MAX_FAILED_IDS` |
| Jobs and waiting documents read by the last call of the step `report` | 1,000 each (`jobs.more`, `renderingRooms.more`) | `REPORT_READ` |
| Rooms named in `renderingRooms` | 50 | `REPORT_ROOMS` |

## Building, packing, tests

The operations are a WebAssembly component for the target `wasm32-wasip2`:

```sh
cd ops
cargo build --release --target wasm32-wasip2 -p tpl-ops
# result: target/wasm32-wasip2/release/tpl_ops.wasm
```

The script `tools/typecat/pack.mjs` of the i3cm base repository packs the module: the
catalog part built from `i3cm/`, the component, the files in `i3cm/i18n/` and the sources.
Check out the base repository at the tag `v0.12.7`, the kernel the module is built against. The
same checkout provides the packer and the directory `types`.

The module requires `dms` and `tasks`, so the packer and `typecat` need the published packages
of `dms` (0.6.0-alpha.2) and `tasks` (0.7.0-alpha.11) to resolve `dms:Document` and
`tasks:Task`. Pass them with `--module`:

```sh
node <base repository>/tools/typecat/pack.mjs <base repository>/types . \
  --wasm ops/target/wasm32-wasip2/release/tpl_ops.wasm \
  --version <x.y.z> --out <dir> \
  --module dms-0.6.0-alpha.2.tar.gz --module tasks-0.7.0-alpha.11.tar.gz
```

The CI does this on a tag `v<x.y.z>`, and its release job signs the package and publishes it.

The tests of the operations run natively, without a kernel. Two test hosts implement
`Host`: a fake that serves prepared objects and records the orders (data rules, titles,
hashes, worker choice), and `World`, a stateful model of the kernel's rooms, placements,
assignments, rights per part, visibility, frozen objects, orders checked on their end state,
texts, locks, hooks and transactions without savepoints (documents waiting for their
rendering from the request to `store`, the task of a failure, `state`, `retry`, `discard`,
`runState`, the freeze guard, request rooms, the target room, `upgradeStock`, each row of
`tpl:keeper`, the caller's order of `request`, the mark of a requesting module, the hooks on
`tpl:Rendering`, `discard` of documents the carrier may not delete). `World` also runs hooks of
the phase `commit` and gives hooks read-only handles. The test catalog carries, besides the
profiles of other modules, a mark of a requesting module with a filter
(`tests/fixtures/foreign-profiles.json`). `World` reads the module's catalog, as the kernel's `typecat` writes it, from
the file named by `TPL_CATALOG`; without it every test that builds a `World` fails:

```sh
node <base repository>/tools/typecat/typecat.mjs <base repository>/types \
  --module dms-0.6.0-alpha.2.tar.gz --module tasks-0.7.0-alpha.11.tar.gz \
  --module . --out /tmp/tpl-catalog.json
cd ops
TPL_CATALOG=/tmp/tpl-catalog.json cargo test -p tpl-logic
```

`World` is a model and does not replace a test against the kernel.

The declaration of the pages and the browser components are tested with Node 22.6 or later
(`test/`), the components against the minimal DOM and the `@i3cm/ui` of the kernel checkout; see
[docs/developer/building-and-testing.md](docs/developer/building-and-testing.md).

Version 0.2 was tested end to end against a running kernel with a drone in job mode (Typst,
DOCX, DOCX to PDF with LibreOffice, LaTeX). For 0.3 and 0.4 that test against a running
kernel is still to come; see [Known limitations](#known-limitations).

## Known limitations

- **0.4.0-alpha.1 is a pre-release.** It is covered by the native tests against the test host;
  the flow of 0.3 was tried against a running kernel with simulated drones (no real rendering),
  the changes of 0.4 (the caller's order, the hooks, the mark, `discard` of a run's document)
  not yet. The pages are covered by
  component tests against the frame's test DOM; their calls were tried against a running kernel,
  but not yet in a browser.
- **Do not delete `tpl:Config` on a kernel before 0.12.9.** Such a kernel still counts the deleted
  object, so creating the configuration again fails with `config.exists`, also on the page
  "Template settings" and for tenant administrators. Save an empty list instead. Not yet measured
  against the kernel's time limit for an operation (10 s): one page of `startRun` with 50
  documents, one page of `runState` with 500, and an `upgradeStock` call that converts a job with
  4 MiB of data. Lower `limit` if a call comes near it. `upgradeStock` stops itself after 5 s. The
  unit tests are not yet checked by a mutation run.
- **What the pages do not offer.** No page for the marks of `upgradeStock`. No page for users
  and for whoever asked for a document: they follow their documents in the lists of `dms` and
  through `tpl:state`. A template file is replaced, not edited in the browser; assets are
  added, but deleted and renamed only through the API. The steward's page shows messages in the
  page, not in the frame's message bar, and is listed for guardians and tenant administrators as
  well (possibly empty), because the kernel cannot yet check a right without a fixed room.
- **A waiting or failed document cannot be deleted by hand.** The kernel wants `delete` on
  every explicit type of an object; people hold none on `tpl:Rendering`. Use `discard`. The
  same holds for a made document with `tpl:Generated`, as before: only someone with `delete`
  on `*` deletes it. A kernel function that lets a part type be deleted with its document is
  not used yet.
- **`discard` of a document with a mark the carrier may not delete is refused in practice.**
  The caller deletes only if it may delete every type of the document: `dms:Document`,
  `tpl:Rendering`, the mark, and `tasks:Task` on a failed document. `delete` on `tpl:Rendering`
  must not be given to anyone but the carrier (see [`checkRendering`](#checkrendering)), so such
  a document is refused with `tpl.foreign_type`. The module that set the mark, or the tenant,
  takes the mark off first, or the tenant gives the carrier `delete` on the mark's type; then
  `discard` deletes it. A later version may change this.
- **The kernel ends references of other objects to a discarded document without notice**
  (0.12.8). `discard` ends its own link (the run's) first and does not check the others. A
  kernel that protects such references makes the call fail with its error; nothing is written
  then.
- **Attaching `tpl:Rendering` past `request`** (an order of a module of its own) is checked by
  the hooks `guardRendering` and `checkRendering`: write right on the document, no content,
  template, its state, worker, requester, data present and within 4 MiB. Not checked: the data
  themselves and `dataHash`, the title and the date of the document, and the objects it concerns.
  The template's read right is asked of the operation's caller only when it also created the
  document; otherwise the kernel's check of the link to the template stands for it.
- **With `data`, or when a module creates the document itself, the template's data rule does
  not apply.** The data are what the caller gives; the template's author does not decide them.
  Only the template's data operation must still be allowed in the tenant.
- **Documents made before 0.4 have no `generatedAt`.** `upgradeStock` does not add it (there is
  no reliable time). A requesting module's filter does not find them; none of them carries a
  mark anyway.
- **Two equal calls in one operation of another module fail as a whole.** The kernel keeps the
  local names of an order for the whole operation and starts every call of a module afresh.
  `request` and `startRun` derive their local names from a hash over the caller and the call's
  parameters, so two calls that differ (another object, title, data, mark or run) work in one
  operation. Two identical `request` calls, or two identical calls that start a new run, fail
  with `order.duplicate_ref`, and the operation writes nothing. A later kernel fixes this.
- **Request rooms stay** while they hold runs. The step `requestRooms` of `upgradeStock` removes
  only rooms that hold nothing but assignments. It reads only the first listing of
  `tpl/requests` (the kernel names the rooms below a room on the first page only, up to 500);
  with more, `requestRooms.more` is `true` and the rooms beyond are not handled in this run; a
  later full run handles them once earlier ones are gone. A room whose deletion fails with an
  error of the room itself is kept; a missing right of the carrier stops the step.
- **The last call of the step `report` is not bounded in time.** It reads up to 1000 jobs and
  up to 1000 waiting documents with one read each (up to about 2000 reads) and does not stop at
  the call's time limit of 5 s.
- **A document created past the module directly in the state `failed`** skips the checks of its
  data (it is taken for one that failed at a limit) and gets no task for the role `tpl:steward`;
  the steward finds it through `@tpl:failedRenderings` only. `dataHash` is checked by no hook.
- **Moving a failed document: fix first, then move.** A failed document carries `tasks:Task`,
  which does not move with the document by itself: filing it elsewhere needs `place` and
  `remove` on `tasks:Task`. And a failed document moved to a room where no steward is assigned
  drops out of every steward's view. `retry` or `discard` it first, or assign a steward in the
  new room. A waiting document and a made one move freely.
- **A document frozen before this version**, or by a path of the kernel that runs no hooks,
  while it carried `tpl:Rendering`, can be neither made nor ended: every operation refuses it
  with `tpl.document_frozen`, and `state` reports `frozen: true`. The hook `guardFreeze` keeps
  new ones from arising.
- **A file put into a waiting document ends its rendering.** The module does not refuse it
  (the person filing could not fix the reason); when the drone reports, the module takes off
  its parts and leaves the document with its file. A document that has failed already is
  released by `discard`; until then it shows as failed.
- **A task of the module still linked into a series or under a whole** cannot be changed or
  taken off by the module. Such links stem only from `tasks` before 0.7.0-alpha.10. The upgrade
  to `tasks` 0.7.0-alpha.11 removes the series links and reports a task it cannot handle; a link
  under a whole (`parent`/`subtasks`) is unlinked by hand. While such a link exists, `tasks`
  refuses every update of the document that triggers its check of the task, changes by other
  modules included. The module itself leaves the task as it is (`store` makes one more attempt),
  also on a made or released document, with the role `tpl:steward` and its old subject; a new
  failure does not update the task, so find the document with the filter
  `@tpl:failedRenderings`. Once the link is gone, an account with `tasks:worker`, or a tenant
  administrator, takes the task off.
- **The marker types also let their holder lock a document** (see
  [`tpl:Attempt` and `tpl:Resolve`](#tplattempt-and-tplresolve)). The kernel offers no right
  to lock without a type to create.
- **Documents that wait or have failed show in the lists of `dms`** with a title and without
  a file. `dms` does not mark them yet.
- `tpl:requester` assigned by hand at `tpl/requests`, `tpl` or `root` exposes every run (see
  [Never assign `tpl:requester` by hand elsewhere](#never-assign-tplrequester-by-hand-elsewhere)).
  The kernel does not yet offer a way to reserve a profile to the module's carrier.
- A caller who reads no room objects gets `tpl.target_ambiguous` for an object in several
  rooms when they may file in more than one of them.
- **Agents a person invited** (delegated accounts) cannot get `tpl:requester` from the module:
  the kernel reserves assignments for them to their person and the tenant administrators. Their
  `startRun` answers `tpl.requester_reserved` (409) and writes nothing; their `request` for a
  single document works. A tenant administrator creates the room below `tpl/requests` named by
  the agent's account id and assigns `tpl:requester` to the agent there; after that the agent's
  runs work.
- **The kernel's rules run after an upgrade needs `place` for every type of an active
  template.** The carrier holds `place` in `tpl/active` for `tpl:Template` only. An active
  template that also carries an explicit type of another module fails the run with
  `placement.denied`, and the kernel holds the module in that tenant. The same can happen with
  an active template the carrier cannot read, such as a hidden one. Check for such templates
  before an upgrade.
- `upgradeStock` works as the carrier and does not see hidden jobs or runs; they stay.
- Failed jobs of 0.2 and open jobs without template or data are deleted by `upgradeStock`,
  not brought over (counted under `jobs.dropped`).

- No synchronous rendering yet. Every document goes through a drone, including a single
  letter and a preview. The worker `templates-office` cannot run as a preview at all: it
  needs a tool.
- A rendering does not keep a copy of the template. If the template's file, one of the
  attributes `engine`, `output`, `pdfRoute`, `pdfStandard`, `locale` or one of its assets
  changes before the document is rendered and stored, it fails with `tpl.template_changed`.
  `retry` then puts it back with the template as it is now.
- `texts` sent to `store` are ignored. `metrics` are returned to the drone but not stored.
- The module does not verify what a data operation does. It checks the name (`ns:…Data`)
  and the tenant's allow-list.
- ODT to PDF needs the worker `templates-office`. There is no built-in converter for ODT.
- LaTeX templates write PDF only, with no standard, `a-2b` or `a-3b`, and never with an
  e-invoice. A LaTeX template can read the files its process can read in the tool
  container; see [SECURITY.md](SECURITY.md) for what the deployment must do.
- `purpose` is a convention. Nothing stops two templates with the same purpose in a room.
- DOCX to PDF with `pdfRoute` `worker` works only with a worker `templates` built with the
  feature `docx-pdf`. The request does not check this; with the default build the documents
  fail at the drone with `worker.bad_task`.
- The data are ended when a document is made; earlier versions of the document, kept by the
  kernel's versioning, may still hold them. A made document can be checked against
  `dataHash`, but the module does not make it again from its data.
- Another module can attach `tpl:Rendering` to a document of its own, but must set data, template
  hash, worker and requester as `request` does; `checkRendering` refuses anything else. Calling
  `request` is the simpler way.
