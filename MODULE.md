# The i3cm module `tpl`

The module `tpl` brings document templates into an i3cm tenant. A template is a **series** of
numbered, frozen **editions**. A document is asked for with an operation. It exists as a
`dms:Document` from that moment on, at first without content, and names the edition it is made
from; a drone renders it and the module sets the file as its content.

This file describes the module as the code in `i3cm/` and `ops/` implements it. The rendering
itself is described in [README.md](README.md).

> **This file describes 0.5.0-beta.5, for kernel 0.13.0-beta.5 or later
> (references protect their target, `blockers`; see [Deleting and references](#deleting-and-references);
> parts deleted with another module's whole run the module's delete guards)
> and the modules `base`, `dms` and `tasks`.** A template is now a series with frozen editions; failed attempts
> are counted by the kernel; batch runs are made by an operations drone. **After the update
> nobody can ask for a document until `upgradeStock` has brought the stock over**, and the drones
> change together with the module. See [Upgrading from 0.4](#upgrading-from-04).

Contents:

- [How a document is made](#how-a-document-is-made)
- [Layout](#layout)
- [Types](#types)
- [The states of a document](#the-states-of-a-document)
- [Rooms and rights](#rooms-and-rights)
- [Profiles and the carrier](#profiles-and-the-carrier)
- [Hooks](#hooks)
- [Failures](#failures)
- [Batch runs](#batch-runs)
- [Upgrading from 0.4](#upgrading-from-04)
- [`upgradeStock`](#upgradestock)
- [Filters and aspects](#filters-and-aspects)
- [Pages](#pages)
- [The data of a document](#the-data-of-a-document)
- [Operations for authors](#operations-for-authors)
- [Operations for people](#operations-for-people)
- [The mark of a requesting module](#the-mark-of-a-requesting-module)
- [Base templates of other modules](#base-templates-of-other-modules)
- [The drone contract](#the-drone-contract)
- [Errors](#errors)
- [Limits](#limits)
- [Building, packing, tests](#building-packing-tests)
- [Known limitations](#known-limitations)

## How a document is made

1. An author keeps a template as a series (`tpl:Template`): what it is for (`name`, `kind`,
   `purpose`, `forType`). The author writes a **draft** edition (`tpl:Edition`): the template
   file as its content, its technique (`engine`, `output`, …), its data rule and title pattern,
   and the files it uses (logo, fonts, includes) as `tpl:Asset` objects that are parts of it.
2. The author **publishes** the draft (`tpl:publish`). The module's carrier numbers it (1, 2,
   3 …), freezes it and makes it the edition in force (`current`). Only the carrier freezes an
   edition; a published edition never changes again. The next change starts with a new draft.
3. Someone calls `tpl:request` with the series and the objects the document is about. The
   operation reads the data with the caller's rights (or takes the data the caller gives), as the
   data rule of the **edition in force** says, and the caller's own order creates the
   `dms:Document` at once, in the room where it goes, without content. The document carries the
   part type `tpl:Rendering`: the series, the edition, the account that asked, the worker that
   will render it and the data. A module that asks can attach a part type of its own in the same
   order (its mark, see [The mark of a requesting module](#the-mark-of-a-requesting-module)).
   **Whoever asks names the edition; the hook `checkRendering` checks that it is the edition in
   force.** A new edition published later never changes a waiting document.
4. A drone takes waiting documents by lock: from `@tpl:toRender` if it runs the worker
   `templates`, from `@tpl:toRenderOffice` for `templates-office`, from `@tpl:toRenderLatex` for
   `templates-latex`. It asks `tpl:renderInput` for the worker's task and inputs (read from the
   edition the document names) and runs the worker.
5. The drone hands the file to `tpl:store`. The operation sets it as the document's content,
   takes `tpl:Rendering` off and attaches `tpl:Generated` (with the edition and `generatedAt`),
   in one order.
6. A failed attempt goes to the kernel (`POST /v1/objects/{id}/fail`). **The kernel counts the
   attempts**, waits between them and, at the third or a final failure, attaches
   `tpl:RenderingFailure`. The module's hook then attaches a `tasks:Task` for the role
   `tpl:steward`. The failure is resolved in the kernel's failure list (retry or discard). See
   [Failures](#failures).

`tpl:startRun` asks for one document per selected object at once: the carrier writes a
`tpl:Run` in the target room, and an operations drone creates its documents portion by portion
(`tpl:stepRun`). See [Batch runs](#batch-runs). `tpl:state` and `tpl:runState` tell how far a
document or a run is.

There is no queue next to the documents: what waits is the document itself. The module does not
render. Every document goes through a drone, a proof of a draft as well.

## Layout

| Path | Content |
|---|---|
| `i3cm/module.ts` | Module name and version, required modules, rooms, profiles, carrier, operations, hooks, filters, pages |
| `i3cm/types/templates.ts` | The types |
| `i3cm/aspects/templates.ts` | The aspects `templates`, `runs` and `renderings` |
| `i3cm/i18n/de.ftl`, `i3cm/i18n/en.ftl` | Names, labels and the texts of the pages |
| `i3cm/ui/` | The browser code: page and node templates (`tpl.html`) and the components of the pages |
| `ops/logic/` | Crate `tpl-logic`: the operations, written against a small `Host` trait |
| `ops/component/` | Crate `tpl-ops`: the WebAssembly component that connects `tpl-logic` to the kernel |
| `ops/wit/module.wit` | The kernel's interface for module code (world `module`), a copy from the kernel |
| `test/` | Node tests: the declaration of pages and the template file (`module.test.mjs`), the components (`ui/`) |

The module is called `tpl`, version `0.5.0-beta.5`, for kernel 0.13.0-beta.5 or later
(`minKernel` `0.13.0-beta.5`), with the kernel features `failures`, `module-transactions`,
`blockers`, `clone` and `query-room` (`kernelFeatures`: a kernel without one refuses the package):
the component imports the host function `blockers`, copies of editions use the order operation
`clone`, and `upgradeStock` reads the assignments of one room with `query` and its key `room`. It
requires the modules
`base`, `dms` and `tasks`. It has two rooms, `tpl` and `tpl/requests` (see
[Rooms and rights](#rooms-and-rights)), and three pages in the browser frame (see
[Pages](#pages)).

The three workers are in `worker/` (`templates`), `worker-office/` (`templates-office`) and
`worker-latex/` (`templates-latex`). They are described in [README.md](README.md) and are
unchanged: that their inputs come from an edition, the worker does not see.

## Types

All types are in the namespace `tpl`.

### `tpl:Template`: the series

What a template is for, and which of its editions is in force. The series itself is never frozen;
its editions are.

| Attribute | Meaning |
|---|---|
| `name` | Name, required; shown to people, used as the default title |
| `kind` | `letter`, `letterhead`, `invoice`, `dunning`, `minutes`, `report` or `other` |
| `purpose` | What the series is for, set by a module that brings it, for example `accounting:invoice`. Unique per room among series that are not retired (hook `checkTemplate`, `tpl.purpose_taken`) |
| `forType` | The type of object the series is offered on; `request` and `startRun` refuse other objects (`tpl.wrong_type`) |
| `current` | Reference to the edition in force; none while the series has only a draft |

A series that is no longer offered carries the part type `tpl:Retired`. The other attributes
(`engine`, `output`, `pdfRoute`, `pdfStandard`, `eInvoice`, `locale`, `dataRule`,
`titlePattern`, `status`), the content and the texts of a `tpl:Template` are **kept for the stock
of 0.4**: only `upgradeStock` reads them, to make edition 1 of the series.

### `tpl:Edition`

One state of a series: the template file (content), its technique and its parts.

| Attribute | Meaning |
|---|---|
| `template` | Reference to the series, required; not taken over by a clone |
| `number` | Given at publication (1, 2, 3 …); a draft and a proof have none; not taken over by a clone |
| `engine` | `typst`, `docx`, `odt` or `latex`, required |
| `output` | `pdf`, `docx` or `odt`, required |
| `pdfRoute` | DOCX or ODT to PDF: `office` (default) with LibreOffice in a drone (worker `templates-office`), `worker` with the built-in converter of the worker `templates` |
| `pdfStandard` | `a-1b`, `a-2b`, `a-3b` or empty, as far as the route can write it |
| `eInvoice` | `factur-x-en16931` or `factur-x-basic`: an electronic invoice embedded as Factur-X; only with `typst`, `pdf` and PDF/A-3b |
| `locale` | Default `de-DE` |
| `dataRule` | JSON, how the data of a document are read (see [The data of a document](#the-data-of-a-document)) |
| `titlePattern` | Title and file name of documents, for example `Invoice {number}` |
| `proof` | `true` on a proof edition: frozen, never numbered, never in force; not taken over by a clone |
| `legacyHash` | Only on edition 1 made by `upgradeStock`: the template hash of 0.4 it stands for. Only the carrier sets it; `publish` clears it, and whoever else changes a draft that carries it clears it in the same order (`checkEdition` refuses otherwise, `reason: "legacyHash"`; a link to the edition, as a request makes, is no change of it). Only a published edition (frozen, numbered) stands for documents of 0.4; not taken over by a clone |

Texts: `description` (Markdown, for people) and `sample` (example data, JSON, used by `proof`).

An edition has no status field. Its state follows from what it is:

| State | How it shows |
|---|---|
| Draft | not frozen; at most one per series (hook `checkTemplate`, `tpl.draft_exists`) |
| Published | frozen, with `number` |
| In force | the target of `current` of its series |
| Proof | frozen, with `proof: true`, without `number` |

A document points to the edition it is made from, so a new edition never changes a waiting
document. A published edition or a proof is deleted by nobody but the carrier (hook
`guardEditionDelete`, `tpl.edition_frozen`); its assets, parts of a frozen whole, the kernel keeps
itself (`object.frozen`). A draft is deleted with `discardDraft` or directly; `discardDraft` has
the carrier first take off a task on the draft with the module's role or none (the author holds
no right on it), while a task with another module's role stays and the delete is refused with
the kernel's error (a task on an asset is not taken off). While a live object outside the draft
still points at it (also a sub-task or an occurrence linked to its task), `discardDraft` answers
`tpl.referenced` (409) before it writes anything (see [Deleting and references](#deleting-and-references)). A
series with a
published edition or a proof is likewise deleted by nobody but the carrier (hook
`guardTemplateDelete`, `tpl.series_published`): since kernel 0.13.0-alpha.2 a frozen edition no
longer holds the series it needs, so the delete would leave it without one. A series with only a
draft is held by its draft (its edition points at the series: the kernel refuses with
`object.referenced`); one without editions goes. Retire
a series to stop its use. A published edition or a proof is not hidden either (the same hook on
`hide`): the kernel leaves a hidden object out of every list module code reads, the ends of its
series among them, so the series could be deleted past it. A series hidden itself is not there for
the carrier: its delete is refused with `object.not_found`. An edition hidden before this version
stays hidden past the guard; show it again before deleting its series. The kernel runs the hook
only for the object a `hide` names: an edition that is a part of another module's whole is hidden
with that whole past it.

### `tpl:Asset`

A file an edition uses (logo, font, Typst include, image), by the name the template uses. It is a
part of its edition (`@partOf edition`) and goes with it.

| Attribute | Meaning |
|---|---|
| `edition` | The edition it belongs to |
| `name` | The name the template uses, required; unique within the edition and never `template` (`tpl.asset_name`) |
| `role` | `asset` (default): an input of the worker; `attachment`: a file that goes along |
| `template` | Kept for the stock of 0.4: assets of a template not yet brought over |

### `tpl:Retired`

Part type on a series that is no longer offered: `request` and `startRun` refuse it
(`tpl.series_retired`). Attached by `retire`, taken off by `revive`. Attributes `retiredSince`,
`reason` and the reference `retiredBy`. `retiredBy` is as stated by whoever attached it: the
hook `checkTemplate` only asks that it names an account that wrote the order; the kernel's version
list is authoritative. Documents already waiting are still made.

### `tpl:Rendering`

The part type of a document still to be made, attached to the `dms:Document` that the caller
creates without content.

| Attribute or text | Meaning |
|---|---|
| `template` | The series |
| `edition` | The edition it is made from; required for every new rendering (hook `checkRendering`) |
| `requestedBy` | The account that asked; empty only for a request of 0.2 whose account could not be read |
| `worker` | `templates`, `templates-office` or `templates-latex`, from the edition |
| `requestedAt` | Time of the request |
| `dataHash` | `sha256:` and the hex SHA-256 of the data text; missing when no data are kept |
| `proof` | A proof of a draft (`tpl:proof`) |
| `run` | The batch run that made it |
| `rejectedWith` | An error the module knew when it accepted the request (a limit of the processing); the drone reports it as final |
| text `renderingData` | The data, JSON |
| text `rejectedDetail` | A fixed text for `rejectedWith`, with numbers only, never data |
| `state`, `templateHash`, `attempts`, `errorId`, text `renderingError` | Kept for the stock of 0.4 |

It is the **processing type** of the rendering drones: the kernel counts failed attempts
(`@retries(3)`) and, at the third or a final one, attaches `tpl:RenderingFailure` (failure
context `tpl:render`). It moves with its document (`@movesWithHost`). A document that carries it
cannot be frozen (`@noFreeze`): the kernel answers `object.no_freeze`. The texts are left out of
`grep` and of the full-text search.

### `tpl:RenderingFailure` and `tpl:RunPendingFailure`

Failure types the kernel declares for the processing types `tpl:Rendering` and `tpl:RunPending`
and attaches; the module never writes them. They carry the kernel's `message` (in the form
`<errorId>: <description>`), `attempts` and `failedAt`. Read by `tpl:steward` (in its rooms) and
`tpl:admin`; resolved in the kernel's failure list by whoever may delete them (`tpl:admin`, see
[Failures](#failures)).

### `tpl:Attempt` and `tpl:Resolve`

Part types that are never attached (with `tpl:RunAttempt`, below). They exist so that the module
can ask the kernel for a right on a document or a run with `may(id, "create@…")`:

- `tpl:Attempt` marks that a drone may work on a rendering. Whoever may create it (`tpl:renderer`)
  may lock a document with `tpl:Rendering` by filter; `renderInput` and `store` accept only such
  callers.
- `tpl:RunAttempt` marks that a drone may work on a run. Whoever may create it (`tpl:producer`)
  may lock a run with `tpl:RunPending` by filter; `stepRun` and `failRun` accept only such callers.
  A drone of one kind thus locks no work of the other.
- `tpl:Resolve` marks who may end a failed rendering or run (`retry`, `discard`, `retryRun`,
  `cancelRun`): the role `tpl:steward` in its rooms.

The hook `guardMarker` refuses to create or attach any of them (`tpl.marker_type`). The kernel's
`fail` accepts a drone's report under such a lock without a write right (see
[Known limitations](#known-limitations)).

### `tpl:Run` and its parts

A batch run: one document per selected object. `startRun` creates it through the carrier in the
target room. Only the carrier writes a run and its parts (`tpl:Run`, `tpl:RunPending`,
`tpl:RunMissing`, `tpl:RunReport`); a task or a mark at a run can be worked on like at any object.

| Attribute or text | Meaning |
|---|---|
| `template`, `edition` | The series and the edition the documents are made from, resolved at the start |
| `requestedBy`, `requestedAt` | Who started it and when |
| `total` | Number of ids in `selected` (so far, while selecting) |
| `targetRoom` | The room the documents go to |
| `documentDate` | The date of the documents; default the day the documents are created |
| `selectedUntil` | While the selection is collected: where the next call goes on |
| `created` | How many leading ids of `selected` have their documents |
| text `selected` | The ids, at most 20 000, in a fixed order |
| text `selection` | How they were selected (type and condition, or a hash over the list) |
| text `mark` | The mark of the module that asks |
| `filter`, `cursor`, `renderedDocuments` | Kept for runs of 0.4 |

Its documents point to it: `tpl:Rendering.run` while they wait (end `runRenderings`),
`tpl:Generated.run` once made (end `runDocuments`).

| Part type | Meaning |
|---|---|
| `tpl:RunPending` | Work for the operations drone: `phase` (`check` or `create`), `done` (position in `selected` up to which the phase has come), `tx` (empty in this version). The processing type of that drone: `@retries(3)`, failure type `tpl:RunPendingFailure` (failure context `tpl:run`) |
| `tpl:RunMissing` | What `stepRun` found missing: `count`, and the text `missing`, a JSON list of at most 1 000 `{id, reason, errorId}` |
| `tpl:RunReport` | Stays after the end: `created`, `outcome` (`created`, `cancelled`, or `closed` for a run of 0.4 ended by `upgradeStock`), `endedAt` |
| `tpl:RunCancel` | Whoever asked for the run, or a steward there, wants it stopped; the next `stepRun` ends it |

### `tpl:Config`

The module's configuration in a tenant (one object, in the room `tpl`), kept by `tpl:admin`.
`dataOperations` lists the operations (`ns:…Data`) that data rules may call. See
[`op`](#op-an-operation-computes-the-data).

### `tpl:Generated`

Attached to a document made from a template: what made it.

| Attribute | Meaning |
|---|---|
| `edition` | The edition it was made from |
| `dataHash` | The hash of the data it was made from |
| `engine` | The engine of the edition, for example `typst` |
| `toolVersion` | The worker's version, as the drone gives it; default the worker's name |
| `run` | The batch run that made it |
| `generatedAt` | When the content was set; missing on documents made before 0.4 |
| `template`, `templateHash` | Documents of 0.4 only; the edition that stands for them has that hash as `legacyHash` |

A module that asked for documents finds its finished ones by its own mark and
`generatedAt.exists()` (its drone account needs `tpl:generatedReader` there).

### `tpl:UpgradeFailure`

Mark of an object that `upgradeStock` passed over: `objectId`, `step`, `cause`. It lies in the
room `tpl`, carries a `tasks:Task` for the role `tpl:admin`, and is passed over by every later
call until a run with `retryFailed` deletes it.

### `tpl:UpgradeState`

The state of `upgradeStock` at the server: `tx` (the open transaction of the series it brings
over), `template` and `startedAt`. One object in the room `tpl`, made by the first call that opens a
transaction, and a second one with `dry: true` for dry runs; only the carrier writes them,
`tpl:admin` reads them. Should two first calls make one each, the oldest of each kind counts and
the schedule `failRejected` deletes the others once they name nothing.

### `tpl:UpgradeTicket`

A pickup ticket for the file of a template of 0.4 that `upgradeStock` took in one call for the
transaction of a later one: `template`, `ticket`, `version` (the template's version it was taken
for) and `tries` (tickets refused before). One object per template in the room `tpl`, deleted once
the end of the template's transaction committed and when the step `templates` of a real run ends;
a dry run writes them as well and keeps them for the real run. Only the carrier writes them, and a ticket gives the file to whoever holds it.
No profile of the module reads them; an account with `read` on every type in `tpl` (a tenant
administrator) or with `history` there can still see the ticket, valid for at most 24 hours.

### Types kept for the stock

`tpl:Job` and `tpl:Settings` (from 0.2) are still declared so that `upgradeStock` can take them
apart; no code creates them. `tpl:requester` reads the runs and jobs of 0.4 and earlier in their
request rooms.

## The states of a document

| State | How it shows | What happens next |
|---|---|---|
| `open` | `tpl:Rendering` without `rejectedWith` and without the kernel's failure | a drone makes it, or the kernel counts a failed attempt and waits |
| `rejected` | `tpl:Rendering` with `rejectedWith` | the module reports it as final within a minute (schedule `failRejected`); then `failed` |
| `failed` | `tpl:Rendering` with `tpl:RenderingFailure` (or a final failure of 0.4 not yet brought over) | resolved in the kernel's failure list |
| `done` | `tpl:Generated`, content set | nothing |
| `none` | neither | not a document of this module, or released by `discard` |

[`state`](#state) answers these states. A document in its waiting time between two attempts is
`open`; attempts below the limit are not shown.

## Rooms and rights

The module grants every right through rooms. No right carries a condition (`when`), and no
profile denies anything.

| Room | Holds |
|---|---|
| `tpl` | Series, their editions and assets, `tpl:Config`, the marks of `upgradeStock`, the documents of requests without objects |
| `tpl/requests` | The request rooms of runs of 0.4, one per account, below it. No new ones are made |

The kernel creates both rooms when it loads the module; `tpl` lies below `root`. A right at a room
acts in every room below it. The room `tpl/active` of 0.4 is gone: `upgradeStock` moves the
assignments of `tpl:user` there to `tpl`, ends those of other modules' profiles where the kernel
lets it, takes the series out of it, and deletes it when it is empty.

**Rooms below `tpl`.** A tenant may create rooms below `tpl` and keep series there, for example
one room per department. `tpl:user` assigned at such a room lets its holder use the series there;
`tpl:author` at it lets them write them. Editions and assets lie in the room of their series.
`purpose` is unique per room. A series moved to another room does not take its editions along
(see [Known limitations](#known-limitations)).

Documents lie where they go: in the room the caller names, else in the room of the first object
they concern, from the request on. A batch run lies in its target room. The module has no room
of its own for documents that wait.

### Where the document goes

With `room`, the document goes to that room if the caller may create it there; otherwise
`tpl.no_target_rights`. Without `room` (`request` only), it goes to the room of the first object,
in three steps:

1. In the caller's identity: the first object can be read. Otherwise `tpl.not_found`.
2. As the carrier: the rooms the object lies in. In the caller's identity: the rooms among them
   where the caller may create a `dms:Document` with `tpl:Rendering`
   (`may(room, "create@dms:Document+tpl:Rendering")`: the right from `dms` and the profile
   `tpl:issuer`). Asking that needs no read access to the room objects. None:
   `tpl.no_target_rights`.
3. If the caller may file in one of the rooms, that room is the target. If in several, the target
   is the one room among them the caller reads. If there is not exactly one such room, the call
   fails with `tpl.target_ambiguous` (422). `params.rooms` lists the rooms that qualify (never a
   room the caller cannot read), `params.count` their number, also `0`. The operation does not
   choose.

Without objects the target is the room `tpl`, if the caller may create a `dms:Document` with
`tpl:Rendering` there.

### Request rooms of 0.4

Runs of 0.4 lie in request rooms below `tpl/requests`, named by the id of the account that
started them, which holds `tpl:requester` there (`profileRooms: false`) and so reads its own runs.
They stay readable where they lie. The module makes no new request room and assigns
`tpl:requester` no more; `upgradeStock` deletes request rooms that hold nothing but assignments.
**Never assign `tpl:requester` by hand** at `tpl/requests`, `tpl` or `root`: its holder would read
the runs of every account there.

## Profiles and the carrier

| Profile | For | Rights |
|---|---|---|
| `tpl:user` | People who use templates | Read `tpl:Template`, `tpl:Edition`, `tpl:Asset` and `tpl:Retired` in the room `tpl`. Assigned at `tpl` or at a room below it, it acts there; assigned at the root without a room (as assignments of 0.4 were), it acts at `tpl` and below. A user sees drafts and retired series of that room too; `request` and `startRun` take only the edition in force |
| `tpl:issuer` | People and accounts who ask for documents (`assign: "person"`) | Create `tpl:Rendering`. No room: assigned at the rooms where documents are made. It reads neither `tpl:Rendering` nor `tpl:Generated` |
| `tpl:generatedReader` | The drone of a module that looks for its finished documents (`assign: "account"`) | Read `tpl:Generated`. No room: assigned at the rooms where that module's documents lie |
| `tpl:runner` | People who start batch runs (`assign: "person"`) | Create `tpl:Run` (only the right `startRun` asks for; the carrier creates the run), read `tpl:Run`, `tpl:RunPending`, `tpl:RunReport`, `tpl:RunMissing`, create `tpl:RunCancel`. No room: assigned at the target rooms |
| `tpl:producer` | The operations drone that creates the documents of runs (`assign: "account"`) | Read `tpl:Run` and `tpl:RunPending` in `root`; create `tpl:RunAttempt` in `root` (the right to lock runs by filter and to call `stepRun` and `failRun`). No write right: it reports failed steps to the kernel under its lock. The tenant gives the drone account read rights on the selected objects separately |
| `tpl:requester` | Runs of 0.4 (`assign: "data"`) | Read `tpl:Run` and `tpl:Job`. Assigned only by the carrier of earlier versions, at the holder's request room |
| `tpl:author` | People who write templates | Everything in `tpl:user`. Read, write, create and delete `tpl:Template`, `tpl:Edition`, `tpl:Asset` and `tpl:Retired` in the room `tpl` and below. **No `freeze`:** only the carrier publishes |
| `tpl:admin` | People who keep the configuration, bring the stock over and resolve failures; assigned at the root without a room, to persons (the kernel's failure list shows nothing to a drone) | Read, write, create and delete `tpl:Config` and `base:ModuleConfig` in `tpl`; read `tpl:Settings`, `tpl:UpgradeFailure`, `tpl:UpgradeState` and `tasks:Task` there; **read and delete `tpl:RenderingFailure` and `tpl:RunPendingFailure` in `root`**: the kernel's failure list |
| `tpl:steward` | People responsible for making documents in their rooms | Read series, editions, assets and `tpl:Retired` in `tpl` and below. Without room (assigned at the target rooms): read `tpl:Rendering`, `tpl:RenderingFailure`, `tasks:Task`, `tpl:Run`, `tpl:RunPending`, `tpl:RunPendingFailure`, `tpl:RunMissing`, `tpl:RunReport`; create `tpl:Resolve` and `tpl:RunCancel` |
| `tpl:renderer` | The drone that renders (`assign: "account"`) | Read `tpl:Rendering` in `root`; read `tpl:Template`, `tpl:Edition`, `tpl:Asset` in `tpl` and below; create `tpl:Attempt` in `root` (the right to lock documents by filter). No write right: it reports failed attempts to the kernel under its lock |
| `tpl:keeper` | Only the carrier `tpl:system` (`assign: "account"`) | See below |

The rows of `tpl:keeper`:

| Row | Right | Why |
|---|---|---|
| K1 | read `*` in `root` | links to the objects a document concerns; reading for `renderInput`, `state`, `runState`, `upgradeStock`; see [Why the carrier reads every type](#why-the-carrier-reads-every-type) |
| K2 | read, create, write `dms:Document` and `tpl:Generated` in `root` | creates the documents of a run and of a proof without content, sets their content, attaches `tpl:Generated` |
| K3 | create, write, delete `tpl:Rendering` in `root`; delete `tpl:Attempt` and `tpl:Resolve` in `root` | attaches the part, writes it, takes it off; takes off a marker type attached by mistake |
| K4 | remove `tpl:Template` and `tpl:Retired` in `tpl`; delete `base:Room` in `tpl` | `upgradeStock`, steps `templates` and `activeRoom`: takes series out of `tpl/active` and deletes that room |
| K5 | create, delete `base:Room` in `tpl/requests` | `upgradeStock`, step `requestRooms` |
| K6 | grant `base:Assignment` in `tpl` | `upgradeStock`: ends the assignments of a request room `requestRooms` deletes; steps `activeAssignments` and `activeRoom`: creates `tpl:user` at `tpl` for the holders of `tpl:user` at `tpl/active`, ends those and the assignments of other modules' profiles there (see [`upgradeStock`](#upgradestock) and [SECURITY.md](SECURITY.md)) |
| K7 | create, write, delete `tpl:Run`, `tpl:RunPending`, `tpl:RunMissing`, `tpl:RunReport` in `root`; delete `tpl:RunCancel` in `root` | writes runs in their target rooms with their parts; deletes a run whose selection never ended |
| K8 | create, write, delete `tasks:Task` in `root`; delete `tasks:Deadline` in `root` | attaches the task of a failure and takes it off |
| K9 | delete `dms:Document` in `root` | `discard` |
| K10 | create, delete `tpl:UpgradeFailure` in `tpl`; create, write, delete `tpl:UpgradeState` and `tpl:UpgradeTicket` in `tpl` | the marks of `upgradeStock`; the id of its open transaction; the tickets for the files of templates of 0.4 |
| K11 | create, write `tpl:Config` and `base:ModuleConfig` in `tpl`; delete `tpl:Settings` in `tpl` | `upgradeStock` moves the settings of 0.2 into the configuration |
| K12 | delete `tpl:Job` in `tpl`; place `tpl:Run` in `tpl/requests`; remove `tpl:Run` in `tpl` | `upgradeStock` takes the jobs of 0.2 apart and moves the runs of 0.1 |
| K13 | create, write, delete, freeze `tpl:Edition` and `tpl:Asset` in `tpl`; place `tpl:Edition` in `tpl`; write `tpl:Template` in `tpl`; create, delete `tpl:Retired` in `tpl` | `publish`, `proof`, `upgradeStock`: editions and their assets (only the carrier freezes), `current`, the mark of a retired series of 0.4 |

The carrier holds no `create` on `tpl:RunCancel`: whoever cancels a run attaches it in their own
order. The unit tests remove each row in turn and check that some case fails.

Who writes:

- **The caller** creates the document it asks for, in its own order (`request`): `dms:Document`,
  `tpl:Rendering` with its links and data, and the mark of a module that asks. **An author**
  writes series and drafts with their own rights (`draft`, `discardDraft`, `retire`, `revive`,
  `cloneAsNew`, and directly through the API). Only a task on a draft with the module's role or
  none, on which the author holds no right, the carrier takes off before `discardDraft` deletes
  it; a task with another module's role stays and the delete is refused with the kernel's error,
  one with linked sub-tasks or occurrences stays and `discardDraft` answers `tpl.referenced`; a task on an asset of the draft is not taken off.
- **The carrier** `tpl:system` does everything else: it publishes (`publish`), makes proofs
  (`proof`), writes batch runs and creates their documents (`startRun`, `stepRun`), sets the
  content (`store`), ends documents and runs (`retry`, `discard`, `retryRun`), writes the task of
  a failure, and brings the stock over (`upgradeStock`). These operations check with the caller's
  identity and then read and write as the carrier.
- **The kernel** counts failed attempts and attaches and takes off the failure types.

No profile lets a person write a rendering, a run or a generated document after it was created.
**People without `tpl:steward` do not read `tpl:Rendering`**, not even on a document they asked
for: they ask [`state`](#state) how far it is.

### Who may ask for a document

Whoever asks for a document (`request`) needs, in the room where the document goes:

- `create` on `dms:Document` (from `dms`, for example `dms:clerk`);
- `create` on `tpl:Rendering` (`tpl:issuer`, assigned there);
- read access to the series and its edition in force (`tpl:user` at the series' room).

Whoever starts a run (`startRun`) needs in the target room also `create` on `tpl:Run`
(`tpl:runner`). The module's carrier then needs, in the target room, `create` on the type of the
mark of a module that asks (the tenant gives it, per module and room).

`assign` of a profile is a hint for user interfaces; the kernel does not check it. An agent or
drone account that asks gets `tpl:issuer` through the API.

**No profile but the carrier's may hold `delete` on `tpl:Rendering`**, not even in a profile of
the tenant's own or through `*`: with it, the part could be taken off a document the carrier made
and attached anew past [`checkRendering`](#hooks).

**The carrier of another module.** A module that calls `tpl:request` in an operation whose order
runs as its own carrier makes that carrier the caller. The carrier then needs the rights above in
the target room: either its module declares them in its own carrier profile (it then names `tpl`
in `requires`), or the tenant assigns `tpl:issuer` and `tpl:user` to the carrier's account.

### Assigning `tpl:steward`

The steward sees the failed documents and runs of a room, with their data and their error, and
ends what the module can end. The rights on renderings, runs and tasks name no room, so the
profile is assigned twice:

1. **At each room where documents are made** (the target rooms), with `profileRooms: false`.
   There the steward reads `tpl:Rendering` and the failure of every document, the runs and their
   failures, the tasks, and may create `tpl:Resolve` and `tpl:RunCancel`.
2. **Once at `root`, with the profile's rooms** (`profileRooms: true`), to read the series and
   their editions in `tpl`. The rows without a room act nowhere in this assignment.

Resolving a failure the kernel holds needs `delete` on its failure type at the root room; the
steward does not have it. A module administrator (`tpl:admin`) resolves those in the kernel's
failure list (see [Failures](#failures)).

### Why the carrier reads every type

A document is linked to the objects it concerns (`dms:Document.concerns`). Writing a link needs
read access to the linked object, and the module does not know the types of these objects in
advance (a series can be made for objects of any module). So `tpl:keeper` has `read` on `*` in
every room. This right is not passed on to callers: `request` links in the caller's own order,
`startRun` selects in the caller's identity, and the operations drone reads the data with its own
rights. `state` and `runState` read as the carrier too, but answer only the state, never data.

## Hooks

Every handler is marked `hookOnly`: the kernel refuses a direct call with `module.hook_only`. The
module has no lifecycle hook and no hook of the phase `commit`: nothing holds a new version back
in a tenant, and the stock moves by the operation [`upgradeStock`](#upgradestock). One schedule,
`failRejected`, runs every minute as the carrier (see [Failures](#failures)); called by another
account it answers `tpl.not_found`.

**`before` hooks**, in the identity of the order:

| Hook | On | Refuses |
|---|---|---|
| `guardMarker` | create or attach `tpl:Attempt`, `tpl:RunAttempt`, `tpl:Resolve` | always (`tpl.marker_type`) |
| `guardRendering` | create (attach) `tpl:Rendering` | attaching it to an existing document the order's identity may not write (`tpl.no_target_rights`), or that has content or `tpl:Generated` (`tpl.content_present`) |
| `guardRunWrite` | create, attach, detach, update and text of an object with `tpl:Run` (the kernel calls it for every write there), the links `template`, `edition`, `requestedBy` of `tpl:Run` | past the carrier: creating a run, attaching `tpl:Run`, `tpl:RunPending`, `tpl:RunMissing` or `tpl:RunReport`, taking off any of them but `tpl:RunPending` (that one `checkRun` decides), an update that names one of them, a text of one of them, a link of the run's own ends (`tpl.run_by_module_only`). Writes to other parts pass: a task, a mark, the kernel's failure type; `tpl:RunCancel` is `guardRunCancel`'s |
| `guardRunDelete` | delete `tpl:Run` | anyone but the carrier (`tpl.run_by_module_only`) |
| `guardEditionDelete` | delete and hide `tpl:Edition` | deleting or hiding a frozen edition (published or proof) by anyone but the carrier (`tpl.edition_frozen`); an edition the carrier cannot read, with the kernel's error; deleting an edition, by anyone including the carrier, while one of its assets carries one of the types `guardAsset` keeps (made so before that hook; `tpl.asset_protected` with `params.whole`) |
| `guardTemplateDelete` | delete `tpl:Template` | a series with a frozen edition (published or proof) by anyone but the carrier (`tpl.series_published`); a series, by anyone including the carrier, while one of its assets of 0.4 (end `template`) carries one of the types `guardAsset` keeps (`tpl.asset_protected`) |
| `guardRenderingFields` | update of `tpl:Rendering`, the links `run` and `requestedBy` of `tpl:Rendering`, the link `run` of `tpl:Generated` | past the carrier: changing `proof` or `rejectedWith` of a document addressed by its id, linking a document to a run or taking it off one, and changing a requester once named (`tpl.rendering_by_module_only`). Whoever creates a document writes them in that order; whoever attaches the part by hand may name its first requester |
| `guardRunCancel` | create `tpl:RunCancel` | a run without work left (`tpl.bad_run`), or a caller who is neither its requester nor may create `tpl:Resolve` there (`tpl.not_requester`) |
| `guardAsset` | attach on an object with `tpl:Asset` or of `tpl:Asset` (the kernel calls it for every type attached to an asset), the links `edition` and `template` of `tpl:Asset` | past the carrier: an attach after which an asset would carry `tpl:Template`, `tpl:Edition`, `tpl:Run`, `tpl:Rendering`, `tpl:Generated` or `tpl:Config` (judged on the types the object ends up with, compared by exact name: a type another module derives from one of them is not recognised), and linking the ends `edition` or `template` of an object that carries both (`tpl.asset_protected`). An asset is a part of its edition, and the kernel deletes parts with their whole over the module's own part references without this module's hooks: a series or a run made an asset of a draft would go with that draft, past `guardTemplateDelete` and `guardRunDelete` |

The delete guards also run when a series, an edition or a run is deleted with a whole it hangs at
over a part reference that is not the module's own (another module's, or the kernel's folder
references `base:Folder.of` and `base:Folder.parent`; an object merely filed in a folder is no part)
(kernel 0.13.0-beta.5 or later); they do not read
`deletedWith`. If the caller cannot read the part, the kernel answers a refusal with the generic
409 `delete.part_refused`.

**`transaction` hooks** run at the end of every order (once per page of 100 changed objects),
read with the carrier's handle and leave out what only the carrier wrote. They hold writes made
past the module's operations to the same rules:

- **`checkRendering`** checks every rendering created or attached in full: one series that is
  brought over (`tpl.not_converted`), not retired (`tpl.series_retired`) and has an edition in force
  (`tpl.no_current`); one edition, and it is the edition in force (`tpl.edition_not_current`); the
  worker of that edition; `requestedBy` names an account that wrote the order; no `proof`, no
  `run`, no field of 0.4 (`templateHash` and the like); `rejectedWith` only with a limit of the
  request (`tpl.data_too_large`, `tpl.too_many_objects`) and then without data; otherwise the
  text `tpl:renderingData` present (`tpl.no_data`) and at most 4 MiB (`tpl.data_too_large`);
  `rejectedDetail` at most 1 000 characters. Any other change to a document that names an edition
  is checked only on its invariants (one series, one frozen edition of that series, a proof
  edition only for a proof), so that a new edition or retiring a series never breaks a later,
  unrelated order at a waiting document. Refusals are `tpl.broken_rendering` with `params.reason`
  (`template`, `edition`, `worker`, `requestedBy`, `proof`, `run`, `legacy`, `rejectedWith`,
  `rejectedDetail`) unless named above.
- **`checkEdition`** holds editions to their rules: one series; a technique the engine can write
  (`tpl.broken_template` with `reason` `output`, `pdfRoute`, `pdfStandard`, `eInvoice`); unique
  asset names, none called `template` (`tpl.asset_name`); only the carrier freezes
  (`tpl.publish_only`); a frozen edition has a number or is a proof, a draft neither (`reason`
  `number`); an edition written past the carrier is never also an asset (`tpl.asset_protected`;
  an object created with both types runs no attach hook).
- **`checkTemplate`** holds series to theirs: `current` names a published edition of the series
  (`reason` `current`); at most one draft (`tpl.draft_exists`); numbers unique (`reason`
  `number`); `purpose` unique among the series in use in the room (`tpl.purpose_taken`; a template
  of 0.4 not yet brought over does not count); `retiredBy` names an account that wrote the order
  (`reason` `retiredBy`); a series written past the carrier is never also an asset
  (`tpl.asset_protected`).
- **`checkAsset`** refuses an asset written past the carrier that carries one of the types
  `guardAsset` keeps (`tpl.asset_protected`): a create with both types runs no attach hook.
  `checkEdition`, `checkTemplate` and `checkRendering` check the same on their objects.
- **`checkRun`** lets only the carrier create a run; past the carrier a run changes only by
  attach, detach, update, text, link and unlink (its content and its parts stay the module's),
  and `tpl:RunPending` comes off only together with the kernel's failure type, as the failure list
  does when it discards a run (`tpl.run_by_module_only`). Moving or hiding a run the module does
  not check: the kernel's rights apply. Every other write to the parts of a run past the carrier
  `guardRunWrite` refuses before it is made.

**`after` hooks**, as the carrier:

- **`onFailure`**, when the kernel attaches `tpl:RenderingFailure` or `tpl:RunPendingFailure`:
  attaches the task (see [Failures](#failures)).
- **`onResolve`**, when a failure type or a processing type comes off: takes the module's task
  off; after the kernel's discard of a document ends the rendering's links and texts and leaves
  the empty document with a task (it deletes nothing inside the kernel's order); after the kernel's
  retry of a rejected document makes it from the edition in force where the reason can be mended
  (see [Retrying a rejected document](#retrying-a-rejected-document)); after the kernel's
  retry of a run lets the run go on; after the kernel's discard of a run's work closes the run
  (`tpl:RunReport` with `outcome` `closed`).

Hooks of the phase `transaction` run at the end of the whole open order of the operation, not
after each order of module code within it.

## Copies of editions

`draft` (from the edition in force), `proof` (from the draft) and `cloneAsNew` copy an edition with
the kernel's `clone` and link the copy to its series in the same order. The kernel takes over the
fields, the texts, the file (by its hash, without a second blob) and the assets, which are parts
of the edition and are cloned with it; the copy is open even when its source is frozen. The types
mark what a copy leaves out (`@noClone`): `template` (the order names the series), `number`,
`proof` (`proof` gives it anew) and `legacyHash`. The copy of `draft` and `proof` keeps the
kernel's link `clonedFrom` to its source (a frozen proof does not hold its draft back);
`cloneAsNew` ends it in the same order, so that the new series stands on its own and its source
can still be deleted; ending it needs `write` on the copy (`tpl:author` holds it). A clone that is
not the whole edition as the module read it is refused with `tpl.copy_incomplete` and nothing is
written: it would lack something the caller cannot read, a type, a part or the target of a link
(`reason: "unreadable"`), it took along another number of parts than the assets read (a part
added meanwhile, `reason: "parts"`), or it left out a type or a link (`reason: "leftOut"`). An
answer of the kernel that does not say is `tpl.order_result`. `proof` and `cloneAsNew` expect the
source in the version they read: something written to it meanwhile fails the call with
`version.changed`; call again. More than 100 assets are `tpl.too_many_assets` before
the order.

A clone takes over every type of its source. An edition or an asset that carries a type of
another module (a task someone put on it) is therefore copied part by part, as before the kernel
could clone: a new edition with the technique, the texts `description` and `sample` and the file
(by a content ticket, the same file without a copy), and each asset with its name, role and file,
with the module's types only and without the link `clonedFrom`.

**Clones made past the module.** Whoever may create editions in a room may also clone one there
through the API; the hooks hold the clone to the rules of an edition as any created edition: it
names exactly one series (without the link the kernel refuses the order with `value.required`, as
the module's mark leaves `template` out of every clone), it is a draft without number or proof
(`tpl.broken_template`), and a series has at most one draft (`tpl.draft_exists`). Such a clone is
as good as a draft `tpl:draft` makes. It keeps the kernel's link `clonedFrom` to its source: a
clone of the draft of series A made into series B holds A's draft, and `discardDraft` on A answers
`tpl.referenced` until B's draft is published, discarded, or its link ended
(`{"op": "unlink", "id": "<B's draft>", "end": "clonedFrom"}`, with `write` on it).

**What a clone of the module's objects leaves out.** A series (`tpl:Template`), a run, a job of
0.2, the settings of 0.2 and the state, tickets and marks of `upgradeStock` cannot be cloned
(`@notClonable`, `object.no_clone`; the configuration is the kernel's `base:ModuleConfig` and
cannot be cloned either). A clone of a document leaves out `tpl:Rendering` (work still to do) and
`tpl:Generated` (the copy is not a document the module made); `tpl:Retired`, `tpl:RunMissing`,
`tpl:RunReport`, `tpl:RunCancel`, `tpl:RunAttempt`, `tpl:Attempt` and `tpl:Resolve` belong to the
original as well (`@noClone`); `tpl:RunPending` is left out as work still to do.

## Deleting and references

From kernel 0.13.0-beta.1 on, a delete keeps the object's links, and a live reference from an
object outside what an order deletes protects its target: the kernel refuses the **whole** order
at its end with 409 `object.referenced`, whatever the module's code did before. That counts every
reference field, also `tasks:Task.concerns` of a task someone put on another object, and
references of other modules; references held by the deleted objects themselves, by frozen objects
and by the parts deleted with their whole do not. Because the refusal comes after the module's
code has returned, the module asks the kernel first with `blockers` (read-only, the order goes on
unchanged) wherever it deletes:

- **Batches leave out what is held** and go on with the rest: `discard` refuses such a document in
  `refused` (`tpl.referenced` with `references`, the number the carrier sees, and `hidden: true`
  when there are others it does not see; or the error id of the kernel's trial: `lock.held`,
  `object.frozen`, `blockers.unavailable`, or `tpl.blockers_failed` for an answer the module cannot
  read); `upgradeStock` keeps the failure mark, the settings object, the request room or the room
  `tpl/active`, and the ticket, and names them in `held`. A ticket references hold is emptied, so
  it is never used again; one the trial refuses for another reason (`lock.held`, …) stays as it
  is, as emptying it could fail the same way, and if it is used again the kernel refuses the
  used-up ticket and the module takes a new one. The schedule `failRejected` keeps a second state
  of `upgradeStock` for the next minute and counts it in `held`; an error of the whole question
  keeps every such state, counted, and leaves the reporting of rejected documents in place. A job of 0.2 that is held is passed over and marked in the same call
  (cause `tpl.referenced` or the trial's error id), as a job whose delete failed. A later call
  takes each of them up again once the reference is gone.
- **Single deletes a caller asked for** write nothing and answer `tpl.referenced` (409,
  `references`, `hidden`) or `tpl.not_deletable` (409, `cause`: the trial's error id, such as
  `lock.held` or `object.frozen`, without the kernel's parameters): `discardDraft`, `cancelRun`
  of a run whose selection never ended, and a run `startRun {run}` deletes because its selection
  cannot be completed (the run stays; `selectionCause` says why the selection ended).
  `discardDraft` asks for the draft and its assets (parts of the draft) in one question. To go
  on, remove the reference (or have whoever holds it remove it); then the same call, or for a
  run the next `startRun {run}` or `cancelRun`, deletes as asked.
- **Errors that concern the whole call** (`order.retry`, `rights.…`, `module.…`) fail it
  unchanged, and the caller repeats the call. Every other error id of the trial holds only the
  object (fail closed): a batch leaves it out, a single delete answers `tpl.not_deletable`.
- **No ids of referencing objects** go out: the module asks as its carrier, which may read objects
  the caller cannot. Whoever may delete the object lists the references with
  `GET /v1/objects/{id}/blockers`.
- **The module's own references** go in the same order: a run of 0.4 that names a waiting
  document in `renderedDocuments` is unlinked by `discard` before the delete, and the answer of
  `blockers` does not count it. The module's references `tpl:Rendering.run`,
  `tpl:Generated.run` and `tpl:Job.run` point at a run; the module deletes only runs without
  documents (a selection that never ended), so none of them stands in the way. Its other
  references point from what it deletes (a rendering at its edition, a run at its series).
- An answer the module cannot read, an answer with blockers the carrier does not see
  (`more_hidden`) and one the kernel stopped counting (`total_capped`) keep the object, counted,
  without failing the batch. A batch is asked in one question; where something holds it and the
  kernel names every blocker, the targets named are left out and the rest asked again, otherwise
  each object on its own.
- **A snapshot, not a promise:** a reference someone makes between the question and the end of the
  order still makes the kernel refuse the whole order; the call is repeated then.
- **Objects deleted earlier in the same order** are gone for the module: kernel 0.13.0-beta.2
  answers module code that reads such an object with its state before the order,
  marked `deleted` (later kernels only for modules whose `minKernel` is at least that version),
  and the module reads every such view as `object.not_found` (404), as on
  earlier kernels, so `retry` and `discard` refuse such a document with `tpl.not_found` and the
  hooks of a failure write nothing on it.

## Failures

### The kernel counts

`tpl:Rendering` and `tpl:RunPending` are processing types with `@retries(3)`. A drone that fails
reports to the kernel (`POST /v1/objects/{id}/fail`, see [The drone contract](#the-drone-contract)),
with a message of the form `<errorId>: <description>` and `final` for an error that repeating does
not mend. The kernel counts the attempts and keeps the object out of the drones' locks for a
waiting time (in kernel 0.13.0-alpha.3: 60 s after the first attempt, doubling, at most an hour).
At the third failed attempt, or at once for a final one, it attaches the failure type
(`tpl:RenderingFailure`, `tpl:RunPendingFailure`) with the message, the attempts and the time.
Attempts below the limit are not shown by the module.

The module reads its error id from the front of the message. A message without an error id in
front counts as `tpl.render_failed`. Behind `tpl.rejected: ` stands the id the module rejected
with, and that id counts (`tpl.rejected: tpl.data_too_large: …` counts as `tpl.data_too_large`).

### Errors the module knows: it reports them itself

A limit of the processing found at the request (data over 4 MiB, a followed reference end with
more than 100 objects) does not refuse the request: the document is created without data, with
`rejectedWith` and the text `rejectedDetail`, and `request` answers `state: "rejected"`. The
document exists only once the caller's order ends, so `request` cannot report it. The schedule
**`failRejected`** does, every minute, as the carrier: it reads up to 200 documents of the
filter `@tpl:rejected` and reports up to 50 of them (in at most 5 s) to the kernel's `fail`
with `final`, as failed for good. The message is `<rejectedWith>: <fixed text>`, at most 900
characters; for an id without a fixed text (stock of earlier versions) `<id>: rejected by the
module`; a `rejectedWith` that is not in the form of an error id (lower case letters, digits, `_`
and `.`, at most 80 characters) goes to the kernel as `tpl.rejected`, and when the kernel refuses a message, `tpl.rejected: rejected by the module`. The text
`rejectedDetail` never goes into the message: it is free text at the document and may name its
data; whoever handles the failure reads it at the document. A document the kernel refuses
(locked by a drone, failed already) is passed over; the answer of the schedule counts it in
`skipped`, and names `stuck: {errorId: "tpl.fail_rejected_stuck", count}` when none of the 200
could be reported. Until it fails, the document shows as `rejected` in [`state`](#state).

The drones' work lists leave rejected documents out (`rejectedWith.empty()`). A drone that locked
such a document before the update still gets `tpl.rejected` with `params.final: true` from
`renderInput` in this version, and reports it; that answer goes with `0.5.0-beta.1`.

Errors a batch run finds are reported by `stepRun` itself (see [Batch runs](#batch-runs) and
[the operations drone](#the-operations-drone-templates-run)).

### Retrying a rejected document

The kernel's retry in its failure list takes the failure off. When the document carries
`rejectedWith` with a reason that can be mended (`tpl.template_changed`, `tpl.no_current`, any id
of 0.4: not `tpl.data_too_large` or `tpl.too_many_objects`, whose data are missing), still holds
its data, and its series is in use with an edition in force, the hook `onResolve` makes it from
that edition: it links the edition, sets its worker and takes `rejectedWith` and
`rejectedDetail` off. The document is then in the work list of its drone again. Otherwise it stays
rejected and fails again by the schedule; discard it and ask for it again. A particular edition is
chosen only for a waiting document, with [`retry`](#retry-and-discard) and `edition`.

### The task

When the kernel attaches `tpl:RenderingFailure`, the hook `onFailure` attaches a `tasks:Task` to
the document: `status` `open`, `role` `tpl:steward`, `subject` `<series name>: <errorId>` (for
example `Invoice: template.compile_failed`), cut to 200 characters.

- The subject never holds the document's title or the worker's description: whoever reads tasks
  in a room reads the subject, also on documents they may not read. The details are in the
  failure's message, which only the steward and `tpl:admin` read.
- If the document carries a task of someone else already, the module attaches none and later takes
  none off. It recognises its own task by `role` `tpl:steward`.
- The task ends when the failure is resolved: `onResolve` takes it off. It clears away what people
  set on it (the ends `assignees`, `editor`, `parent`, `series`, `current`, `escalateTo`,
  `concerns`, a `tasks:Deadline`) first.

For a run, `onFailure` attaches the task to the run: for the requester (as assignee, role
`tpl:steward`) when objects lack data; for the role `tpl:admin` when a right is missing
(`tpl.mark_denied`, `tpl.no_target_rights`, or the drone could read none of the missing objects);
otherwise for the role `tpl:steward`.

A mark of `upgradeStock` carries a task for `tpl:admin`: `subject`
`upgradeStock: <step> – <cause>`, in the room `tpl`.

### Two ways to resolve

1. **The kernel's failure list** (failure contexts `tpl:render` and `tpl:run`). A document or run
   with a failure type is resolved there, by whoever may delete the failure type at the root room:
   `tpl:admin`. **Retry** takes the failure off; the document waits again and a drone takes it
   (the module's task goes; a rejected document is made from the edition in force where it can
   be). **Discard** takes the failure and the processing type off; the hook
   `onResolve`, when the kernel notes the discard in the failure, ends the rendering's links and
   texts and, for an empty document, turns the module's task into one with the subject
   `empty document after a discard: whoever may delete documents in its room deletes it`. The
   document stays: hooks of other modules in the kernel's order still read it, so the module
   deletes nothing there; whoever may delete documents in its room deletes it. For a run, retry
   lets it go on where its documents end, discard closes it.
2. **The module's operations** for what the kernel does not hold: [`retry`](#retry-and-discard)
   puts a rejected document (from `upgradeStock`: `tpl.template_changed`, `tpl.no_current`, an
   error of 0.4) back with the edition asked for, before the module has reported it;
   [`discard`](#retry-and-discard) deletes documents still waiting; `retryRun` and `cancelRun` act
   on runs. All of them refuse an object that carries the kernel's failure type with
   `tpl.kernel_resolves`: module code may not take the processing type off while the failure
   hangs on it.

The steward works in its rooms on the page "Handle failed documents" and with these operations;
the failure list is for `tpl:admin`.

## Batch runs

A batch run makes one document per selected object (serial letters, dunning runs). It works in
stages, each of them its own call:

| Stage (`runState.stage`) | What happens | Who |
|---|---|---|
| `selecting` | `startRun` checks the caller's rights once and selects the objects in the caller's identity (by id, ascending). A selection that does not finish within the call's time answers `more` and `next`; the caller continues it with `run` and `after` | the caller; the carrier writes the run |
| `checking` | `tpl:RunPending` with `phase: "check"`: `stepRun` reads up to 200 objects per call with the drone's rights and notes what cannot be made in `tpl:RunMissing`; first the carrier's rights in the target room | the operations drone |
| `creating` | `phase: "create"`: `stepRun` creates up to 50 documents per call, with the edition the run named at its start, and moves `created` in the same order | the operations drone |
| `created` | `tpl:RunPending` taken off, `tpl:RunReport` with `outcome` `created` | — |
| `cancelled` | `tpl:RunCancel` was attached; the next `stepRun` ends the run with `outcome` `cancelled` | requester or steward, then the drone |
| `failed` | the kernel attached `tpl:RunPendingFailure` | resolved in the kernel's failure list |
| `closed` | a run of 0.4 ended by `upgradeStock`, or a run whose work the kernel's failure list discarded | — |

What holds without a long transaction (this version opens none):

- Every call of `stepRun` writes its work and the run's state (`done`, `created`) in one order, or
  nothing. A repeated call does the next portion from the stored state; `portion` is not read.
- **A run that is cancelled or fails while creating keeps the documents made so far.** They are
  ordinary waiting documents and are made by the renderers.
- Phase `check` goes over every object first. If it found something missing, the `stepRun` after
  the last object (or after the 1 000th entry, or at once when the target room is the problem)
  answers a final error
  (`tpl.missing_data`, `tpl.not_readable`, `tpl.mark_denied`, `tpl.no_target_rights`) and the
  drone reports it to the kernel. After the cause is fixed, `retryRun` (before the drone reported
  it) or the kernel's retry (after) starts phase `check` again at `created`.
- Documents of a run that were discarded are not made again by `retryRun`.
- A run holds at most 20 000 objects. A selection that went beyond is refused
  (`tpl.run_too_large`). A run whose selection cannot be completed (`tpl.not_readable`,
  `tpl.wrong_type`, `tpl.run_too_large`, an object twice) is deleted, and the continuing
  `startRun` answers `{run, deleted: true, more: false, error}`; any other error (the kernel busy,
  a lock) leaves the run as it is, and the same `after` goes on.

A module that starts runs for its own purpose links them through its mark: `mark` goes onto every
document of the run, so the module finds them by its own filter, and the run is complete when it
carries `tpl:RunReport` with `outcome` `created` and `created` equals `total` (see
[docs/developer/interfaces.md](docs/developer/interfaces.md)).

## Upgrading from 0.4

**Order** (operator steps 1, 2, 5 and 6; tenant administrator steps 3 and 4):

1. **Before the update**, finish running batch runs of 0.4 (`startRun` with `run` and `after`
   until no `next` comes): a run of 0.4 cannot be continued in 0.5. Then **stop the drones**.
2. Upgrade the kernel to 0.13.0-beta.5 or later (kernel and UI images of that tag; follow the
   kernel's upgrade order and read its upgrade notes), install the package and restart the
   kernel. A kernel before 0.13.0-alpha.2 does not read `kernelFeatures`, and kernels from 0.12.2
   to 0.13.0-alpha.1 refuse the pre-release `minKernel` (`module.bad_part`).
3. In each tenant, **at once**, call `tpl:upgradeStock` until an answer has no `more` (see
   [`upgradeStock`](#upgradestock)). **Until then nobody can ask for a document**
   (`tpl.not_converted`); waiting documents stay where they are.
4. Read the last answer: `failed` (marks, each with a task for `tpl:admin`), `templates`,
   `documents`, `runs.closed` (have these runs started again), `activeRoom`, `stock`.
5. Start the drones with the configuration of this version (see
   [The drone contract](#the-drone-contract)): the filters `@tpl:toRender…`, failed attempts to the
   kernel. The assignment of `tpl:renderer` stays; the profile brings its new rights along. A
   renderer configured for 0.4 does not work against 0.5: it calls `tpl:fail`, which is gone.
6. Set up a drone account for the operations drone `templates-run` and give it `tpl:producer` and
   read rights in the rooms where the selected objects lie.

For tenant administrators:

- **`tpl:user`** assigned at the room `tpl/active` is moved to the room `tpl` by `upgradeStock`
  (step `activeAssignments`, before the series leave `tpl/active`, so no holder is without them in
  between): the same holder (account or group) gets `tpl:user` at `tpl` with the same mask, the
  old assignment ends. The new assignment carries the origin `module:tpl`, so it is not copied to
  agents a person invites later. Its holder now reads every series in `tpl` and in every room below
  it, drafts and retired series included (in 0.4 only the active ones); only the edition in force
  is used. To keep a holder to some rooms, end the assignment at `tpl` and assign `tpl:user` at
  those rooms. Only the room the kernel made for 0.4 is handled: a room named `active` below `tpl`
  that an account made is the tenant's own and is left as it is (`activeRoom.unconfirmed`).
- **`tpl:author` and other profiles of this module** at `tpl/active` stay where they are (the
  report names them in `activeRoom.left`) and keep the room; `tpl:author` there acts nowhere once
  the series are out. Assign them again at `tpl` or below and end the old ones by hand, then run
  `upgradeStock` again so that the room goes. A later version moves them as well.
- **Assignments of other modules' profiles** at `tpl/active` end where the kernel lets the
  carrier end them (`activeRoom.ended`, `endedProfiles`, `endedIds`): only where the carrier holds
  every right of the profile there, which in practice means reading profiles. One whose profile
  hands out `place`, `remove` or `grant` (`grant.reserved`), or has a right the carrier does not
  hold (`grant.beyond_own`), stays, is marked with a task for `tpl:admin` and keeps the room; end
  it by hand. The room held no objects of other modules in 0.4.
- **What stays and is reported** under `activeRoom.refused`: the copy of an agent a person invited
  (`delegated`; only that person or a tenant administrator ends it), an assignment of an agent
  account a person made (`delegated`), one of another module's agent account
  (`grant.agent_reserved`), an assignment the kernel refuses to end or move for the carrier
  (`grant.reserved`, `grant.beyond_own`, …; marked with a task for `tpl:admin`), one a placement
  rule made (`rule`; it ends with the rule), one without a profile (`profile`), one with the
  profile's rooms (`profileRooms`), a `tpl:user` without a readable holder (`holder`). End or
  assign them by hand, then run `upgradeStock` again (with `retryFailed` for marked ones).
- **Agents a person invited** keep their copy of `tpl:user` at `tpl/active`. Once the series are
  out of the room, that copy acts nowhere, and the moved assignment at `tpl` is not copied to them
  (its origin is `module:tpl`). The person, or a tenant administrator, assigns `tpl:user` to the
  agent at `tpl` and ends the copy at `tpl/active`; then the room can go.
- **`tpl:issuer`, `tpl:runner` and `tpl:generatedReader`** name no room, as in 0.4: assigned at
  the root room with the profile's rooms they act nowhere. Assign them at the rooms where documents
  are made (or lie, for `tpl:generatedReader`).
- **Changing a template** no longer happens at the template itself: make a draft, change it,
  publish it. A change counts only after publication; a waiting document is made from the edition
  that was in force when it was asked for.
- **Failed documents** (with the kernel's failure) are resolved only in the kernel's failure list,
  by `tpl:admin`, which holds the rights on the failure types at the root room; the page "Handle
  failed documents" calls that list. `tpl:steward` per room sees them and keeps `retry` and
  `discard` for documents without the kernel's failure (rejected ones not reported yet, waiting
  ones, failed ones of 0.4); for the others both answer `tpl.kernel_resolves`. There is now a waiting time
  between two attempts. Documents that had failed in 0.4 show as failed again once a drone has taken
  them once.
- **Documents marked "template changed" or "no edition in force"** from the stock
  (`rejectedWith` `tpl.template_changed`, `tpl.no_current`): retry them with the edition in force
  (`tpl:retry` with `edition: "current"`) right after the step; the schedule `failRejected`
  reports the rest within a minute. Once failed, the kernel's retry in its failure list makes them
  from the edition in force, if the series has one.
- **Trying a template:** asking for a document from a draft is no longer possible (in 0.4 it was
  for authors). Use `tpl:proof`. Waiting documents of templates that were drafts at the update are
  rejected with `tpl.no_current`; publish the draft, then retry them with the edition in force.
- **Batch runs:** assign `tpl:runner` in the target rooms, and give the carrier `tpl:system`
  `create` on the mark's type of each module that asks, in its target rooms. Runs of 0.4 stay
  readable where they lie.

For modules and scripts that call the module:

- `tpl:fail` is gone; failed attempts go to the kernel.
- `startRun` has a new form and creates no documents in the call; the old form (`limit`, continuing
  a run of 0.4) answers `tpl.bad_run`.
- `retry` without `edition` keeps the edition as it is (`same`).
- `request` at a limit answers `state: "rejected"` instead of `failed`.
- Whoever attaches `tpl:Rendering` in an order of their own sets `edition` to the edition in force
  and no `templateHash`.
- Freezing a waiting document fails with the kernel's `object.no_freeze` instead of
  `tpl.rendering_pending`.
- The drone filters are `@tpl:toRender`, `@tpl:toRenderOffice` and `@tpl:toRenderLatex`; the old
  names still work in this version only.

What happens to the data:

| Data | What happens |
|---|---|
| Templates of 0.4 | each becomes a series with edition 1: the template's technique, data rule, title pattern, texts and file, `legacyHash`, the assets moved to the edition. An active template's edition is numbered, frozen and in force; a retired one is retired as well; a draft stays a draft |
| Waiting documents | name the edition whose `legacyHash` is their template hash, or get `rejectedWith`: `tpl.template_changed`, `tpl.no_current` (the template was a draft), or the error of a final failure of 0.4 |
| Made documents, not frozen | `tpl:Generated` names its edition |
| Runs of 0.4 | get `tpl:RunReport` (`created`, or `closed` for a run that was not through) and name edition 1 |
| The room `tpl/active` | deleted when it holds nothing; otherwise kept and reported |
| Assignments at `tpl/active` | `tpl:user` moves to `tpl` (same holder, same mask) before the series leave the room; other profiles of `tpl` stay; other modules' profiles end where the carrier holds every right of the profile there; copies of invited agents and what the kernel refuses stay and are reported |
| Other assignments | stay as they are |

From 0.3 or earlier, first bring the stock over with 0.4.0-alpha.1 as its `MODULE.md` describes,
then update to this version. `upgradeStock` of this version still has the steps of 0.2 and 0.3
(`config`, `runs`, `jobs`, `requestRooms`, `marks`), so a stock of 0.2 that was not brought over
is taken apart as well.

## `upgradeStock`

Brings the stock of earlier versions over to this version, one bounded part per call, as the
carrier `tpl:system`. It needs no lifecycle hook and holds nothing back in the tenant; only, until
a series is brought over, nobody can ask for a document from it.

Who may call it: whoever may create `tpl:Config` in the room `tpl`, that is `tpl:admin` at `tpl` (or
above) and tenant administrators. Others get `rights.denied` (404) and nothing is written. Only a
person's account may start it, with a request of its own (`humanOnly`): agent accounts, drones
and module carriers get the kernel's `operation.human_only` (409), calls from module code, hooks,
schedules and generators `operation.direct_only` (409), before it runs.

| Parameter | Type | Meaning |
|---|---|---|
| `next` | object, optional | The `next` of the previous answer, unchanged. Without it the run starts from the beginning. It carries the version of its form (`"v": 4`); a `next` of an earlier version is refused with `tpl.bad_params`: start again without `next` |
| `retryFailed` | boolean, optional | Delete the failure marks first and try those objects again. Only with a run from the beginning. At most 25 marks per call; the rest follows with `next` |
| `dryRun` | boolean, optional | Only the step `templates`: every series goes through its transaction, which is ended with `dry_run` and rolled back. Nothing of the stock is written, no mark either (only the state of dry runs, `tpl:UpgradeState` with `dry`); the last answer names the series that would fail. While a series is in its dry transaction, its locks hold the template and its waiting documents, as in a real run Not with `retryFailed` (`tpl.bad_params`) |
| `limit` | integer 1 to 100, optional | Objects one call handles at most; default 50 |

Each call does a bounded part: at most `limit` objects, at most 20 pages read, no further object
after 5 seconds (the kernel stops an order after 10), and no further open job once 8 MiB of data
were copied. A call that stops early answers `more` and a `next`. If a call still ends with the
kernel's `module.timeout`, nothing of it was written: repeat it with the same `next` and a smaller
`limit`. The steps, in this order:

1. `clearFailures` (only with `retryFailed`): deletes the marks, at most 25 per call (the rest
   follows with `next`); their tasks end with them. A mark live references point at stays
   (named in `held`), and its object stays passed over.
2. `config`: the `tpl:Settings` of 0.2 become the one `tpl:Config`.
3. `runs`: runs of 0.1 that still lie in the room `tpl` move into the request room of their account.
4. `jobs`: every `tpl:Job` of 0.2 is taken apart where it lies (an open job becomes a waiting
   document; done, failed and incomplete jobs are deleted).
5. `requestRooms`: a request room that holds nothing but assignments is emptied and deleted;
   one that live references or the kernel's trial hold is kept and named in `held`.
6. `marks`: marks of 0.2 get the task of the role `tpl:admin`.
7. **`activeAssignments`**: the assignments of the room `tpl/active`, before the series leave it:
   a holder of `tpl:user` at `tpl` reads the series in `tpl/active` as well, so nobody is without
   them in between. The room is the one the kernel made for 0.4: a room below `tpl` named `active`
   (a `base:Room` search, as the kernel names only declared rooms) whose `created_by` is the
   kernel. A room of that name an account made is the tenant's own and is never touched
   (`unconfirmed`). Its assignments are read in the order of their ids, a page of 100 at a time
   (`query` with `room` and `references`: values and holder in one read), first all but `tpl:user`
   with the mask `read`, then those, so that an assignment without a mask moved first covers them:
   - `tpl:user` gets the same assignment at `tpl` (same holder, same mask) in one order that
     creates it, links its holder and deletes the old one. If the holder has `tpl:user` at `tpl`
     already without a mask or with the same mask, made by a person or an administrator (no
     origin) or by this module (`module:tpl`), the order only deletes the old one (`existing`);
     that assignment is read again just before. One made by a rule, by another module or copied
     to an invited agent does not count.
   - another profile of this module (`tpl:author`, …) stays (`left`);
   - a profile of another module ends (`ended`), where the kernel lets the carrier end it: the
     carrier must hold every right of the profile there (`grant.beyond_own` otherwise), and a
     profile that hands out `place`, `remove` or `grant` is reserved (`grant.reserved`);
   - not tried (`refused`): the copy of an invited agent (`delegated`), one without a profile
     (`profile`), one a rule made (`rule`), one with the profile's rooms (`profileRooms`), a
     `tpl:user` without one readable holder (`holder`).

   `blockers` is asked before each move and end; what it holds stays (`held`). A move or an end
   the kernel refuses for that assignment (`grant.reserved`, `grant.beyond_own`,
   `grant.agent_reserved`, `seat.…`, or `rights.denied` with the reason `delegated` for an agent
   account as holder) fails the call with `tpl.upgrade_object_failed`; the call with its `next`
   marks the assignment (cause `delegated` or the error id), reports it under `refused` and
   `failed`, and stops after it. A lock held for the moment (`lock.held`, `value.reserved`) is
   passed over the same way but without a mark (`failures.unmarked`); the next run tries it again.
   These refusals never lead to `tpl.upgrade_systemic`. `rights.denied` without that reason (the
   carrier's profile is not synced yet), `order.retry`, `tenant.busy`, `room.…` and `module.…`
   fail the call unchanged. Only moves and ends count against `limit`; the 5 seconds of a call
   stop it once it moved or read an assignment. `next` keeps the last assignment read, so what
   stays is read once per step.
8. **`templates`**: every template of 0.4 becomes a series with edition 1, **in one transaction of
   its own per template, together with its waiting documents** (see the table above). The first
   request of the transaction makes edition 1 (in every room of the template but `tpl/active`),
   moves the assets over to it, numbers, freezes and sets it in force for an active template, and
   takes the template out of `tpl/active`. The file of the template goes over by a pickup ticket
   that an earlier call took: a ticket module code takes is written in the call's own order, and a
   request of a transaction finds it only once that call is committed. A call that meets a
   template without a ticket takes the tickets of it and of up to 50 templates after it
   (`tpl:UpgradeTicket`, also in a dry run) and stops; the following calls use them. Only the
   ticket of the template met may fail the call: ahead, marked templates are passed over, and a
   failed ticket or the call's deadline ends the search with what was taken. A carrier that holds
   as many tickets as the kernel allows (`ticket.too_many`) waits (`waiting`); the wait never marks
   a template and ends when tickets are used up or lapse. The module keeps a ticket until the end
   of the template's transaction commits and sends it again after a rollback, an abort or a dry run
   (the kernel gives a held ticket back then; a dry run keeps its tickets for the real run). A
   ticket the kernel refuses (`ticket.invalid`: it lapsed after 24 hours, or another transaction
   holds it) is taken again for the next call, the third refusal marks the template. Some tickets
   stay valid but unrecorded for up to 24 hours and count against the kernel's limit of tickets
   per account: the ticket of a template that is marked or passed over (its record goes when the
   step ends), one replaced after the template's version changed, and those of calls of two
   administrators at the same time. The next requests bring the waiting
   documents of the series over, 100 per request (they name edition 1 or get `rejectedWith`). Then
   the transaction ends: all of it or nothing. A transaction may stay open across calls; the module
   keeps its id at the server in `tpl:UpgradeState` (one object in the room `tpl`), so a lost `next`
   does not leave it behind: a new run rolls it back and begins the series again. At most one
   transaction of `upgradeStock` is open per tenant. A template whose assets share a name, or whose
   `purpose` another series in use in the room has, gets a mark (`tpl.asset_name`,
   `tpl.purpose_taken`) instead; fix it and run with `retryFailed`. The step checks this itself
   before the transaction.
   A request or an end the kernel refuses marks the series **in the same call**, and the step goes
   on with the next one. A held lock (`lock.held`, `order.retry`, …) stops the call with
   `waiting: {"id", "errorId"}`; after three calls in a row without progress the series is marked.
   A transaction lost three times (expired, broken) marks the series with `tpl.upgrade_tx_lost`.
   An end whose answer was lost while the kernel still ends it (`ending`) is waited for
   (`waiting` with `tx.ending`), counting nothing. A call that fails after it began a transaction
   rolls it back before it answers; a transaction of the carrier younger than a minute that nothing
   names (a call that crashed) is waited for as well, until the rule below rolls it back.
   A request applied whose answer was lost is found by the growth of the transaction's count of
   objects, so no page of documents goes in twice.
   A series with more than 2 000 waiting documents is named in `largeSeries`; its documents go over
   in the step `documents`, outside the transaction. Once a transaction ended, the documents it
   rejected are reported to the kernel as failed for good (see [Retrying a rejected
   document](#retrying-a-rejected-document)); what does not fit into the call, the schedule
   `failRejected` reports.
9. **`documents`**: documents of 0.4 the step `templates` left (of a large series, or written in
   between) name their edition or get `rejectedWith` (table above).
10. **`openRuns`**: every run of 0.4 without a report gets one and names edition 1.
11. **`activeRoom`**: the same as `activeAssignments` over what is left in `tpl/active` once the
    series are out: after a run that went through `activeAssignments` only what stays (it is
    counted once per call), after a `next` of 0.5.0-beta.4 or earlier, which has no such step,
    everything. Then the room is deleted when it holds nothing; otherwise it is kept and reported
    with the number of its assignments and other objects. An assignment a mark passes over is named
    again by every later run, with the reason `marked`, and counted in `failed` each time.
12. `report`: only reads, in calls of its own: the marks, jobs, waiting documents, series, made
    documents and runs, section by section and page by page, without a limit of count; a call
    reads nothing more after 5 seconds and the next one goes on where it stopped (in `next`).

A run from the beginning over a stock that was brought over writes nothing. A run over a stock that
was taken over needs at least two calls (the step `templates` reads every series; the report comes
in a call of its own).

The answer of a call:

```json
{
  "config": { "merged": 0, "removed": 0 },
  "runs": { "moved": 0, "orphans": 0, "reported": 3, "closed": 1, "ids": ["…"] },
  "jobs": { "converted": 0, "finished": 0, "dropped": { "failed": 0, "incomplete": 0 }, "rehomed": 0 },
  "requestRooms": { "removed": 0, "kept": 0 },
  "marks": { "tasked": 0 },
  "templates": { "converted": 12 },
  "documents": { "linked": 30, "rejected": 2, "kept": 0, "frozen": 1 },
  "failed": 0,
  "failures": { "marked": 0, "cleared": 0, "unmarked": 0 },
  "more": true,
  "next": { "v": 4, "step": "documents", "…": "…" }
}
```

A call of the step `templates` may add `waiting` (a held lock it waits for) and `largeSeries` (at
most 50 ids). A dry run answers in addition `"dryRun": true`, `wouldFail` (at most 50 entries
`{"id", "errorId", "description"}`) and `count` (all series that would fail).
Its last call also reads the room `tpl/active` (one page of 100 assignments, nothing written):
`activeRoom` `{"dryRun": true, "wouldMove", "wouldEnd", "wouldEndProfiles", "wouldLeave",
"wouldLeaveProfiles", "wouldRefuse", "objects", "wouldRemove", "rooms"?, "more"?}`. The trial
transactions are rolled back, so the series of 0.4 and their assets still lie in the room: they
are not counted in `objects`, and `wouldRemove` assumes the step `templates` takes them all out.
Refusals only the kernel speaks (`grant.…`, an agent account as holder) are not foreseen, so
`wouldEnd` and `wouldRemove` are upper bounds: a profile of another module that the carrier may not
end is counted in `wouldEnd`. Marked assignments count in `wouldRefuse`. A room named `active` of
the tenant's answers `{"dryRun": true, "unconfirmed": "<id>"}`.

The last answer of a run (without `more`) adds what is left of the stock, read only:

```json
{
  "jobs": { "left": 0, "frozen": 0, "marked": 0, "…": "…" },
  "jobType": "free",
  "renderingRooms": { "rooms": [ { "room": "…", "open": 4, "failed": 1 } ] },
  "templates": { "converted": 0, "left": 0, "duplicatePurpose": [], "marked": 0 },
  "documents": { "linked": 0, "rejected": 0, "kept": 0, "frozen": 0, "left": 0, "converted": 32 },
  "runs": { "moved": 0, "orphans": 0, "reported": 0, "closed": 1, "ids": ["…"] },
  "activeRoom": { "removed": true },
  "stock": "converted"
}
```

- `jobs`: jobs of 0.2 still there (`left`), of them frozen (`frozen`, a part of `left`: a frozen
  job is taken apart like any other by a further run), and marked ones (`marked`); `jobType` is
  `"free"` when none is left or marked, else `"held"`.
- `templates.converted`: series made in this call. `templates.left`: templates of 0.4 not yet
  brought over; `duplicatePurpose`: series in use that share a purpose in a room (at most 50 ids);
  `marked`: series with a mark.
- `documents.linked`: documents that now name their edition; `rejected`: waiting documents that
  got `rejectedWith`; `frozen`: made documents left as they are because they are frozen; `left` and
  `converted` (last answer): documents still to bring over and brought over.
- `runs`: `moved` and `orphans` (runs of 0.1), `reported` (runs of 0.4 given a report in this
  call), `closed` and `ids` (at most 50): in a call the runs of 0.4 closed in it, in the last
  answer all closed runs of the tenant. Have them started again.
- `activeRoom`: both steps over the room answer under this key. In the call of the step
  `activeRoom` `{"removed": true}`, `{"kept": true, "assignments": n, "objects": m, "more"?: true}`
  (what still lies in the room) or `{"kept": true, …, "held": true}`; a call that stops within a
  step, or ends `activeAssignments` having done something, answers `{"open": true}`. Each adds what
  the call did, only the counters that are not zero: `moved` (`tpl:user` moved to `tpl`),
  `existing` (of them, those whose holder had it there), `ended`, `endedProfiles` (by profile),
  `endedIds` (at most 50), `left`, `leftProfiles` (profiles of this module left in place),
  `refused` (`{"count", "items"}`, at most 50 items `{"id", "profile", "reason"}`; `reason`
  `delegated`, `profile`, `rule`, `profileRooms`, `holder`, `marked` for one a mark passes over, or
  the kernel's error id). A refused assignment the kernel refused is also counted in `failed`, in
  the call that marks it and, as `marked`, in every later run; one refused without a try
  (`delegated` by origin, `profile`, `rule`, `profileRooms`, `holder`) gets no mark and no task,
  and is reported again by every run. A room named `active` of the tenant's adds `"unconfirmed":
  "<id>"` and is not touched. The last answer of a run adds what is left: `{"removed": true}`, or
  `{"kept": true, "room": "<id>", "assignments": n, "profiles": {"<profile>": n}, "more"?: true}`
  (the assignments still at the room by profile, one page of 500). End or reassign what stays by
  hand, then run again.
- `renderingRooms`: the rooms where documents with `tpl:Rendering` lie, with waiting (`open`) and
  failed ones; at most 50 rooms named (`more: true` if there are more).
- `stock`: `"converted"` once no template of 0.4, no document to bring over and no mark of a
  series is left, else `"open"`; from the full counts.
- `failed`, `failedIds` (at most 50): objects passed over; in the last answer the totals of the
  failure marks in the tenant.
- `held` (only when there are any): objects of the module a step would have deleted but left
  standing, because live references point at them or the kernel's trial refused (see
  [Deleting and references](#deleting-and-references)): `{"count", "items"}`, at most 50 items
  `{"step", "id", "errorId", "references"?, "hidden"?}`. A later call tries them again.

**A failing object.** A write that fails aborts the whole call: the kernel has no savepoints and
rolls back everything the call wrote. The call answers `tpl.upgrade_object_failed` (409) with
`params.id`, `params.step`, `params.cause` and `params.next`: the start of the failed call with the
object in `skip`. Calling again with that `next` passes the object over and writes a mark
`tpl:UpgradeFailure` with its task. Later runs pass a marked object over, until a run with
`retryFailed` deletes the marks. If writing the mark fails too, the answer is
`tpl.upgrade_mark_failed` (409) with a `next` that passes the object over without a mark.

Kernel errors that are not about one object (`order.retry`, `module.…`, `rights.denied`,
`placement.…`, `room.…`, `grant.…`, `config.…`) are passed on unchanged and never lead to a mark;
repeat the call once the cause is gone. An object the carrier cannot read answers
`object.not_found` (the kernel reads first) and counts as a matter of that object. An end of a
series' transaction that answers `order.retry`, `tenant.busy` or `server.busy` is repeated by the
module: the call waits (`waiting`) and the next one ends the transaction again; if the kernel aborted
it meanwhile, that call marks the series with the kernel's error. The third such end in a row marks
the series and rolls the transaction back; a dry run ends the same way. A lock or a reserved value
met at the end (`lock.held`, `value.reserved`) aborts the transaction: the series is marked at once.
A transaction that expired between two calls, or that the end finds expired, is begun again, at
most three times (then `tpl.upgrade_tx_lost`). If objects fail three times with the same error id (other
than `lock.held` and the module's own `tpl.…` findings) in one run, the run stops with
`tpl.upgrade_systemic` (409).

**Transactions of the carrier left behind.** A transaction of the carrier older than a minute that
neither `tpl:UpgradeState` nor a run (`tpl:RunPending.tx`) names is rolled back, at the start of
each `upgradeStock` call and once per run of the schedule `failRejected`.

## Filters and aspects

| Filter | Type | Condition | For |
|---|---|---|---|
| `@tpl:toRender` | `tpl:Rendering` | `worker = 'templates' and _frozen = false and rejectedWith.empty()` | drones of the worker `templates` |
| `@tpl:toRenderOffice` | `tpl:Rendering` | `worker = 'templates-office' and _frozen = false and rejectedWith.empty()` | drones of `templates-office` |
| `@tpl:toRenderLatex` | `tpl:Rendering` | `worker = 'templates-latex' and _frozen = false and rejectedWith.empty()` | drones of `templates-latex` |
| `@tpl:rejected` | `tpl:Rendering` | `rejectedWith.exists() and failedAt.empty()` | documents the module rejected and has not reported yet; the schedule `failRejected` |
| `@tpl:failedRenderings` | `tpl:Rendering` | `failedAt.exists()` | failed documents, for the steward in its rooms |
| `@tpl:runPending` | `tpl:RunPending` | `_frozen = false` | the operations drone `templates-run` |
| `@tpl:activeTemplates` | `tpl:Template` | `retiredSince.empty()` | series that are not retired |

A document with an open failure or in its waiting time is left out by the kernel's lock; the
drones filter nothing for it. `@tpl:failedRenderings` reads `failedAt` of the kernel's failure type;
a filter shows only what the caller reads.

Aspects:

- `templates`: series grouped by `kind`, with `name`, `kind`, `forType`, `purpose` and the number
  of the edition in force; their editions as a folder, each with its file, `sample.json`,
  `description.md` and its assets (writable while it is a draft); the waiting documents as a tab,
  filled for whoever reads `tpl:Rendering`.
- `runs`: runs with `requestedAt`, `total`, `created`, the series and the edition number, and their
  waiting documents as a tab. The progress comes from [`runState`](#runstate).
- `renderings`: waiting documents grouped by worker, with the series, the edition number,
  `rejectedWith`, the data as `data.json` and the text of a rejection.

## Pages

The module brings three pages for the browser frame. Who sees a page is a matter of visibility;
every call a page makes is checked by the server with the caller's rights. Someone who holds only
`tpl:user` sees no page of the module. The two `work` pages carry an icon from `i3cm/ui/icons/`
(`templates.svg`, `failed.svg`; the kernel's `typecat` refuses a `work` page without one), drawn in
the colour of the text.

| Page | Level | Title | Listed for |
|---|---|---|---|
| `main` | `work` | Maintain templates | whoever may write `tpl:Template` in the room `tpl` (`tpl:author`) |
| `renderings` | `work` | Handle failed documents | holders of `tpl:steward` at any room |
| `config` | `moduleadmin` | Template settings | whoever may write `tpl:Config` in the room `tpl` (`tpl:admin`); transitional, until the kernel's shared settings page shows a module's configuration |

What the pages do, their calls and their tests are described in
[docs/developer/pages.md](docs/developer/pages.md).

## The data of a document

The attribute `dataRule` of the edition says how the data are read. It is JSON. A caller that
gives `data` skips the rule (see [`request`](#request)).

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
a limit of the processing: the document is created rejected, with `rejectedWith`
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
- The text ends when the document is made (`store`) or discarded. On a failed document it stays, so that a retry can repeat it.
  Once the document is made only the hash stays, in `tpl:Generated`.
- The text is the JSON with object keys in sorted order and no extra white space. Equal
  data give equal text.
- `dataHash` is `sha256:` followed by the hex SHA-256 of this text. The same data give the
  same hash on any day.
- A data text larger than 4 MiB is not stored: the document is created rejected, with
  `rejectedWith` `tpl.data_too_large` and without data (see [`request`](#request)).

The document lies in one room, the room of the first object. With `follow`, with an
operation or with several objects, the data can come from objects in other rooms. These
data then land in the target room, where everyone who reads the room sees the document.
The module does not narrow this. The author scopes the data rule so that a
document holds only what belongs in the room it goes to.


### E-invoices

An edition with `eInvoice` makes invoices with an embedded electronic invoice. The worker
`templates` then reads the invoice from the document's data, computes its amounts and writes
the XML. So the data of such an edition are not free: the data rule must deliver the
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
  do not fit fail at the drone, with an error id `einvoice.…` reported to the kernel.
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

Runs of white space become one space, and the title is cut to 200 characters. An edition
without `titlePattern` uses the series' `name`.

The title is set when the document is created, and a document needs one. A `titlePattern`
that is blank, or whose result is empty, gives the series' `name`; if that is blank too,
the title is `Document`. The parameter `title` of `request` goes before all of them.

| Pattern | Data | Title |
|---|---|---|
| `Rechnung {number}` | `{"number": "R-1"}` | `Rechnung R-1` |
| `{n}. Mahnung {missing} {o}` | `{"n": 3, "o": {}}` | `3. Mahnung` |
| `offen {` | any | `offen {` |
| `Rechnung {invoice.number}` | `{"invoice": {"number": "R-1"}}` | `Rechnung R-1` |
| `{a.b.c.d}` | `{"a": {"b": {"c": {"d": "x"}}}}` | empty: the path is too deep |


## Operations for authors

Operations are called as `POST /v1/modules/tpl/ops/{op}`. A draft is changed directly through the
API with the rights of `tpl:author` (its file, fields, texts and assets); the hooks `checkEdition`
and `checkTemplate` check every order at its end. These operations bundle what takes more than one
step. Every order that changes a series starts by holding it (`hold`), so that two concurrent calls
never leave two drafts.

Who may call them: `draft`, `publish`, `discardDraft`, `retire`, `revive` and `proof` need `write`
on the series (`tpl:author` at its room); `check` needs `read` on the edition; `cloneAsNew` needs
`read` on the edition and the rights to create a series with its edition where it goes. Otherwise
`tpl.not_found` (no read) or `rights.denied` (no write).

| Operation | Parameters | Answer | What it does |
|---|---|---|---|
| `draft` | `template`; `engine`, `output` (for a series without an edition in force) | `{edition, created}` | Returns the draft of the series; if there is none, makes one in the caller's order: a [copy](#copies-of-editions) of the edition in force (fields, texts, the file, every asset), or an empty edition with `engine` and `output`. `created: false` when the draft existed |
| `check` | `edition` | `{findings}` | What keeps the edition from being published, without rendering (below) |
| `publish` | `template`; `draft` (optional, the draft's id) | `{edition, number}`, or `{edition, number, already: true}` | Checks the draft, numbers it (highest number + 1), freezes it and links it as `current`, in one order of the carrier. With `draft` naming an edition that is published already, answers `already: true` and writes nothing (a repeat after a lost answer) |
| `discardDraft` | `template` | `{edition, discarded: true}` | Deletes the draft with its assets, in the caller's order. A task on the draft with the module's role or with none, on which the author holds no right, the carrier takes off first; a task with another module's role stays, and the delete is then refused with the kernel's error; one with linked sub-tasks or occurrences stays too, and those links make `discardDraft` answer `tpl.referenced`. A task on an asset of the draft is not taken off. A series of 0.4 loses its field `status` with it and stays brought over. While a live object outside the draft points at it: `tpl.referenced`, nothing written |
| `retire` | `template`, `reason` (optional) | `{template, retired: true}` | Attaches `tpl:Retired` with `retiredSince`, `reason` and `retiredBy` (the caller), in the caller's order. Retiring a retired series changes nothing |
| `revive` | `template` | `{template, retired: false}` | Takes `tpl:Retired` off |
| `proof` | `template`, `room`; `object` or `data` (optional), `title` (optional) | `{document, edition, state, findings}` | Makes a frozen copy of the draft marked `proof` (never numbered, never in force) and a document from it in `room`, with `tpl:Rendering.proof`, in one order of the carrier. The data: `data`, else read from `object` with the draft's data rule in the caller's identity (an object not of the series' `forType` is refused with `tpl.wrong_type`), else the draft's text `sample`, else `{}`. `findings` are those of `check` for the draft. The caller needs the rights of [Who may ask for a document](#who-may-ask-for-a-document) in `room`. A drone makes it like any document |
| `cloneAsNew` | `edition`, `name`; `room`, `purpose` (optional) | `{template, edition}` | A new series (with `kind` and `forType` of the old one, `purpose` as given) whose draft is a [copy](#copies-of-editions) of the edition, in the caller's order, without the link to its source (ending it needs `write` on the copy); default room is the room of the old series |

`check` answers a list of findings `{level, id, params}`:

| Level | Id | When |
|---|---|---|
| `error` | `tpl.no_file` | The edition has no template file |
| `error` | `tpl.broken_template` | The technique cannot be written: `params.reason` `output`, `pdfRoute`, `pdfStandard` or `eInvoice` |
| `error` | `tpl.asset_name`, `tpl.bad_asset`, `tpl.too_many_assets` | Assets share a name, one is called `template` or cannot be read, more than 100 |
| `error` | `tpl.bad_data_rule` | The data rule is not valid |
| `warning` | `tpl.bad_sample` | The text `sample` is not a JSON object |
| `info` | `tpl.placeholders_unchecked` | Always: the placeholders of the file are not checked against the sample yet; make a proof |

`publish` also publishes the draft of a retired series (it stays retired until `revive`). It
refuses a series without a draft
(`tpl.no_draft`), and a draft with findings of level `error` (`tpl.check_failed`, with the
findings in `params.findings`). The copies of `draft`, `proof` and `cloneAsNew` take at most 100
assets (`tpl.too_many_assets`); a clone only when the caller reads all of the edition (`tpl.copy_incomplete`).

Freezing an edition directly through the API is refused (`tpl.publish_only`): `tpl:author` holds no
`freeze`, and the hook `checkEdition` refuses it for everyone but the carrier.

## Operations for people

This section is the contract for callers: `request`, `startRun`, `cancelRun`, `retryRun`, `state`,
`runState`, `retry` and `discard`. The contract for drones is a section of its own,
[The drone contract](#the-drone-contract). Errors have the form described under
[Errors](#errors).

### `request`

Asks for one document. Checked first, in the caller's identity: the series can be read, is brought
over, not retired and has an edition in force; every object can be read and carries the series'
`forType`; the caller may create a document with `tpl:Rendering` where it will go.

| Parameter | Type | Meaning |
|---|---|---|
| `template` | string, required | Id of the series |
| `object` | string, optional | The object the document is about (first in the list) |
| `objects` | list of strings, optional | Further objects; together with `object` at most 50 |
| `data` | object, optional | The data of the document; then the data rule is not used and no data operation runs |
| `room` | string, optional | The room the document goes to; default see [Where the document goes](#where-the-document-goes) |
| `title` | string, optional | The document's title; default from the title pattern |
| `documentDate` | `YYYY-MM-DD`, optional | The document's date; default today (UTC) |
| `mark` | object, optional | The mark of a module that asks (see [The mark of a requesting module](#the-mark-of-a-requesting-module)) |

The operation reads the data and writes in **one order of the caller**: the `dms:Document` with
`title` and `documentDate`, linked to the objects it concerns (`concerns`); `tpl:Rendering` with
the series, **the edition in force**, the requester, the worker, `requestedAt` and `dataHash`; the
text `tpl:renderingData`; and the mark.

```json
{ "template": "T", "object": "I", "mark": { "type": "fibu:Unsent", "values": { "channel": "mail" } } }
```

```json
{ "document": "D", "title": "Rechnung R-1", "dataHash": "sha256:…", "state": "open" }
```

**At a limit of the processing** (data over 4 MiB, an end of `follow` with more than 100 objects)
the request is not refused: the document is created without data, with `rejectedWith` and the text
`rejectedDetail`, and the answer is `state: "rejected"` with `dataHash: null`. See
[Failures](#failures).

Refused (nothing written): `tpl.bad_params` (also for a parameter `document`: use `retry` or
`discard`), `tpl.not_found`, `tpl.not_converted`, `tpl.series_retired`, `tpl.no_current`,
`tpl.wrong_type`, `tpl.too_many_objects` (more than 50 objects), `tpl.no_target_rights`,
`tpl.target_ambiguous`, `tpl.bad_data_rule`, `tpl.operation_not_allowed`. If an edition was
published between reading and writing, the hook refuses the order with `tpl.edition_not_current`;
asking again takes the new edition. Errors of the kernel and of a data operation pass unchanged.

### `startRun`

Starts a batch run (see [Batch runs](#batch-runs)). The caller needs `tpl:runner` and the rights
of [Who may ask for a document](#who-may-ask-for-a-document) in the target room.

| Parameter | Type | Meaning |
|---|---|---|
| `template` | string, required | Id of the series |
| `room` | string, required | The target room: the run and its documents go there |
| `type` | string | The type of the objects; required unless `objects` is given; must be the series' `forType` if it has one |
| `where` or `filter` | string | The condition: a `where` expression, or a named filter (`ns:name`); one of them with `type` |
| `objects` | list of strings | Instead of `type` and a condition: the objects, at most 20 000, each once |
| `documentDate` | `YYYY-MM-DD`, optional | The date of the documents; default the day they are created |
| `mark` | object, optional | The mark of the module that asks, put on every document |
| `run`, `after` | strings | Continue a selection: the `run` and the `next` of the previous answer |

The operation checks the rights once, then selects in the caller's identity, by id ascending, until
its time runs out (5 s), and has the carrier write the run in the target room: `tpl:Run` with the
series, the edition in force, the requester, the selection and the mark, and, once the selection is
complete, `tpl:RunPending` with `phase: "check"` (or `tpl:RunReport` for an empty run). **No
document is created in the call.**

```json
{ "run": "R", "total": 1200, "more": false }
```

With `more: true` the answer carries `next`; call again with `{"template", "room", "run": R,
"after": next}` (and the same `objects`, if the run was started with a list). A call with `run` and
an `after` that is not where the selection stands writes nothing and answers where it stands, so a
lost answer can be repeated.

Errors: `tpl.bad_params` (also an object given twice, or a link of the mark under a reference its
type does not declare), `tpl.bad_run` (the parameter `limit` of 0.4, or a run of 0.4),
`tpl.no_target_rights`, `tpl.mark_denied` (the carrier may not attach the mark in the target room,
or the caller may not read the target of a link of the mark: the carrier sets the links on every
document), `tpl.wrong_type`, `tpl.not_readable` (an object of the list cannot be read or is
of the wrong type), `tpl.run_too_large` (more than 20 000 objects), `tpl.not_requester` (continuing
someone else's run), and those of the series as for `request`. A selection that fails while it is
continued deletes the run.

**Send `startRun` with an `Idempotency-Key`.** Without it, a repeat after a lost answer creates a
second run. An automatic caller must send it.

### `cancelRun` and `retryRun`

For the account that started the run, and for whoever may create `tpl:Resolve` at the run (the
steward of its room); otherwise `tpl.not_requester`.

- `cancelRun {run}` → `{run, cancelled}`. A run with work left gets `tpl:RunCancel` in the
  caller's own order; the next `stepRun` ends it with `outcome` `cancelled`. A run whose selection
  never ended is deleted (`deleted: true`); while a live object outside the run points at it, the
  run stays and the call answers `tpl.referenced`; once the reference is removed, the next
  `cancelRun` deletes it. A run that has ended answers `cancelled: false`.
- `retryRun {run}` → `{run, done}`. A run stopped by a missing piece (`tpl:RunMissing`) goes on:
  the notes go, phase `check` starts again at `created`, the module's task goes. A run without work
  left answers `tpl.bad_run`.

Both refuse a run that carries `tpl:RunPendingFailure` with `tpl.kernel_resolves`, and a run of 0.4
with `tpl.bad_run`.

### `state`

How far a document is, for whoever reads the document (the part `dms:Document`); otherwise
`tpl.not_found`. It answers no data.

```json
{ "state": "failed", "template": "T", "edition": "E", "number": 3, "requestedAt": "…",
  "failure": { "errorId": "template.compile_failed", "message": "…", "attempts": 3, "failedAt": "…" },
  "frozen": false }
```

`state` is `open`, `rejected` (with `failure.errorId` the `rejectedWith`), `failed`, `done` or
`none` (see [The states of a document](#the-states-of-a-document)). `edition` and `number` name the
edition the document is or was made from (for a document of 0.4, the edition with its hash).

### `runState`

How far a run is, for whoever reads the run.

| Parameter | Meaning |
|---|---|
| `run` | The run, required |
| `after` | The `next` of the previous answer: counting goes on there |

```json
{ "stage": "creating", "total": 1200, "created": 650, "open": 500, "failed": 0, "done": 0,
  "released": 0, "next": "500" }
```

`stage` as in [Batch runs](#batch-runs). One call counts at most 500 documents of the run (`open`,
`failed`, `done`, `released`); with `next` there are more. The last answer (`next: null`) adds
`gone`, the documents created but no longer there (discarded or deleted). A failed run adds
`failure`; a run with missing objects adds `missing: {count, entries}` (at most 50 entries
`{id, reason, errorId}`).

### `retry` and `discard`

Both take `document` or `documents` (together at most 50) and check every document first, then
write: the kernel has no savepoints, so `refused` names only what a check refused, and an error of
the kernel fails the whole call.

**`retry {document | documents, edition?}`** → `{retried, refused}`, for `tpl:steward`. It puts a
waiting document back, made from the edition asked for:

- `edition`: `same` (default: the edition it names), `current` (the edition in force of its series),
  or the id of a published edition of the same series. Another value is `tpl.bad_params`.
- It takes `rejectedWith` and `rejectedDetail` off, links the edition, sets the worker of the
  edition, and takes the module's task off.
- Refused per document (in `refused`): `tpl.not_found` (no document with `tpl:Rendering`, or the
  caller is no steward there), `tpl.document_frozen`, `tpl.content_present`, `tpl.rendering_open`
  (nothing would change: the document waits with that edition already).
- Refused for the whole call: `tpl.kernel_resolves` (the kernel's failure hangs on it: resolve it in
  the failure list), `tpl.not_retryable` (rejected at a limit, or without data: discard it and ask
  again), `tpl.no_current`.

**`discard {document | documents}`** → `{discarded, released, refused}`, for `tpl:steward` and for
the account that asked for the document (if it reads it). It ends documents still waiting:

- If the carrier may delete the document (every type on it), it deletes it. A task on it is
  taken off first, in the same order, and the marker the tasks module keeps on an open task
  (`tasks:Open`, `tasks:Escalation`) goes with it: those types do not count.
- Otherwise the carrier takes the module's parts off and the caller deletes the document with its
  own rights, in a second order of the same operation. If the caller may not delete a type on it
  either: `tpl.foreign_type` in `refused`, with the types.
- A document someone put a file into stays, without the module's parts (`released`).
- Refused per document: `tpl.not_found`, `tpl.document_frozen`, `tpl.kernel_resolves`, and a
  document a live object outside the call still points at (`tpl.referenced`, with `references`
  and `hidden`; see [Deleting and references](#deleting-and-references)) or whose delete the
  kernel's trial refuses (its error id, such as `blockers.unavailable`). The others go.

### Repeating a call

The kernel takes a header `Idempotency-Key` on `POST /v1/modules/tpl/ops/{op}`. Callers must use
it where a repeated call would otherwise run twice:

| Call | Without the header, a repeat | Header |
|---|---|---|
| `request` | creates a second document | required for a call that may be repeated |
| `startRun` without `run` | creates a second run | required |
| `startRun` with `run` | answers where the selection stands | recommended |
| `publish` | with `draft`: answers `already: true` | recommended |
| `draft`, `proof`, `cloneAsNew` | `draft` returns the draft; `proof` and `cloneAsNew` make a second copy | recommended |
| `state`, `runState`, `check` | answer the same | not needed |
| `retry` | lists the document in `refused` with `tpl.rendering_open` | recommended |
| `discard` | finds the document no more | recommended |
| `renderInput` | answers the same | not needed |
| `store` | answers `tpl.not_found`: the rendering part is gone | required |
| `stepRun` | does the next portion | the drone's own key |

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
   of the namespace `tpl` (the module sets the links of `tpl:Rendering` itself),
   more than 20 links.
   Everything else (the right to attach the type, its required values, the hooks of its module)
   the kernel checks in the caller's order; its errors come back unchanged and nothing is
   written.
3. The module `tpl` never reads or writes the mark otherwise. `store` leaves it as it is.
   `tpl:Rendering` is taken off in the same order that sets the content and attaches
   `tpl:Generated`, and a document that carries `tpl:Rendering` cannot be frozen
   (`@noFreeze`).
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
6. A document that fails for good keeps its mark. The module asks [`tpl:state`](#state). A batch
   run (`startRun` with `mark`) puts the mark on every document of the run.
7. A module that creates the document itself (`create` with `dms:Document`, `tpl:Rendering`, the
   links `template`, `edition` and `requestedBy` and the text `tpl:renderingData`, in one order)
   is held to the rules of `request` by the hook `checkRendering` (see [Hooks](#hooks)): series in
   use, **`edition` the edition in force**, its worker, requester, data within 4 MiB, no
   `templateHash`. `request` is the simpler way.
8. With `data`, or when the module creates the document itself, the edition's data rule does
   not apply: the data are what the module gives.
9. Whoever asks needs the rights of [Who may ask for a document](#who-may-ask-for-a-document),
   also the carrier of the module when its operation writes as its carrier.


## Base templates of other modules

A module that needs documents, for example invoices, can bring its base templates along. The
attribute `purpose` of the series is how it finds them again: `<ns>:<purpose>`, for example
`accounting:invoice`, set by the module that brings the series, unique per room among series that
are not retired (`tpl.purpose_taken`).

What the module does when it is activated or upgraded:

1. Query `tpl:Template` in its room with `purpose = '<ns:purpose>'`.
2. If one exists, do nothing. Never overwrite it: an author may have published a new edition.
3. If none exists, create in one order the series (`name`, `kind`, `purpose`, `forType`), its draft
   edition (`engine`, `output` and the rest, the template file as content) and one `tpl:Asset` per
   file, linked to the edition. The creating account needs the rights of `tpl:author` in the room.
4. Call `tpl:publish` for the series **in a later order** (a later call or run of a schedule), not
   in the order that created the edition: an edition that another account wrote in the same order
   is refused with `tpl.publish_only`.

The step is idempotent. An upgrade of the module never replaces a series a tenant has adapted; to
bring a new version of a base template, leave it to an author (a new draft) or use a new purpose.
The module then asks for documents with `tpl:request`, naming the series it found; `request`
always takes the edition in force.

## The drone contract

This section is what drones must implement. A drone uses only `renderInput` and `store`, or, as the
operations drone, `stepRun` and `failRun`; failed attempts go to the kernel. The worker
components, their task, their inputs and their error ids are unchanged.

### Renderers

One configuration per worker:

| | `templates` | `templates-office` | `templates-latex` |
|---|---|---|---|
| Filter to wake and lock | `@tpl:toRender` | `@tpl:toRenderOffice` | `@tpl:toRenderLatex` |

The former names `@tpl:openRenderings`, `@tpl:openOfficeRenderings` and `@tpl:openLatexRenderings`
are gone: a drone configured with one of them finds no work.

- The type of the filters and the processing type is `tpl:Rendering`. The lock by filter leaves
  out documents with an open failure and in their waiting time; the drone filters nothing for it.
- The drone's account holds `tpl:renderer`, assigned with the profile's rooms. With it the drone
  reads the part `tpl:Rendering` wherever the document lies, reads series, editions and assets, and
  may create `tpl:Attempt` (the right the lock and the two operations ask for). It does not read
  the document itself.
- Input: `tpl:renderInput {id}`. Result: `tpl:store`. **Failed attempt:** `POST /v1/objects/{id}/fail`
  of the kernel with `{"type": "tpl:Rendering", "message", "final", "tool", "toolVersion", "log"}`,
  after rolling back the drone's own work. `tpl:fail` is gone (`module.unknown_operation`).
  - `message`: `<errorId>: <description>`, at most 1 000 characters together, nothing of the
    document's content. For an error of `renderInput`, its `error_id` and `description` unchanged
    (the module keeps them under 900 characters). For an error of the worker, the worker's error id
    and its text.
  - `final`: `params.final` of an error of `renderInput`; for an error of the worker, as the drone
    classifies it.
  - `tool`: the worker's name; `toolVersion`: its version; `log`: technical details only, never
    data of the document.
- The kernel attaches `tpl:RenderingFailure` (failure context `tpl:render`) at the third attempt
  or a final one. The drone never reads or writes it.

**Final error ids of `renderInput`** (`params.final: true`; for a drone that does not read
`params.final`, the list of failed ids): `tpl.rejected`, `tpl.broken_rendering`,
`tpl.template_changed`, `tpl.no_current`, `tpl.data_too_large`, `tpl.no_data`. Every other error
of `renderInput` with an id `tpl.…` carries `params.final: false`, among them `tpl.not_converted`
(the series is not brought over yet).

`tpl:renderer` holds no write right. The drone locks documents by its filter through the right to
create `tpl:Attempt`, and the kernel's `fail` accepts its report under that lock: one counted
attempt per lock and document; a repeat under the same lock answers `"counted": false`. Report
only for documents the drone holds locked.

How a renderer reacts to an answer of `renderInput` or `store`:

| Answer | Meaning | The drone |
|---|---|---|
| An error with `params.final` | the document cannot be made this way, or not now | reports it to the kernel with that `final` |
| `tpl.not_found` (404), `tpl.rendering_closed` (409), `tpl.document_frozen` (409) | made, discarded, deleted, failed already, or no longer changeable | drops it; no report |
| `tpl.not_a_renderer` (400) | the account lacks `tpl:renderer`, or a `tpl:Attempt` is attached to the document | logs a configuration error; no report |
| `ticket.invalid` of `store` | the upload ran out or was used | uploads again and calls `store` with the new ticket and a new `Idempotency-Key` |
| Other errors of the kernel (`lock.held`, `order.retry`, `version.changed`, any 5xx) | not a failure of the document | releases its lock and tries again later |

A lost answer: repeat `store` with the same `Idempotency-Key` and body; the kernel answers as the
first time. Without the header a repeated `store` answers `tpl.not_found` (the document is made).

### `renderInput`

Parameters: `id`, the document. Answer:

```json
{
  "worker": "templates",
  "task": { "engine": "typst", "output": "pdf", "data": { "number": "R-1" }, "locale": "de-DE",
            "today": "2026-11-29", "name": "Rechnung R-1", "pdfStandard": "a-3b" },
  "inputs": [
    { "name": "template", "object": "E", "sha256": "aa…" },
    { "name": "logo.png", "object": "A1", "sha256": "bb…" }
  ]
}
```

- `worker`: the worker of the rendering. A drone renders only with the worker named here.
- `task`: the worker's task, passed on unchanged (see [Task](README.md#task)): `engine`, `output`,
  `locale`, `pdfStandard` and `eInvoice` from the edition; `data` from the text
  `tpl:renderingData`; `today` from the document's `documentDate`; `name` from its title.
- `inputs`: `{name, object, sha256}`. The first entry is `template`: the **edition** the document
  names, whose content is the template file. The assets of the edition follow, sorted by name. The
  drone reads each content with its own right and compares it with `sha256`.

The edition is read by its id and is frozen, so the answer stays the same for the same document.
A document of 0.4 not brought over yet (without `edition`) is read through the published edition
of its series whose `legacyHash` is its template hash. `state` finds the edition of a made
document of 0.4 the same way, only in the document's series.

Errors:

| Error id | Status | Final | When |
|---|---|---|---|
| `tpl.bad_params` | 400 | no | `id` is missing |
| `tpl.not_found` | 404 | no | The drone cannot read the object, or it carries no `tpl:Rendering` |
| `tpl.not_a_renderer` | 400 | no | The caller may not create `tpl:Attempt` on the document |
| `tpl.rendering_closed` | 409 | no | The document carries the kernel's failure (or a final failure of 0.4) |
| `tpl.content_present` | 409 | no | The document has a content already |
| `tpl.rejected` | 409 | yes | The document carries `rejectedWith`; the description is `<rejectedWith>: <rejectedDetail>` |
| `tpl.broken_rendering` | 400 | yes | No edition, an edition not published, no series, another worker than the edition gives, data not JSON, no date |
| `tpl.no_data` | 422 | yes | The rendering holds no data |
| `tpl.data_too_large` | 422 | yes | The data text is larger than 4 MiB |
| `tpl.template_changed` | 409 | yes | A document of 0.4 whose template hash names no edition |
| `tpl.no_current` | 409 | yes | A document of 0.4 whose template was a draft when it was brought over |
| `tpl.not_converted` | 409 | no | A document of 0.4 whose series is not brought over yet |
| `tpl.too_many_assets`, `tpl.bad_asset` | 422 | no | More than 100 assets, an asset called `template` |

Errors of the kernel are passed on unchanged.

### `store`

Sets the worker's result as the document's content.

| Parameter | Type | Meaning |
|---|---|---|
| `id` | string, required | Id of the document |
| `status` | string, required | Must be `done`; failures go to the kernel |
| `upload` | string, required | The kernel's ticket (`tk_…`) for the drone's file |
| `mediaType` | string, required | Media type of the file; it must fit the edition's `output` |
| `filename` | string, optional | File name; default the document's title |
| `metrics` | object, optional | Returned in the answer, not stored |
| `toolVersion` | string, optional | Recorded in `tpl:Generated`; default the worker's name |

The file must be what the edition promises. Any other media type is refused with
`tpl.bad_params` (`params.param` is `mediaType`).

| Edition `output` | Media type |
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

What the operation writes, as the carrier, in one order valid only for the version of the document
it read: the file as the document's content; `tpl:Rendering` taken off (its texts ended, its links
ended, a marker type attached by mistake taken off, the module's task taken off); `tpl:Generated`
attached with `dataHash`, `engine` (the edition's engine, for example `typst`), `toolVersion` and
`generatedAt`, linked to the edition and, for a document of a run, to the run. Title, date, the
links to the objects concerned and a mark of another module are not touched.

```json
{ "id": "D", "status": "done", "upload": "tk_…", "mediaType": "application/pdf",
  "toolVersion": "templates@0.1.0", "metrics": { "pages": 1 } }
```

```json
{ "document": "D", "metrics": { "pages": 1 } }
```

Errors: `tpl.bad_params` (a parameter missing, `status` not `done`, `mediaType` not the edition's
output), `tpl.not_found`, `tpl.not_a_renderer`, `tpl.rendering_closed`, `tpl.content_present`,
`tpl.document_frozen`, `tpl.rejected` (the document carries `rejectedWith`), and those of the
edition as in `renderInput`. Errors of the kernel pass, for example `ticket.invalid`.

### The operations drone `templates-run`

| | |
|---|---|
| Filter to wake and lock | `@tpl:runPending` |
| Type of the filter and processing type | `tpl:RunPending` (part type of `tpl:Run`) |
| Step | `tpl:stepRun {id, tx?, portion}` → `{more, tx, progress?}` |
| Clean-up | `tpl:failRun {id, tx?, kind, error}` → `{}` |
| Done | no done operation: `stepRun` answers `{"more": false}` and has taken `tpl:RunPending` off itself |
| The kernel's `fail` | `POST /v1/objects/{id}/fail` with `"type": "tpl:RunPending"` |
| The kernel's failure type | `tpl:RunPendingFailure`, failure context `tpl:run`, 3 attempts |
| Profile of the drone's account | `tpl:producer`; read rights on the selected objects from the tenant |

- `stepRun` does, from the stored state, the next portion: in phase `check` up to 200 objects read
  with the drone's rights, in phase `create` up to 50 documents. It writes its work and the state in
  one order and answers `progress: {phase, done, created, total}`. It does not read `portion` and
  never answers `repeated`. `tx` is always empty in this version (no transaction is opened); the
  drone's key is `op:<id>:<lock>:<portion>`.
- A run with `tpl:RunCancel` is ended with `outcome` `cancelled`; a run without work left answers
  `{"more": false}`.
- An error that ends the run for good (data missing, objects not readable, no rights in the
  target room, a run of an earlier version) is reported by `stepRun` itself: it reports the
  failed attempt to the kernel's `fail` with `final` (`type` `tpl:RunPending`, message
  `<errorId>: <description>`), with the drone's handle, which holds the lock (without a lock,
  with the carrier's), and answers `{"more": false, "tx": null}`. The drone then calls neither
  `failRun` nor `fail`. Only when that report fails does the error come to the drone as before.
- An error of `stepRun` with `params.final: true`: `failRun` with `kind: "failed"`, then the
  kernel's `fail` with `final` (under the same lock it is not counted twice: `counted: false`).
  Without it: `kind: "retry"`, then `fail` without `final`. Errors
  that pass (`lock.held`, `version.changed`, `order.retry`, `tenant.busy`, `server.busy`,
  `idempotency.in_progress`, a lost answer) are repeated with the same key, without `failRun`;
  `stepRun` never uses these ids for an error of its own.
- **Final error ids of `stepRun`** (reported by the module; as an error only when that report
  failed): `tpl.missing_data`, `tpl.not_readable`, `tpl.mark_denied`, `tpl.no_target_rights`,
  `tpl.bad_run`. `params` carries `run`, `count` and a `hint`. An object that cannot be read in
  phase `create` is noted first and reported by the next call, also with an operation as data
  rule.
- An error of a data operation in phase `check` or `create` fails the whole step (the kernel
  aborts the order) and passes unchanged; the drone repeats it.
- `failRun` writes nothing, counts nothing and reads `kind` not; it answers `tpl.not_found` to an
  account that may not create `tpl:RunAttempt` on the run, as `stepRun` does.
- `tpl:producer` holds no write right: it locks runs by the filter `runPending` through the right
  to create `tpl:RunAttempt`, and reports failed steps to the kernel under that lock (one counted
  attempt per lock).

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

`hint` names the next step. `status` is the HTTP status. Errors of the kernel are passed on
unchanged by every operation and are not in this table.

| Error id | Status | Meaning |
|---|---|---|
| `tpl.bad_params` | 400 | A parameter is missing or has the wrong type or value; `params.param` names it |
| `tpl.not_found` | 404 | A series, edition, object, document or run does not exist, cannot be read, or is not what the operation works on |
| `tpl.no_module_room` | 404 | The room `tpl` or `tpl/requests` is missing in the tenant |
| `tpl.not_requester` | 404 | `cancelRun`, `retryRun`, continuing a selection, the hook `guardRunCancel`: the caller neither started the run nor is a steward there |
| `tpl.not_converted` | 409 | The series is a template of 0.4 that `upgradeStock` has not brought over yet |
| `tpl.series_retired` | 409 | The series carries `tpl:Retired` |
| `tpl.no_current` | 409 | The series has no edition in force; also a document of 0.4 whose template was a draft |
| `tpl.edition_not_current` | 409 | The hook `checkRendering`: a new rendering names another edition than the one in force |
| `tpl.no_draft` | 409 | `publish`, `discardDraft`, `proof`: the series has no draft |
| `tpl.draft_exists` | 409 | The hook `checkTemplate`: a second draft |
| `tpl.publish_only` | 409 | The hook `checkEdition`: an edition frozen by anyone but the carrier |
| `tpl.edition_frozen` | 409 | The hook `guardEditionDelete`: deleting or hiding a published edition or a proof past the carrier |
| `tpl.series_published` | 409 | The hook `guardTemplateDelete`: deleting a series with a published edition or a proof past the carrier |
| `tpl.asset_protected` | 409 | The hook `guardAsset`, and `checkAsset`, `checkEdition`, `checkTemplate` and `checkRendering` at the end of the order: past the carrier, an object would be both an asset (`tpl:Asset`) and one of `tpl:Template`, `tpl:Edition`, `tpl:Run`, `tpl:Rendering`, `tpl:Generated` or `tpl:Config`; `params.object`, `params.type` (the other type). Also `guardEditionDelete`, `guardTemplateDelete` and `discardDraft`, for every caller: an edition or series is deleted while such an object is one of its assets (it would go along); `params.whole` names the edition or series |
| `tpl.referenced` | 409 | `discardDraft`, `cancelRun`, `startRun {run}` (a run whose selection cannot be completed; `params.selectionCause` why it ended), per document in `discard`, and in `held` of `upgradeStock`: a live object outside the delete still points at it; `params.references` (the number the module's carrier sees), `params.hidden` (there are others). The referencing objects are not named; see [Deleting and references](#deleting-and-references) |
| `tpl.not_deletable` | 409 | `discardDraft`, `cancelRun`, `startRun {run}` (with `params.selectionCause`): the kernel's trial would not delete the object now; `params.cause` its error id (`lock.held`, `object.frozen`, `blockers.unavailable`, …), without the kernel's parameters |
| `tpl.blockers_failed` | — | Not an answer of its own: the reason in `refused` of `discard`, in `held` of `upgradeStock` and as `cause` of `tpl.not_deletable` when the module could not read the kernel's answer to `blockers`; the object stays |
| `tpl.purpose_taken` | 409 | The hook `checkTemplate`: another series in use in the room has the same `purpose` |
| `tpl.rendering_closed` | 409 | `renderInput`, `store`: the document has failed already |
| `tpl.rendering_open` | 409 | `retry`: nothing would change |
| `tpl.rejected` | 409 | `renderInput`, `store`: the document was rejected at the request; final |
| `tpl.kernel_resolves` | 409 | `retry`, `discard`, `retryRun`, `cancelRun`: the kernel's failure hangs on it; resolve it in the failure list |
| `tpl.not_retryable` | 409 | `retry`: the document holds no data (rejected at a limit) |
| `tpl.marker_type` | 409 | The hook `guardMarker` |
| `tpl.content_present` | 409 | The document has a content already; the module never overwrites one |
| `tpl.document_frozen` | 409 | The document is frozen |
| `tpl.foreign_type` | 409 | `discard`: the document carries a type neither the carrier nor the caller may delete |
| `tpl.template_changed` | 409 | A document of 0.4 whose template changed after it was requested |
| `tpl.run_by_module_only` | 409 | The hooks `guardRunWrite`, `checkRun`, `guardRunDelete`: a run or one of its parts written or deleted past the carrier |
| `tpl.rendering_by_module_only` | 409 | The hook `guardRenderingFields`: `proof`, `rejectedWith`, the run or the requester of a document changed past the carrier |
| `tpl.bad_run` | 409 | A run of 0.4, `startRun` with `limit`, a run without work left to retry or cancel; final in `stepRun` |
| `tpl.not_readable` | 409 | `startRun`: an object of the list cannot be read or is of the wrong type; `stepRun`: the drone cannot read objects of the run (final) |
| `tpl.mark_denied` | 409 | The carrier may not attach the run's mark in the target room |
| `tpl.upgrade_object_failed`, `tpl.upgrade_mark_failed`, `tpl.upgrade_systemic` | 409 | `upgradeStock`, see there |
| `tpl.upgrade_tx_lost` | — | Cause of a mark of `upgradeStock`: the transaction of the series did not come to its end three times |
| `tpl.check_failed` | 422 | `publish`: the draft has findings of level `error`; `params.findings` |
| `tpl.broken_template` | 422 | The technique of an edition cannot be written; `params.reason` |
| `tpl.asset_name` | 422 | Two assets of an edition share a name, or one is called `template` |
| `tpl.bad_asset` | 422 | An asset cannot be read or has no name |
| `tpl.too_many_assets` | 422 | More than 100 assets |
| `tpl.copy_incomplete` | 409 | `draft`, `proof`, `cloneAsNew`: the clone would not be the whole edition; `params.reason` `unreadable` (something the caller cannot read, a type, a part or the target of a link; `params.unreadable` a count), `parts` (another number of parts than the assets read; `params.parts`, `params.expected`) or `leftOut` (a type or link left out); nothing is written |
| `tpl.bad_data_rule` | 422 | `dataRule` is not valid, or the data are not a JSON object |
| `tpl.operation_not_allowed` | 422 | The data operation is not in `dataOperations` of the tenant's `tpl:Config` |
| `tpl.no_data` | 422 | No data on a rendering (`renderInput`, the hook `checkRendering`) |
| `tpl.data_too_large` | 422 | Data over 4 MiB. In `request` not a refusal but `rejectedWith` |
| `tpl.too_many_objects` | 422 | More than 50 ids in one call of `request`, `retry` or `discard`; more than 100 objects at a followed reference end (then `rejectedWith`) |
| `tpl.no_target_rights` | 422 | The caller (or for a run the carrier) may not create a document with `tpl:Rendering` where it goes; the hook `guardRendering` |
| `tpl.wrong_type` | 422 | An object does not carry the series' `forType` |
| `tpl.target_ambiguous` | 422 | The first object lies in several rooms; `params.rooms`, `params.count` |
| `tpl.run_too_large` | 422 | A run would select more than 20 000 objects |
| `tpl.missing_data` | 422 | `stepRun`: objects of the run lack data (final) |
| `tpl.not_a_renderer` | 400 | `renderInput` or `store` by someone who may not create `tpl:Attempt` on the document |
| `tpl.broken_rendering` | 400 | The rendering is not what it must be; from the hook `checkRendering` with `params.reason` |
| `tpl.order_result` | 400 | The kernel did not report an object the operation created |
| `tpl.unknown_operation` | 400 | The component was called with an operation it does not have |

`tpl.render_failed` is no answer: it is the error id of a failure whose message has no id in front.
Error ids no longer answered in this version: `tpl.template_inactive`, `tpl.rendering_pending`
(now the kernel's `object.no_freeze`), `tpl.run_cursor`, `tpl.requester_reserved`, `tpl.no_content`
(now the finding `tpl.no_file`) and `tpl.bad_template` (now `tpl.broken_template`).

## Limits

| Limit | Value |
|---|---|
| Objects of one `request` (`object` plus `objects`) | 50 |
| Documents of one `retry` or `discard` call | 50 |
| Objects of one run | 20 000 |
| Objects checked by one `stepRun` call (phase `check`) | 200 |
| Documents created by one `stepRun` call (phase `create`) | 50 |
| Time after which `startRun` and `stepRun` start no further object | 5 s |
| Entries of `tpl:RunMissing` kept; phase `check` stops at this many | 1 000 |
| Documents counted by one `runState` call | 500 |
| Entries of `missing` named by `runState` | 50 |
| Data of one document, as JSON text | 4 MiB; beyond it the document is rejected at the request |
| Objects at one followed reference end | 100; beyond it the document is rejected |
| Assets of an edition | 100 (`renderInput`, `check`, and the copies of `draft`, `proof`, `cloneAsNew`) |
| Text `rejectedDetail` | 1 000 characters |
| Title, subject of a task | 200 characters |
| File name before the extension | 120 characters |
| Message of an error of `renderInput` (`<errorId>: <description>`) | 900 characters |
| Failed attempts until the kernel attaches the failure | 3 |
| Links of a mark | 20 |
| Objects handled by one `upgradeStock` call | 50 by default, `limit` up to 100 |
| Time after which an `upgradeStock` call starts no further object | 5 s |
| Time after which a call of the report of `upgradeStock` reads nothing more | 5 s |
| Ids in `failedIds`, `duplicatePurpose`, `runs.ids` | 50 |

## Building, packing, tests

The operations are a WebAssembly component for the target `wasm32-wasip2`:

```sh
cd ops
cargo build --release --target wasm32-wasip2 -p tpl-ops
# result: target/wasm32-wasip2/release/tpl_ops.wasm
```

The script `tools/typecat/pack.mjs` of the i3cm base repository packs the module. Check out the base
repository at the tag `v0.13.0-beta.5`, the kernel the module is built against. The packer and
`typecat` need the published packages of `dms` (0.7.0-alpha.15) and `tasks` (0.8.0-alpha.3):

```sh
node <base repository>/tools/typecat/pack.mjs <base repository>/types . \
  --wasm ops/target/wasm32-wasip2/release/tpl_ops.wasm \
  --version <x.y.z> --out <dir> \
  --module dms-0.7.0-alpha.15.tar.gz --module tasks-0.8.0-alpha.3.tar.gz
```

The CI does this on a tag `v<x.y.z>`, and its release job signs the package and publishes it.

The tests of the operations run natively, without a kernel, against two test hosts: a fake that
serves prepared objects and records the orders, and `World`, a stateful model of the kernel (rooms,
rights per part, frozen objects, orders checked on their end state, texts, locks, hooks of the
phases `before`, `transaction` and `after`, the kernel's `fail` with its count and waiting time,
the failure list's retry and discard, transactions without savepoints). `World` reads the
module's catalog from the file named by `TPL_CATALOG`:

```sh
node <base repository>/tools/typecat/typecat.mjs <base repository>/types \
  --module dms-0.7.0-alpha.15.tar.gz --module tasks-0.8.0-alpha.3.tar.gz \
  --module . --out /tmp/tpl-catalog.json
cd ops
TPL_CATALOG=/tmp/tpl-catalog.json cargo test -p tpl-logic
```

`World` is a model and does not replace a test against the kernel. See
[docs/developer/building-and-testing.md](docs/developer/building-and-testing.md).

## Known limitations

- **0.5.0-beta.5 is a pre-release.** It is covered by the native tests against the test host and
  the component tests of the pages; a test against a running kernel with real drones is still to
  come.
- **A document rejected at the request is reported to the kernel by the schedule `failRejected`**
  (every minute), not at once; until then it shows as `rejected`.
- **Drones lock by filter.** A drone that holds a run or a document by a lock on its id, not by its
  filter, keeps the carrier from reporting the failure the drone may not report itself.
- **Discarding in the kernel's failure list leaves the empty document**: the module's task then
  says `empty document after a discard: whoever may delete documents in its room deletes it`;
  `tpl:discard` no longer applies to it. Deleting it inside the kernel's order would fail the
  discard, since hooks of other modules there still read it.
- **Failed documents are resolved only by `tpl:admin`** in the kernel's failure list (rights on
  the failure types at the root room); a steward of a room sees them but cannot resolve them.
- **The page "Maintain templates" has no commands yet.** Draft, check, publish, discard a draft,
  retire, revive, proof and copy as a new series are operations of the module; the page lists the
  series and opens their editions.
- **The maintenance operations do not try again by themselves** after `lock.held` or `order.retry`
  (two calls at the same moment): the caller repeats the call; `draft` and `publish` answer a
  repeated call without writing twice.
- **A rejected document is retried only with the edition in force.** The kernel's retry makes it
  from the series' edition in force (see [Retrying a rejected document](#retrying-a-rejected-document));
  another edition is chosen with `tpl:retry` and `edition` only while the document waits.
- **Rejected documents the kernel refuses to report hold the schedule back** when 200 or more of
  them cannot be reported (`stuck` in the schedule's answer): the schedule does not get past them.
  Mend the cause at one of them, or discard them.
- **Two drafts, or two series with the same purpose, can arise** when editions or series are
  created at the same moment directly through the API: the transaction hooks see only their own
  order. The module's operations hold the series and are safe.
- **Documents of a run that were discarded are not made again by `retryRun`.**
- **`startRun` without an `Idempotency-Key` creates a second run** when the first answer is lost.
  A run whose selection was never finished stays until `cancelRun` deletes it.
- **Who retired a series** (`retiredBy`) is as stated by the writer; the kernel's version list is
  authoritative.
- **Attempts below the limit are not shown**; `state` says `open` until the kernel attaches its
  failure.
- **A run that is cancelled or fails while creating keeps the documents made so far.**
- **At most 20 000 objects per run.** Recurring runs through a generator are not supported yet.
- **A series moved to another room does not take its editions along.** Editions and assets lie in
  the room the series had when they were made.
- **Placeholders are not checked before publication.** `check` says so (`tpl.placeholders_unchecked`);
  make a proof.
- **`tpl.missing_data` has no source yet.** Editions declare no required fields, so phase `check`
  notes only objects that cannot be read (`not_readable`) or whose data cannot be read
  (`data_failed`).
- **The report of `upgradeStock` names a shared purpose** only among the first 1 000 pairs of
  room and purpose it meets.
- **A waiting document cannot be deleted by hand**: the kernel wants `delete` on every explicit type,
  and people hold none on `tpl:Rendering`. Use `discard`. A made document with `tpl:Generated` is
  deleted only by someone with `delete` on `*`.
- **With `data`, or when a module creates the document itself, the edition's data rule does not
  apply.** Only the edition's data operation must still be allowed in the tenant.
- **Documents made before 0.4 have no `generatedAt`**; a requesting module's filter does not find
  them.
- **Moving a failed document:** a task on it does not move with the document by itself, and in a
  room without a steward it drops out of every steward's view.
- **The marker types are the right to lock.** Whoever may create `tpl:Attempt` may lock documents
  with `tpl:Rendering`, whoever may create `tpl:RunAttempt` runs; the kernel offers no right to
  lock without a type to create.
- **Documents that wait or have failed show in the lists of `dms`** with a title and without a
  file.
- A caller who reads no room objects gets `tpl.target_ambiguous` for an object in several rooms
  when they may file in more than one of them.
- `upgradeStock` works as the carrier and does not see hidden objects; they stay.
- No synchronous rendering. Every document goes through a drone, a proof as well. The worker
  `templates-office` needs a tool and cannot run as a preview.
- `texts` sent to `store` are ignored. `metrics` are returned to the drone but not stored.
- The module does not verify what a data operation does. It checks the name (`ns:…Data`) and the
  tenant's allow-list.
- ODT to PDF needs the worker `templates-office`. LaTeX writes PDF only, without e-invoice; see
  [SECURITY.md](SECURITY.md) for what a LaTeX deployment must do.
- DOCX to PDF with `pdfRoute` `worker` works only with a worker `templates` built with the feature
  `docx-pdf`; with the default build the documents fail at the drone with `worker.bad_task`.
- The data are ended when a document is made; earlier versions of the document, kept by the
  kernel's versioning, may still hold them.
- Do not delete `tpl:Config` on a kernel before 0.12.9 (creating it again fails with
  `config.exists`); save an empty list instead.
