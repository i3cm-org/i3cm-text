# The i3cm module `tpl`

The module `tpl` brings document templates into an i3cm tenant. A template is an object.
A document is asked for with an operation, made by a drone and filed as a `dms:Document`.

This file describes the module as the code in `i3cm/` and `ops/` implements it. The
rendering itself is described in [README.md](README.md).

> **Version 0.2.x needs kernel 0.12.4 or later** (module interface `i3cm:module@0.11.0`; this file
> describes 0.2.3). It grants rights through rooms instead of conditions (see [Rooms and
> rights](#rooms-and-rights) and [decision
> 0021](docs/decisions/0021-rights-through-rooms-without-conditions.md)); a kernel from 0.12 on
> refuses profiles with conditions, so version 0.1.9 no longer loads there. After the upgrade, the
> stock of 0.1.x is brought over with the operation `upgradeStock` (see [Upgrading from
> 0.1.x](#upgrading-from-01x)).

Contents:

- [How a document is made](#how-a-document-is-made)
- [Layout](#layout)
- [Types](#types)
- [Rooms and rights](#rooms-and-rights)
- [Profiles and the carrier](#profiles-and-the-carrier)
- [Hooks](#hooks)
- [Upgrading from 0.1.x](#upgrading-from-01x)
- [`upgradeStock`](#upgradestock)
- [Filters and aspects](#filters-and-aspects)
- [The data of a document](#the-data-of-a-document)
- [Operations for people](#operations-for-people)
- [Base templates of other modules](#base-templates-of-other-modules)
- [The drone job contract](#the-drone-job-contract)
- [Errors](#errors)
- [Limits](#limits)
- [Building, packing, tests](#building-packing-tests)
- [Known limitations](#known-limitations)

## How a document is made

1. An author saves a template as a `tpl:Template`. The template file is the object's
   content. Files the template uses (logo, fonts, includes) are `tpl:Asset` objects.
2. Someone calls `tpl:request` with the template and the objects the document is about.
   The operation reads the data with the caller's rights and opens a `tpl:Job` in the
   caller's own request room. The job holds the data, a hash of the template's state and
   the name of the worker that will render it.
3. A drone takes open jobs by lock: from the filter `@tpl:openJobs` if it runs the worker
   `templates`, from `@tpl:openOfficeJobs` if it runs the worker `templates-office`, from
   `@tpl:openLatexJobs` if it runs the worker `templates-latex`. It
   asks `tpl:jobInput` for the worker's task and inputs and runs the worker.
4. The drone hands the file to `tpl:store`. The operation files it as a `dms:Document`
   that concerns the job's objects, attaches `tpl:Generated` and closes the job. A worker
   error goes to `tpl:fail` instead.

`tpl:startRun` does step 2 for many objects at once: one job per object, grouped in a
`tpl:Run`.

The module does not render. Every document goes through a drone.

## Layout

| Path | Content |
|---|---|
| `i3cm/module.ts` | Module name and version, required modules, rooms, placement rule, profiles, carrier, operations, hooks, filters |
| `i3cm/types/templates.ts` | The types |
| `i3cm/aspects/templates.ts` | The aspects `templates`, `runs` and `jobs` |
| `i3cm/i18n/de.ftl`, `i3cm/i18n/en.ftl` | Names and labels |
| `ops/logic/` | Crate `tpl-logic`: the operations, written against a small `Host` trait |
| `ops/component/` | Crate `tpl-ops`: the WebAssembly component that connects `tpl-logic` to the kernel |
| `ops/wit/module.wit` | The kernel's interface for module code (world `module`, `i3cm:module@0.11.0`), a copy from the kernel |

The module is called `tpl`, version `0.2.3`, for kernel 0.12.4 or later (`minKernel`). It
requires the modules `base` and `dms`. It has three rooms: `tpl`, `tpl/active` and `tpl/requests` (see [Rooms and rights](#rooms-and-rights)).

The three workers are in `worker/` (`templates`), `worker-office/` (`templates-office`)
and `worker-latex/` (`templates-latex`). They are described in [README.md](README.md).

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
| `pdfStandard` | string, optional | PDF standard, passed to the worker as it is. It must be one the job's worker can write, see the checks of `request` |
| `locale` | string, optional | Locale for numbers, money and dates |
| `dataRule` | string, optional | JSON: how the data are read, see [The data of a document](#the-data-of-a-document) |
| `forType` | string, optional, indexed | The template is made for objects of this type; `request` and `startRun` refuse others. Empty means any type |
| `titlePattern` | string, optional | Title and file name of generated documents; `{field}` or `{a.b.c}` takes a value from the data, see [The title pattern](#the-title-pattern) |
| `purpose` | string, optional, indexed | What the template is for, set by the module that brings it, for example `accounting:invoice`. One template per purpose and room by convention; the kernel does not enforce it. See [Base templates of other modules](#base-templates-of-other-modules) |
| `status` | `draft`, `active`, `retired`; indexed | A template that is not `active` can be used only by someone who may write it |

Texts:

- `description` (`text/markdown`): a description for people.
- `sample` (`application/json`): example data, for previews and checks.

Reference ends on a template: `assets`, `jobs`, `runs`, `generated`.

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

### `tpl:Job`

One document to make.

| Attribute | Type | Meaning |
|---|---|---|
| `state` | `open`, `done`, `failed`; indexed | State of the job |
| `worker` | string, indexed | The worker that renders the job, chosen at the request: `templates`, `templates-office` or `templates-latex` |
| `requestedAt` | date and time | When the job was opened |
| `documentDate` | date | Date of the document: the parameter `documentDate` of the request, else the UTC day of the request |
| `templateHash` | string | Hash of the template's state when the job was opened, see [The template hash](#the-template-hash) |
| `dataHash` | string | `sha256:` and the hex SHA-256 of the data text |
| `attempts` | integer | Number of reported failures |
| `title` | string, optional | Title of the document |
| `targetRoom` | string, optional | The room the document goes to |
| `errorId` | string, optional | Error id of the last failure |
| `toolVersion` | string, optional | Tool version the drone reported with the result |

Texts:

- `data` (`application/json`): the data of the document. The text is marked `noGrep`. It
  exists only while the job is open: `store` and a final `fail` clear it. After that only
  `dataHash` remains.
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

### `tpl:Attempt`

A type that exists only for a right. It requires `tpl:Job`, so it could be attached only
to a job. It has one optional attribute, `note` (string). It is never attached.

The profile `tpl:renderer` may create `tpl:Attempt`. This does two things:

- It lets the drone lock open jobs without the right to write them.
- It marks the drone. `store` and `fail` accept only a caller that may create
  `tpl:Attempt` on the job. A requester can read the job but does not hold this right.

Caveat: nothing in the module stops a renderer from really attaching a `tpl:Attempt` to a
job. A drone must not do that. A job with an attached `tpl:Attempt` can no longer be
locked, and the module cannot detach it.

### `tpl:Run`

A batch: one job per object of a filter. Used for serial letters and dunning runs.

| Attribute | Type | Meaning |
|---|---|---|
| `filter` | string | The condition the run was started with |
| `requestedAt` | date and time | When the run was started |
| `total` | integer | Number of jobs opened |
| `cursor` | string, optional | Where the next page starts: the `next` of the last `startRun` call for this run. `!complete` once the last page was taken |

References: `template` to one `tpl:Template` (other end `runs`), `requestedBy` to one
carrier (other end `requestedTemplateRuns`). The jobs of a run are at its end `jobs`.

A run has no state and no counters for finished jobs. Its progress is the state of its
jobs. `store` and `fail` never write to the run, so jobs that finish at the same time do
not compete for it.

### `tpl:Settings`

Settings of the module in a tenant, kept by its administrators (profile `tpl:admin`).

| Attribute | Type | Meaning |
|---|---|---|
| `dataOperations` | list of strings, optional | The operations (`ns:…Data`) that data rules of templates may call |

A tenant may have several settings objects; the module reads at most 10 of them, without a
condition, and joins their lists.

The type has a display text in `i3cm/i18n/` ("Template settings").

A data operation runs with the rights of whoever asks for a document, and the template's
author chooses it. So the tenant decides which operations are fit for that. See
[`op`: an operation computes the data](#op-an-operation-computes-the-data).

### `tpl:Generated`

Attached to a `dms:Document` that was made from a template. It records what made the
document. The type requires `dms:Document`.

| Attribute | Type | Meaning |
|---|---|---|
| `templateHash` | string | The hash of the template state the document was made from; equal to the job's `templateHash` |
| `dataHash` | string | The job's `dataHash` |
| `engine` | string | The template's `engine` and the tool version in brackets, for example `typst (templates@0.1.0)` |

Reference: `template` to at most one `tpl:Template` (other end `generated`).

### `tpl:UpgradeFailure`

A mark that [`upgradeStock`](#upgradestock) writes for a job or run it could not move. It lies
in the room `tpl`. The carrier writes and deletes it; `tpl:admin` reads it. It cannot be
frozen.

| Attribute | Type | Meaning |
|---|---|---|
| `objectId` | string, indexed | The id of the job or run that could not be moved |
| `step` | string | The step of `upgradeStock`: `jobs` or `runs` |
| `cause` | string, optional | The kernel's error id of the failed write |

## Rooms and rights

Version 0.2.0 grants every right through rooms. No right carries a condition (`when`), and no
profile denies anything.

| Room | Holds |
|---|---|
| `tpl` | Templates in every status with their assets, `tpl:Settings`, the documents of requests without objects, and after an upgrade the jobs without a readable account and the marks of `upgradeStock` (`tpl:UpgradeFailure`) |
| `tpl/active` | In addition: the active templates. The placement rule `activeTemplate` places a template there when its `status` becomes `active` and takes that placement back when the status changes. Assets are parts of their template and follow it |
| `tpl/requests` | One request room per requesting account, below it |

The kernel creates the three rooms when it loads the module, parents first; the module needs no
hook for that. `tpl/active` and `tpl/requests` lie below `tpl`, and `tpl` below `root`. A right at a room acts
in every room below it, so the rights of `tpl:renderer` and `tpl:keeper` at `tpl` reach every
request room.

### Request rooms

A request room is a room below `tpl/requests` whose name is the id of an account. It holds
the account's jobs and runs. The account holds the profile `tpl:requester` at that room
(an assignment with `profileRooms: false`), so it reads its own jobs and runs there and
nobody else's.

`request` and `startRun` do the room work last, after every check and every read, right
before they create the run and the jobs, and only if they create a run or a job:

1. They look for the account's room as the carrier: rooms named by the account's id that
   lie in `tpl/requests`.
2. If there is none, they create it (one order). Creating a room holds the tenant's
   room-tree lock until the end of the operation.
3. They look again. If another room of the same name appeared in the meantime, they delete
   their own empty room and take the other one. If that delete fails, the call fails and
   nothing is created; repeat it.
4. They ask, in the caller's identity, whether the caller reads the room. If not, the
   carrier assigns `tpl:requester` to the caller at the room (an assignment object with
   `profile` `tpl:requester` and `profileRooms: false`, linked to the caller as `holder`), in
   the same order that creates the run and the jobs.

An agent a person invited cannot be given `tpl:requester` by the module (the kernel answers
`grant.reserved`); its call answers `tpl.requester_reserved` and writes nothing. See
[Known limitations](#known-limitations).

If an account has more than one request room (only possible if someone created one by
hand), the room with the smallest id is taken, the same for every call. Rooms are not
merged.

Because the room work takes the room-tree lock, a concurrent call can end with the kernel's
error `order.retry`. That error is safe to repeat: call `request` or `startRun` again,
unchanged (with the same `Idempotency-Key`, see [Repeating a call](#repeating-a-call)).

**An account that reads its request room for another reason does not get `tpl:requester`.**
The check in step 4 looks at the effect, not at the account's assignments. An account that reads room objects (for example through a right on
`base:Room`) or holds another profile at its request room is therefore not assigned
`tpl:requester`, and does not see its jobs unless another profile lets it read `tpl:Job`.
In that case the tenant administrator assigns `tpl:requester` to the account at its
request room by hand. This is the only case where `tpl:requester` is assigned by hand.

### Never assign `tpl:requester` by hand elsewhere

**Only the module assigns `tpl:requester`, at the holder's own request room. Never assign
it by hand at another room.** An assignment of `tpl:requester` with `profileRooms: false`
at one of these rooms lets its holder read the jobs and runs of every account, including
the data text of open jobs:

- at `tpl/requests` (all request rooms lie below it);
- at `tpl` (the request rooms lie below it, and old jobs without an account stay in `tpl`);
- at `root`.

The rights of `tpl:requester` name no room, so they act only at the room of the assignment
and below. An assignment with the profile's rooms (`profileRooms: true`) gives no job and no
run: a right without a room acts nowhere then.

### Where the document goes

The document goes to the room of the first object, in three steps:

1. In the caller's identity: the first object can be read. Otherwise `tpl.not_found`.
2. As the carrier: the rooms the object lies in. (A caller who may not read room objects
   sees none of them.) In the caller's identity: the rooms among them where the caller may
   create a `dms:Document`. Asking that needs no read access to the room objects. None:
   `tpl.no_target_rights`.
3. If the caller may file in one of the rooms, that room is the target. If in several, the
   target is the one room among them the caller reads. If there is not
   exactly one such room, the call fails with `tpl.target_ambiguous` (422). `params.rooms`
   lists the rooms that qualify (never a room the caller cannot read), `params.count` their
   number, also `0`. The operation does not choose.

For an object in one room nothing changes from 0.1.9. An object in several rooms of which the
caller may file in exactly one goes to that room. An object in several rooms the caller may
file in, and a caller who reads none or more than one of them, gives `tpl.target_ambiguous`
(with `count` `0` if it reads none). `startRun` lists such an
object in `skipped` with `errorId` `tpl.target_ambiguous`.

Without objects the target is the room `tpl`, if the caller may create a `dms:Document`
there. Asking that needs no read access to the room object `tpl` (in 0.1.9 it did).

## Profiles and the carrier

| Profile | For | Rights |
|---|---|---|
| `tpl:user` | People who use templates | Read `tpl:Template` and `tpl:Asset` in the room `tpl/active`, that is active templates and their assets. Own jobs and runs come with `tpl:requester`. |
| `tpl:requester` | Assigned only by the module, at the holder's own request room (`assign: "data"`) | Read `tpl:Job` and `tpl:Run`; delete `tpl:Job`. No room: the rights act only where the profile is assigned. See [Never assign `tpl:requester` by hand elsewhere](#never-assign-tplrequester-by-hand-elsewhere). |
| `tpl:author` | People who write templates | Everything in `tpl:user`. Read, write, create and delete `tpl:Template` and `tpl:Asset` in the room `tpl` and below, in every status. |
| `tpl:admin` | People who keep the module's settings and bring the stock over | Read, write, create and delete `tpl:Settings` in the room `tpl`; read `tpl:UpgradeFailure` there. Whoever may create `tpl:Settings` in `tpl` may call [`upgradeStock`](#upgradestock). |
| `tpl:renderer` | The drone that renders (`assign: "account"`) | Read `tpl:Job`, `tpl:Template` and `tpl:Asset` in the room `tpl` and below (so in every request room). Create `tpl:Attempt` there. |
| `tpl:keeper` | Only the carrier `tpl:system` (`assign: "account"`) | See the rows below. |

The rows of `tpl:keeper`:

| Row | Right | Why |
|---|---|---|
| K1 | read `*` in `root` | links to the objects a job concerns; finding request rooms; see below |
| K2 | read, create, write `dms:Document` and `tpl:Generated` in `root` | `store` files the document where the caller may file documents |
| K3 | read, write, create `tpl:Job` and `tpl:Run` in `tpl` | jobs and runs, in the request rooms below `tpl` (the read is also covered by K1) |
| K4 | place `tpl:Template` in `tpl/active` | the placement rule `activeTemplate` (it takes its own placement back without `remove`) |
| K5 | create, delete `base:Room` in `tpl/requests` | creates request rooms, deletes an empty one of its own |
| K6 | grant `base:Assignment` in `tpl/requests` | assigns `tpl:requester` at a request room |
| K7 | delete `tpl:Job` in `tpl/requests` | the carrier must hold every right it grants |
| K8 | place `tpl:Job` and `tpl:Run` in `tpl/requests` | `upgradeStock` moves old jobs and runs |
| K9 | remove `tpl:Job` and `tpl:Run` in `tpl` | `upgradeStock` moves old jobs and runs |
| K10 | create, delete `tpl:UpgradeFailure` in `tpl` | `upgradeStock` marks objects it could not move and deletes the marks with `retryFailed` |

The unit tests remove each row in turn and check that some case fails.

No profile lets a person or a drone write a job, a run or a generated document. These
writes happen only inside the operations `request`, `startRun`, `store`, `fail` and
`upgradeStock`. Those
operations act as the module's carrier `tpl:system`, which holds `tpl:keeper`.

Version 0.2.0 has no `selfService` notes: they only mattered for rights with conditions.

An author's right to create templates at `tpl` reaches `tpl/active`, so an author can create
a template directly in `tpl/active`. Such a template is readable by every user whatever its
status: the placement rule only manages the placement it made itself; a placement made by
hand stays. `request` and `startRun` still reject such a draft for users with
`tpl.template_inactive`. The same holds for an asset created with the room `tpl/active`: it
stays readable to users when its template goes back to `draft` or `retired`. This happens by
mistake more easily than on purpose (for example a client that creates an object "in the room of the template" and takes `room` from the template's object view, which for an active template may name `tpl/active`). Create templates and assets in the room
`tpl`; the rule places templates in `tpl/active` once they are active.

Only `tpl:keeper` names `tpl:Generated`. Neither `tpl:user` nor `tpl:author` reads it
through a profile of this module.

`tpl:admin` does not include `tpl:user` or `tpl:author`. It only decides which data
operations templates may call.

`tpl:user` does not include the right to create a `dms:Document`. A user needs that right
from elsewhere, in the room where the document goes.

### Why the carrier reads every type

A job is linked to the objects it concerns (`subjects`). The document is linked to the
same objects (`dms:Document.concerns`). The carrier writes these links, and writing a link
needs read access to the linked object. So `tpl:keeper` has `read` on `*` in every room.

A narrower right does not work:

- The module does not know the types of these objects in advance. A template can be made
  for objects of any module. A profile needs fixed type names.
- A condition such as `templateJobs.exists()` cannot work either. The carrier must read
  the object before the link exists.

This right is not passed on to callers. `request` and `startRun` first check, in the
caller's identity, that the caller can read each object, and read the data in that identity
too. `store` links the document to the objects the job recorded then; it does not check them
again. So the carrier links only objects the requester could read when asking.

## Hooks

The module has one hook. Its handler is marked `hookOnly`: the kernel refuses a direct call
with `module.hook_only`. It runs without impersonating. The module has no lifecycle hook
(`activate`, `upgrade`): nothing holds a new version back in a tenant, and the stock of
earlier versions is brought over by the operation [`upgradeStock`](#upgradestock).

### `guardJobDelete`

A `before` hook on deleting a `tpl:Job`, in the identity of the order that deletes. It reads
the job and lets it go only if its `state` is `done` or `failed`. Any other state, also one
added later, refuses the whole order with `tpl.job_open` (409). If the hook cannot read the
job, it answers `tpl.not_found` and nothing is deleted.

The hook does not check whose job it is: the room decides that. It applies to everyone,
administrators and the carrier included. A job that no drone will finish (for example
because its worker was retired) is ended this way: the tenant administrator assigns
`tpl:renderer` to themselves and calls
`tpl:fail {id, status: "failed", errorId, description}`. The job is then `failed` and can be
deleted. The module itself never deletes request rooms; a tenant administrator who deletes
one by hand gets the kernel's `room.not_empty` while an open job still lies in it.

## Upgrading from 0.1.x

Steps for the operator (0 to 2) and the tenant administrator (3 and 4):

0. **Before the upgrade**, check each tenant for active templates the module's carrier could
   not place (see [Known limitations](#known-limitations)): an active template that carries a
   type of another module as well, and a hidden active template. Retire, unhide or clean them
   up first; otherwise the kernel's rules run fails and holds the module in that tenant.
1. Upgrade the kernel to 0.12.4 or later, then install `tpl` 0.2.3 (and `dms` 0.5.1 or later, which
   `tpl` requires; the tags `v0.2.0` and `v0.2.1` have no package). The kernel loads the new version
   in every tenant: it creates the rooms `tpl/active` and `tpl/requests` and runs the module's rules
   over the whole stock (in chunks of 1,000 objects), which places the active templates. When you
   install on running servers (see step 2 for the order with the servers stopped): **until that run
   is through, the module's operations and every write of its types answer `module.upgrade_pending`
   (409) in that tenant; reads work.** Version 0.1.9 does not load on such a kernel
   (`module.conditions_unsupported`): its profiles carry conditions.
2. **Kernel 0.12.5 or later: accept `tpl:user` as `dropped`.** The kernel's command `i3cm-server
   upgrade-012` lists per tenant, under `dropped`, every assigned profile whose earlier rows carried
   a condition. `tpl:user` of 0.1.x had five such rows (read active templates, read the assets of
   active templates, read own jobs, read own runs, delete own finished jobs). So every tenant where
   `tpl:user` is assigned, directly or through `tpl:author`, shows `dropped:tpl:user` under
   `attention`, with the reason `condition`. Accepting it is correct: in 0.2.x the room `tpl/active`
   and the request rooms replace those conditions, the assignments of `tpl:user` stay and give the
   new rows, and the module builds no replacement assignments (it has no `upgrade` hook; an account
   gets `tpl:requester` at its next request). With every server stopped, run `i3cm-server
   upgrade-012 --accept-dropped <tenant>` for each such tenant, at the point the kernel's operator
   guide names in its order for the upgrade to 0.12 (after the start migration and the module sync,
   before the servers start again). Install `tpl` 0.2.3 before that point: `--apply` refuses while
   an active module is not loaded (`upgrade.modules_not_ready`), and 0.1.9 does not load. In that
   order the rules run during `--apply`, and tenants do not answer `module.upgrade_pending` once the
   servers are up. The command accepts every entry of the tenant that needs acceptance, so read the
   entries of other modules first. The kernel serves the tenant without the acceptance, and
   `upgradeStock` does not depend on it, but `upgrade-012 --finish` waits until it is given.
3. Once operations answer again, in each tenant, an account with `tpl:admin` (or a tenant
   administrator) calls `tpl:upgradeStock {}`, then again with the `next` of each answer, **until an
   answer has no `more`**. See [`upgradeStock`](#upgradestock). Users see their earlier jobs only
   after this and their next request.
4. If the last answer has `failed` above 0, look at `failedIds` (and the `tpl:UpgradeFailure`
   objects in the room `tpl`), clear the cause, and run again with `{"retryFailed": true}`.

What happens to the data:

| Data | What happens |
|---|---|
| Rooms `tpl/active`, `tpl/requests` | created by the kernel below the existing room `tpl` |
| Active templates | get the additional placement in `tpl/active` (placement rule); their assets follow |
| Jobs and runs in `tpl` | moved into request rooms by `upgradeStock`; no assignment |
| Jobs and runs without a readable account | stay in `tpl` |
| Documents, `tpl:Settings` | stay where they are |
| Assignments of `tpl:admin`, `tpl:renderer`, `tpl:keeper` | kept |
| Assignments of `tpl:user` and `tpl:author` | should stay: the profile names are unchanged. Check them after the upgrade and assign again what is missing |

Changes in behaviour against 0.1.9:

1. After the upgrade a user sees their earlier jobs and runs only after their next
   `request` or `startRun` that opens a job. Until then continuing an earlier run
   (`startRun` with `run`) answers `tpl.not_found`, because the caller does not read the
   run.
2. Assignments of `tpl:user` and `tpl:author` should stay; check them after the upgrade (see
   the table).
3. Whoever loses `tpl:user` keeps `tpl:requester` at their request room and still reads
   their jobs there, until the tenant administrator ends that assignment. In 0.1.9 this
   ended with the profile. When you take `tpl:user` from an account, also end its
   `tpl:requester` assignment; it lies in the room `tpl/requests/<account id>`. Any account
   whose `request` or `startRun` creates a job gets `tpl:requester`, also one that reads
   active templates through another profile than `tpl:user`.
4. A job that is not `done` or `failed` cannot be deleted by anyone, administrators
   included (`tpl.job_open`, 409, instead of "not found"). See [`guardJobDelete`](#guardjobdelete)
   for how to end a job no drone finishes.
5. `tpl.target_ambiguous` (422) for a first object in several rooms, see
   [Where the document goes](#where-the-document-goes). A request without objects no longer
   needs read access to the room object `tpl`.
6. An account that already reads its request room for another reason does not get
   `tpl:requester`, see [Request rooms](#request-rooms).
7. An author can create a template or an asset directly in `tpl/active`; it is then
   readable by users in every status (see [Profiles and the carrier](#profiles-and-the-carrier)).
   `request` and `startRun` still reject such a template for users with
   `tpl.template_inactive`.

Nothing else changes: templates, engines, workers, e-invoices, data rules, titles, error
ids and the drone job contract are as in 0.1.9, except that `store` takes the drone's file as a
ticket of the kernel (`tk_…`), as the kernel from 0.12 on hands files over.

## `upgradeStock`

Brings the stock of 0.1.x over: every `tpl:Job` and `tpl:Run` still lying in the room `tpl`
moves into the request room of the account in `requestedBy` (place there, remove from
`tpl`). The operation finds or creates the request room as `request` does. **It assigns
nothing**: an account gets `tpl:requester` at its next `request` or `startRun`. Templates,
assets, settings and documents stay where they are; the kernel's placement rule places the
active templates.

Who may call it: whoever may create `tpl:Settings` in the room `tpl`, that is `tpl:admin` at
`tpl` (or above) and tenant administrators. Others get `rights.denied` (404) and nothing is
written. The operation works as the carrier `tpl:system`.

| Parameter | Type | Meaning |
|---|---|---|
| `next` | object, optional | The `next` of the previous answer, unchanged. Without it the run starts from the beginning |
| `retryFailed` | boolean, optional | Delete the failure marks first and try those objects again. Only with a run from the beginning: together with `next` it is refused (`tpl.bad_params`) |
| `limit` | integer 1 to 100, optional | Jobs and runs one call handles at most; default 50 |

Each call does a bounded part: at most `limit` jobs and runs, at most 20 pages of the room
`tpl`, request rooms for at most 20 accounts, and no further object after 5 seconds (the
kernel stops an order after 10). A call that stops early answers `more` and a `next` that goes
on where it stopped. If a call still ends with the kernel's `module.timeout`, nothing of it was
written: repeat it with the same `next` and a smaller `limit`. The steps, in this order:

1. `clearFailures` (only with `retryFailed`): deletes the `tpl:UpgradeFailure` marks.
2. `jobs`: moves the jobs that lie in `tpl`.
3. `runs`: moves the runs that lie in `tpl`.
4. `report`: counts the failure marks. Only reads, in a call of its own after a call that
   moved something.

The work is found by listing what still lies in the room `tpl`: an object leaves that list when
it moves. A run from the beginning over a stock that was brought over writes nothing.

The answer:

```json
{
  "jobs": { "moved": 100, "orphans": 0, "frozen": 2 },
  "runs": { "moved": 0, "orphans": 0, "frozen": 0 },
  "failed": 0,
  "failures": { "marked": 0, "cleared": 0, "unmarked": 0 },
  "more": true,
  "next": { "step": "jobs", "after": "…" }
}
```

- `moved`: moved in this call. `frozen`: of those, frozen objects. Placing and removing do
  not change an object, so a frozen job moves like any other; it is counted, not written.
- `orphans`: without a readable account in `requestedBy` (the account was deleted); they stay
  in `tpl`. Only holders of rights at `tpl` (`tpl:renderer`, the carrier) read them. A later
  run counts them again.
- `failed`, `failedIds` (at most 50): objects passed over in this call. In the last answer
  (without `more`) they are the totals of the failure marks in the tenant.
- `failures`: marks written (`marked`) and deleted (`cleared`) in this call, and objects passed
  over without a mark (`unmarked`, listed in `unmarkedIds`).
- `more` and `next`: there is more; call again with `{"next": …}`. The last answer has neither.

Open jobs stay open; drones still find them through their filters.

**A failing object.** A write that fails aborts the whole call: the kernel rolls back
everything the call wrote. The call answers `tpl.upgrade_object_failed` (409) with `params.id`,
`params.step`, `params.cause` (the kernel's error id and the start of its description) and
`params.next`: the start of the failed
call with the object in `skip`. Calling again with that `next` passes the object over, writes a
mark `tpl:UpgradeFailure` (`objectId`, `step`, `cause`) and goes on. Later runs pass a marked
object over without trying it, until a run with `retryFailed` deletes the marks. So an object is
marked only after a real failed attempt. If writing the mark fails too, the answer is
`tpl.upgrade_mark_failed` (409) with a `next` in which the entry is `unmarked`; with that `next`
the object is passed over without a mark (and tried again by the next run).

Kernel errors that are not about one object are passed on unchanged and never lead to a mark:
`order.retry` (the room tree is locked by a concurrent request), `module.…` (for example
`module.upgrade_pending`, `module.timeout`), `rights.denied`, `placement.denied`,
`placement.no_target`, `room.…` and `grant.…`. Repeat the call with the same `next` once the
cause is gone. If objects fail three times with the same error id in one run, the run stops
with `tpl.upgrade_systemic` (409, `params.cause`, `params.count`) and nothing of that call is
written: the cause is likely not one object. `lock.held` does not count toward this: drones lock
open jobs, so a held lock is a matter of one object, which is marked. After
`tpl.upgrade_systemic`, fix the cause, then run again without `next` and without `retryFailed`; marked objects are passed over, the rest is tried. Use `retryFailed` only to retry the marked objects. Moving jobs takes the room-tree lock as `request` does, so bring the stock over when
the tenant is quiet.

## Filters and aspects

Named filters:

| Filter | Type | Condition |
|---|---|---|
| `@tpl:openJobs` | `tpl:Job` | `state = 'open' and worker = 'templates'` |
| `@tpl:openOfficeJobs` | `tpl:Job` | `state = 'open' and worker = 'templates-office'` |
| `@tpl:openLatexJobs` | `tpl:Job` | `state = 'open' and worker = 'templates-latex'` |
| `@tpl:failedJobs` | `tpl:Job` | `state = 'failed'` |
| `@tpl:activeTemplates` | `tpl:Template` | `status = 'active'` |

`@tpl:openJobs` is the work list of drones that run the worker `templates` (Typst, and
DOCX or ODT without LibreOffice). `@tpl:openOfficeJobs` is the work list of drones that run
`templates-office` (DOCX or ODT to PDF with LibreOffice). `@tpl:openLatexJobs` is the work
list of drones that run `templates-latex` (LaTeX to PDF with pdfLaTeX). A job is in exactly
one of them.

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

Objects the caller cannot read are left out. A reference end the object does not have is
not an error: it gives `null`, or `[]` with `end[]`. An end with more than 100 objects is
refused with `tpl.too_many_objects`; use an operation for long lists.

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
- The operation is on the tenant's allow-list: it is listed in `dataOperations` of a
  `tpl:Settings` object. Otherwise `request` and `startRun` answer 422
  `tpl.operation_not_allowed`. Without settings no data operation is allowed. The list is
  read by the module's carrier, at each request. It reads the `tpl:Settings` objects
  without a condition, at most 10, and joins their `dataOperations`. There is no
  condition because list attributes cannot be filtered on; settings objects are few.

The module cannot tell what an operation does. The allow-list is the tenant's decision
that an operation is fit to run with the requester's rights; the people with the profile
`tpl:admin` keep it.

In the parameters, at any depth:

- the string `"$id"` is replaced by the id of the first object (or `null` without objects);
- the string `"$ids"` is replaced by the list of all object ids of the job.

For the job about `I`, the call above is `sales:invoiceData` with
`{"invoice": "I", "all": ["I"]}`. The answer must be a JSON object; it becomes the data.

A rule with `op` takes only `op` and `params`. A rule without `op` takes only `follow`.
Any other key is refused with `tpl.bad_data_rule`.

### Several objects

A job can concern several objects. Without `op`, the data are then
`{"items": [...]}` with one entry per object, each read as described above. Without any
object the data are `{}`.

### Rights, storage and hash

- The data are read with the rights of the person asking, at the time of the request.
  What that person cannot read is not in the data.
- The data are stored with the job as the text `tpl:data`. The drone renders from this
  text. It does not read the objects again.
- The text is cleared when the job ends: at `store` and at a final `fail`. Only the hash
  stays, on the job and on the document.
- The text is the JSON with object keys in sorted order and no extra white space. Equal
  data give equal text.
- `dataHash` is `sha256:` followed by the hex SHA-256 of this text. The same data give the
  same hash on any day.
- A data text larger than 4 MiB is refused with `tpl.data_too_large`.

The document is filed in one room, the room of the first object. With `follow`, with an
operation or with several objects, the data can come from objects in other rooms. These
data then land in the target room, where everyone who reads the room sees the document.
The module does not narrow this. The template author scopes the data rule so that a
document holds only what belongs in the room it goes to.

### The template hash

A job is made from the template as it was at the request. The job records that state as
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
open jobs.

`jobInput` and `store` compute the hash again and compare. If it differs, they answer 409
`tpl.template_changed`. A new template file, a change of one of the five attributes, and
an added, removed, renamed or replaced asset change the hash.

Everything else does not count. Renaming or retiring a template, or changing its
`titlePattern`, `dataRule`, `kind`, `forType` or texts, does not fail open jobs.

The object version of the template cannot be used for this. The kernel moves the version
also when a job is linked to the template, so every request would look like a change.

### E-invoices

A template with `eInvoice` makes invoices with an embedded electronic invoice. The worker
`templates` then reads the invoice from the job's data, computes its amounts and writes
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

`titlePattern` gives the title of the job and of the document. `{field}` is replaced by
the top-level field of the data with that name. `{a.b}` and `{a.b.c}` follow a path of
object keys, for example `{invoice.number}`. A path has at most three keys; a deeper one
gives nothing. White space around the whole name inside the braces is ignored:

- a string or a number is inserted;
- a missing field or any other value gives nothing;
- a `{` without a closing `}` stays as it is.

Runs of white space become one space, and the title is cut to 200 characters. A template
without `titlePattern` uses its `name`.

A `titlePattern` that is blank, or whose result is empty, gives no title. Then `request`
answers `"title": null`, `jobInput` sends `"name": "document"` and `store` titles the
document `Document`.

| Pattern | Data | Title |
|---|---|---|
| `Rechnung {number}` | `{"number": "R-1"}` | `Rechnung R-1` |
| `{n}. Mahnung {missing} {o}` | `{"n": 3, "o": {}}` | `3. Mahnung` |
| `offen {` | any | `offen {` |
| `Rechnung {invoice.number}` | `{"invoice": {"number": "R-1"}}` | `Rechnung R-1` |
| `{a.b.c.d}` | `{"a": {"b": {"c": {"d": "x"}}}}` | empty: the path is too deep |

## Operations for people

Operations are called as `tpl:request` and `tpl:startRun`. Both run these checks in the
caller's identity before anything is written:

1. The template can be read and is a `tpl:Template`. Otherwise `tpl.not_found`.
2. The template has the status `active`. A template in another status can be used only by
   someone who may write it. Otherwise `tpl.template_inactive`.
3. The template has content. Otherwise `tpl.no_content`.
4. The `dataRule` is valid. Otherwise `tpl.bad_data_rule`.
5. A data operation named in the rule is on the tenant's allow-list. Otherwise
   `tpl.operation_not_allowed`. The list is joined from the `tpl:Settings` objects, read
   without a condition, at most 10.
6. The template has at most 100 assets. Otherwise `tpl.too_many_assets`.
7. Every asset of the template can be read and has a name that is set, unique among the
   assets and not `template`. Otherwise `tpl.bad_asset`. This is checked here so that a
   drone never takes a job it cannot run.
8. The template's `engine` can write its `output`: `typst` and `latex` write `pdf`, `docx`
   writes `docx` or `pdf`, `odt` writes `odt` or `pdf`, and `odt` to `pdf` not with `pdfRoute`
   `worker`. Otherwise `tpl.bad_template`.
9. The template's `pdfStandard`, if set, can be written on its route. Otherwise
   `tpl.bad_template`. A standard the worker cannot write would otherwise fail every job
   later, at the drone.

   | Route | Allowed `pdfStandard` |
   |---|---|
   | Worker `templates-office` (LibreOffice) | none, `a-1b`, `a-2b`, `a-3b` |
   | Worker `templates-latex` (pdfLaTeX) | none, `a-2b`, `a-3b` |
   | Worker `templates`, `docx` to `pdf` (`pdfRoute` `worker`) | none, `a-2b` |
   | Worker `templates`, every other job | none, `a-1b`, `a-2b`, `a-2u`, `a-2a`, `a-3b`, `a-3u`, `a-3a`, `a-4`, `ua-1` |

   The value is compared exactly, in lower case. `A-3b` is refused here, although the
   Typst engine itself reads standards in any case.

10. `eInvoice`, if set, names a known profile (`factur-x-en16931` or `factur-x-basic`),
    the template has `engine` `typst` and `output` `pdf`, and its `pdfStandard` is empty or
    exactly `a-3b` in lower case. Otherwise `tpl.bad_template`.
11. `documentDate`, if given, is a calendar date `YYYY-MM-DD`. Otherwise `tpl.bad_params`.
12. Every object can be read. Otherwise `tpl.not_found`.
13. If the template has a `forType`, every object carries that type. Otherwise
    `tpl.wrong_type`. An empty or blank `forType` means any type.
14. The caller may create a `dms:Document` where the document goes. Otherwise
    `tpl.no_target_rights`; for an object in several rooms possibly
    `tpl.target_ambiguous` (see [Where the document goes](#where-the-document-goes)).

Both operations also choose the job's worker here. A template with `engine` `latex` gets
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
and accepts the template; a drone with the default build then fails every such job with
`worker.bad_task`.

Check 14 exists because of where the document goes. The document is filed in a room of
the first object. It holds data read with the caller's rights, and everyone who reads that
room can see it. So only someone who could file a document there may ask for one. A
request without objects targets the module room `tpl`, with the same check.

### `request`

Opens one job for one document.

| Parameter | Type | Meaning |
|---|---|---|
| `template` | string, required | Id of the template |
| `object` | string, optional | Id of the object the document is about |
| `objects` | list of strings, optional | Ids of several objects; duplicates are dropped |
| `title` | string, optional | Title instead of the one from `titlePattern`; trimmed and cut to 200 characters. A blank one is ignored |
| `documentDate` | string, optional | Date of the document, `YYYY-MM-DD`. Default: the UTC day of the request |

`object`, if given and not already in `objects`, is put first. The first object decides
the target room. `object` and `objects` together may name at most 50 objects; more give
`tpl.too_many_objects`.

Request and answer:

```json
{ "template": "T", "object": "I" }
```

```json
{ "job": "J", "title": "Rechnung R-1", "dataHash": "sha256:…" }
```

`title` is `null` if the job has no title.

`request` has no check of its own against a repeated call: a second call opens a second
job and so a second document. A client that may send the call again after a lost answer
must therefore send the kernel's header `Idempotency-Key` (see
[Repeating a call](#repeating-a-call)).

The job is created in the caller's request room with `state` `open`, `attempts` `0`, the `worker`,
the `documentDate`, the `templateHash`, the data text and the target room. It is linked to the template, the
caller (`requestedBy`) and the objects (`subjects`).

Errors: `tpl.bad_params`, `tpl.not_found`, `tpl.template_inactive`, `tpl.no_content`,
`tpl.bad_data_rule`, `tpl.operation_not_allowed`, `tpl.too_many_assets`, `tpl.bad_asset`,
`tpl.bad_template`, `tpl.too_many_objects`, `tpl.wrong_type`, `tpl.no_target_rights`,
`tpl.data_too_large`, `tpl.target_ambiguous`, `tpl.no_module_room`, `tpl.order_result`. Errors of the kernel and of the data
operation are passed on, among them `order.retry` (see [Request rooms](#request-rooms)).

### `startRun`

Opens one job per object of a query, grouped in a run. Each job concerns one object.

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
target room, reads the data and prepares a job. An object for which this fails is not an
error of the call. It is listed in `skipped` with the error id, and no job is opened for
it. Errors that end there are `tpl.not_found`, `tpl.wrong_type`, `tpl.no_target_rights`,
`tpl.target_ambiguous`, `tpl.data_too_large` and, with a rule without `op`, `tpl.too_many_objects`. `errorId` is
`null` if the error has no id.

A data rule with `op` is different. If the data operation fails for one object, or does
not answer a JSON object, the whole call fails with that error. Nothing is skipped and
nothing is written. The reason is the kernel: a failed call of an operation aborts the
whole order, even if the module caught the error.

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

Each page of a run is taken once. The run keeps the `next` of its last call as `cursor`.
A call with `run` must give `after` equal to that cursor. Otherwise it answers 409
`tpl.run_cursor`: the page was taken already, or it is not the next one. The error's
`params.cursor` names the cursor. So a repeated call after a lost answer cannot open the
jobs of a page twice.

This protects a continuation only. A first call, without `run`, has no cursor to compare
against: repeated, it creates a second run with the same jobs. And a repeated continuation
answers `tpl.run_cursor`, not the lost answer. A client that may send a first call again
must therefore send the kernel's header `Idempotency-Key` with it, and should send it with
each continuation too (see [Repeating a call](#repeating-a-call)). The repeat then gets
the first answer, with `run`, `jobs`, `skipped` and `next`.

When a call takes the last page (`next` is `null`), the run's cursor becomes `!complete`.
A complete run cannot be continued: every further call with that `run` answers
`tpl.run_cursor`. Start a new run for new objects.

A run can be continued only by the caller who started it, with the same template and the
same condition. The condition must be exactly the text stored in the run's `filter`: a
`where` expression is compared literally, character by character. Any other call with
`run` answers `tpl.not_found`. The order of a continuation is valid only if the run still
has the version the operation read (`expectVersions`), so two continuations at the same
time cannot lose a `total`.

A new run is created in the caller's request room with the condition in `filter` (a filter name is
stored with a leading `@`). Each call adds the number of jobs it opened to `total`.
Skipped objects are not counted.

A call without `run` whose page yields no job creates no run. It answers `"run": null`
and an empty `jobs`, with `skipped` and `next` as usual:

```json
{ "run": null, "jobs": [], "skipped": [], "next": null }
```

A call with `run` whose page yields no job opens no job, but it still moves the run's
`cursor` to `next`, so that the page is not taken again. It answers that run's id and an
empty `jobs`.

Errors: `tpl.bad_params` (missing `template` or `type`, both or neither of `filter` and
`where`, `limit` out of range, `documentDate` not a date), `tpl.not_found` (template or
run), `tpl.run_cursor`, `tpl.template_inactive`, `tpl.no_content`, `tpl.bad_data_rule`,
`tpl.operation_not_allowed`, `tpl.too_many_assets`, `tpl.bad_asset`, `tpl.bad_template`,
`tpl.no_module_room`, `tpl.order_result`. Errors of the kernel, for example of the query or
`order.retry`, and of the data operation are passed on.

A call that only continues a run and opens no job on its page does no room work; it moves
the run's cursor only. A call whose page yields no job and no run returns before any room
work, as before.

### Repeating a call

The operations of this module are called through `POST /v1/modules/tpl/ops/{op}`. The
kernel takes a header `Idempotency-Key` on that endpoint, and the callers of this module
must use it where a repeated call would otherwise run twice:

| Call | Without the header, a repeat | Header |
|---|---|---|
| `request` | opens a second job | required for a call that may be repeated |
| `startRun` without `run` | creates a second run | required for a call that may be repeated |
| `startRun` with `run` | answers `tpl.run_cursor` instead of the lost answer | recommended |
| `fail` | adds one more to `attempts` | required |
| `jobInput` | answers the same | not needed |
| `store` | answers the document filed before | recommended |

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
such as a second failure of the same job, gets a new key.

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

## The drone job contract

This section is what a drone must implement to render jobs of this module.

The drone's account needs the profile `tpl:renderer`. With it the drone reads jobs,
templates and assets and may create `tpl:Attempt`. That right lets it lock open jobs, and
`store` and `fail` check for it. The drone writes nothing directly: results and failures
go through `store` and `fail`. It never attaches a `tpl:Attempt` (see
[`tpl:Attempt`](#tplattempt)).

### The loop

1. List the filter for the worker the drone runs (type `tpl:Job`): `@tpl:openJobs` for
   `templates`, `@tpl:openOfficeJobs` for `templates-office`, `@tpl:openLatexJobs` for
   `templates-latex`.
2. Lock a job. The lock is the kernel's; it keeps two drones from working on the same job.
3. Call `tpl:jobInput` with `{"id": <job>}`.
4. Run the worker named in `worker` with `task` and the inputs. For each input, read the
   content of `object`, check it against `sha256` and pass it under `name`.
5. On success, upload the worker's file to the kernel and call `tpl:store` with the ticket
   (`tk_…`) the upload answered.
6. On an error, call `tpl:fail`.

A drone may repeat any of these calls after a lost answer. `jobInput` answers the same for
the same job. `store` answers the same document for a job already done. A call for a job
that is closed otherwise answers 409 `tpl.job_closed`; the drone then drops the job.

`fail` is different: every call that runs adds one to `attempts`. A drone must therefore
send `fail` with the header `Idempotency-Key` and repeat it with the same key and the same
body, so that a repeat after a lost answer is not counted as a further attempt. It should
send the header with `store` as well. See [Repeating a call](#repeating-a-call).

Any other answer of `jobInput` or `store` with an error id of this module (`tpl.…`) is a
failure of the job. The drone reports it with `fail`: `status` `failed`, and `errorId`,
`description` and `hint` taken from the answer. This includes 409 `tpl.template_changed`:
the template was changed after the request, the job closes as failed and the document is
asked for again.

Errors that are not `tpl.…` come from the kernel and are not failures of the job. Examples
are `lock.held`, `order.retry`, `version.changed` and any 5xx answer. The drone does not
call `fail` for them. It releases its lease on the job and tries again later.

A result that is too large is not among them. Module code reads an upload of at most
16 MiB; `store` turns the kernel's refusal into 422 `tpl.result_too_large`, a failure of
the job.

```json
{
  "id": "J",
  "status": "failed",
  "errorId": "tpl.template_changed",
  "description": "the template was changed after the document was requested",
  "hint": "report the job as failed; request the document again"
}
```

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
    { "name": "template", "object": "T", "sha256": "aa…" },
    { "name": "fonts/Brand.otf", "object": "A2", "sha256": "…" },
    { "name": "logo.png", "object": "A1", "sha256": "bb…" }
  ]
}
```

- `worker`: the job's `worker`: `templates`, `templates-office` or `templates-latex`. All
  three are in this repository, in `worker/`, `worker-office/` and `worker-latex/`. A drone runs a job only with the worker
  named here.
- `task`: the worker's task, to be passed on unchanged. See
  [Task](README.md#task) in the README. All workers take the same task.

  | Field | Source | If absent |
  |---|---|---|
  | `engine` | the template's `engine` | `typst` |
  | `output` | the template's `output` | `pdf` |
  | `data` | the job's text `tpl:data`, parsed | always present; text that is not JSON gives `tpl.broken_job` |
  | `locale` | the template's `locale` | `de-DE` |
  | `today` | the job's `documentDate` | error `tpl.broken_job` |
  | `name` | the job's `title` | `document` |
  | `pdfStandard` | the template's `pdfStandard` | field left out when the attribute is absent or blank |
  | `eInvoice` | the template's `eInvoice`, trimmed | field left out when the attribute is absent or blank |

- `inputs`: a list of `{name, object, sha256}`. `object` is the id of an object whose
  content the drone reads. The first entry is always `template`: the template itself. The
  assets follow, sorted by name, each under its asset `name`. An asset without a name is
  left out; `jobInput` relies on the checks made at the request, which refuse such a
  template.
- `sha256` is the checksum of the object's content as the kernel describes it, or `null`
  if the view gives none. The drone compares it with what it fetched. `jobInput` checked
  the template hash a moment earlier, but the content can change between that answer and
  the drone's read. If the checksum differs, the drone fails the job with `fail`, under an
  error id of its own.

The operation runs in the drone's identity, without the carrier. It reads the template as
it is now and compares its hash with the job's `templateHash`. A template changed since
the request gives `tpl.template_changed`, so a job is only ever rendered from the template
state it was requested with.

Errors:

| Error id | Status | When |
|---|---|---|
| `tpl.bad_params` | 400 | `id` is missing or not a string |
| `tpl.not_found` | 404 | The drone cannot read the object, or it is not a job |
| `tpl.job_closed` | 409 | The job is not `open` |
| `tpl.template_changed` | 409 | The template's hash differs from the job's `templateHash` |
| `tpl.broken_job` | 400 | The job has no template or no `documentDate`, or its data are not JSON |
| `tpl.too_many_assets` | 422 | The template has more than 100 assets |
| `tpl.bad_asset` | 422 | An asset is called `template` |

Errors of the kernel are passed on, for example when the drone cannot read the template
or an asset.

### `store`

Files the worker's result and closes the job.

| Parameter | Type | Meaning |
|---|---|---|
| `id` | string, required | Id of the job |
| `status` | string, required | Must be `done` |
| `upload` | string, required | The kernel's ticket (`tk_…`) for the drone's file, as its upload answered it |
| `mediaType` | string, required | Media type of the file. It must fit the template's `output`, see below |
| `filename` | string, optional | File name; default is the job's title. Sanitised, see below |
| `texts` | optional | Texts of the worker's result. Accepted and ignored: the module stores none |
| `metrics` | object, optional | Returned in the answer, not stored |
| `toolVersion` | string, optional | Recorded on the job and in `tpl:Generated`; default is the job's `worker` |

The file must be what the template promises. Any other media type is refused with
`tpl.bad_params` (`params.param` is `mediaType`).

| Template `output` | Media type |
|---|---|
| `pdf` | `application/pdf` |
| `docx` | `application/vnd.openxmlformats-officedocument.wordprocessingml.document` |
| `odt` | `application/vnd.oasis.opendocument.text` |

The file is read from the drone's ticket; the ticket stays valid, and the module attaches a
ticket of its own as the document's content. Module code reads at most 16 MiB. A larger
upload gives 422 `tpl.result_too_large`. This is a failure of the job, to be reported with
`fail` like every other `tpl.…` error: it does not pass by trying again.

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
  "id": "J",
  "status": "done",
  "upload": "tk_…",
  "mediaType": "application/pdf",
  "toolVersion": "templates@0.1.0",
  "metrics": { "pages": 1 }
}
```

```json
{ "job": "J", "document": "D", "metrics": { "pages": 1 } }
```

What the operation writes, as the carrier `tpl:system`. It is one order: all of it is
written, or none of it.

- a `dms:Document` in the job's `targetRoom` (the module room if the job has none), with
  the job's `title` (default `Document`) and `documentDate`;
- the file as the document's content. In the example the file name is `Rechnung R-1.pdf`;
- `tpl:Generated` attached to the document, with the `templateHash`, the job's `dataHash`
  and `engine` (in the example `typst (templates@0.1.0)`), and linked to the template;
- on the job: `state` `done`, `toolVersion`, `errorId` cleared (an earlier `retry` may
  have set it), and the link `result` to the document;
- the job's text `tpl:data` cleared. The data served their purpose; only `dataHash` stays,
  on the job and in `tpl:Generated`;
- a link `dms:Document.concerns` from the document to each subject of the job.

The order is valid only if the job still has the version the operation read
(`expectVersions`). Two reports of the same job at the same time cannot both be written.

`store` checks the template hash again, as `jobInput` does. A template changed since the
request gives `tpl.template_changed` and nothing is written. This check comes before the
check of the media type, which reads the template's `output`: the file is judged against
the template as it was requested, and for a changed template the answer is
`tpl.template_changed`, whatever the media type.

The caller must be able to read the job and must hold the right to create `tpl:Attempt`
on it; otherwise the answer is 400 `tpl.not_a_renderer`. The module does not check the
lock; that is left to the kernel.

Idempotence: for a job that is already `done`, `store` writes nothing and answers
`{job, document}` with the document filed before. `id` and `status` are still required,
and the caller must still be a renderer. `upload` and `mediaType` are not looked at in
that case, and the answer has no `metrics`:

```json
{ "job": "J", "document": "D0" }
```

A done job without a `result` link answers `"document": null`.

Errors:

| Error id | Status | When |
|---|---|---|
| `tpl.bad_params` | 400 | `id`, `status`, `upload` or `mediaType` is missing; `status` is not `done`; `mediaType` does not fit the template's `output` |
| `tpl.not_found` | 404 | The drone cannot read the object, or it is not a job |
| `tpl.not_a_renderer` | 400 | The caller may not create `tpl:Attempt` on the job |
| `tpl.job_closed` | 409 | The job is `failed` |
| `tpl.template_changed` | 409 | The template's hash differs from the job's `templateHash` |
| `tpl.broken_job` | 400 | The job has no template |
| `tpl.no_module_room` | 404 | The job has no `targetRoom` and the room `tpl` is missing; `params.room` is `tpl` |
| `tpl.order_result` | 400 | The kernel did not report the created document |

Errors of the kernel are passed on, for example an unknown ticket or a job whose
version changed.

### `fail`

Records a failure.

| Parameter | Type | Meaning |
|---|---|---|
| `id` | string, required | Id of the job |
| `status` | string, required | `failed` or `retry` |
| `errorId` | string, required | The worker's error id |
| `description` | string, required | The worker's description |
| `hint` | string, optional | The worker's hint |

Every call adds one to `attempts`, whatever the `status`. The operation cannot tell a
repeat of a call from a new failure. The drone must send the header `Idempotency-Key` and
use the same key when it repeats the call (see [Repeating a call](#repeating-a-call));
without it, a `retry` repeated after a lost answer uses up two of the three attempts.

- `failed` closes the job: `state` becomes `failed`.
- `retry` closes the job as `failed` if `attempts` has now reached 3. Otherwise the job
  stays `open` and remains in its work list.

When the job closes as `failed`, its text `tpl:data` is cleared. A job kept open by
`retry` keeps its data.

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

Like `store`, the order is valid only if the job still has the version the operation read,
and the caller must hold the right to create `tpl:Attempt` on the job.

Errors:

| Error id | Status | When |
|---|---|---|
| `tpl.bad_params` | 400 | `id`, `status`, `errorId` or `description` is missing; `status` is neither `failed` nor `retry` |
| `tpl.not_found` | 404 | The drone cannot read the object, or it is not a job |
| `tpl.not_a_renderer` | 400 | The caller may not create `tpl:Attempt` on the job |
| `tpl.job_closed` | 409 | The job is `done` or `failed` |

Errors of the kernel are passed on, for example a job whose version changed.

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

Errors of the kernel are passed on unchanged by every operation. They keep their own ids
and statuses and are not in this table.

| Error id | Status | Meaning |
|---|---|---|
| `tpl.bad_params` | 400 | A parameter is missing or has the wrong type or value; `params.param` names it |
| `tpl.not_found` | 404 | A template, object, job or run does not exist or cannot be read |
| `tpl.no_module_room` | 404 | One of the rooms `tpl`, `tpl/active`, `tpl/requests` is missing in the tenant; `params.room` names it |
| `tpl.job_closed` | 409 | The job is no longer open |
| `tpl.template_changed` | 409 | The template was changed after the document was requested |
| `tpl.run_cursor` | 409 | `startRun` with `run`: `after` is not the run's cursor |
| `tpl.job_open` | 409 | A job that is not `done` or `failed` was to be deleted |
| `tpl.upgrade_object_failed` | 409 | `upgradeStock` could not move one object; nothing of the call was written. `params.id`, `params.step`, `params.cause`, `params.next` (with the object in `skip`) |
| `tpl.upgrade_systemic` | 409 | `upgradeStock`: objects failed three times with the same error id (other than `lock.held`) in one run; the run stops. `params.cause`, `params.count`. Fix the cause, then run again without `next` and without `retryFailed` |
| `tpl.requester_reserved` | 409 | `request` or `startRun` by an agent a person invited: the module may not assign `tpl:requester` to it; nothing was written |
| `tpl.upgrade_mark_failed` | 409 | `upgradeStock` could not write the failure mark of an object; nothing of the call was written. `params.next` passes it over without a mark |
| `tpl.template_inactive` | 422 | The template is not active and the caller may not write it |
| `tpl.no_content` | 422 | The template has no file |
| `tpl.bad_data_rule` | 422 | `dataRule` is not valid, or the data are not a JSON object |
| `tpl.operation_not_allowed` | 422 | The data operation of the rule is not in `dataOperations` of the tenant's `tpl:Settings` |
| `tpl.bad_template` | 422 | The template's `engine` cannot write its `output`, `odt` to `pdf` is asked with `pdfRoute` `worker`, its `pdfStandard` cannot be written on its route, or its `eInvoice` is unknown or set without `typst`, `pdf` and an empty or `a-3b` `pdfStandard` |
| `tpl.result_too_large` | 422 | The file handed to `store` is larger than 16 MiB |
| `tpl.data_too_large` | 422 | The data text is larger than 4 MiB |
| `tpl.too_many_objects` | 422 | More than 50 objects for one document, or more than 100 at a followed end |
| `tpl.no_target_rights` | 422 | The caller may not create a `dms:Document` where the document would go |
| `tpl.wrong_type` | 422 | An object does not carry the template's `forType` |
| `tpl.target_ambiguous` | 422 | The first object lies in several rooms, and not exactly one of them is read by the caller and allows filing a `dms:Document`; `params.rooms`, `params.count` |
| `tpl.bad_asset` | 422 | An asset cannot be read, has no name, shares its name with another asset or is called `template` |
| `tpl.too_many_assets` | 422 | The template has more than 100 assets |
| `tpl.not_a_renderer` | 400 | `store` or `fail` was called by someone who may not create `tpl:Attempt` on the job |
| `tpl.broken_job` | 400 | The job lacks its template or its document date, or its data are not JSON |
| `tpl.order_result` | 400 | The kernel did not report an object the operation created |
| `tpl.unknown_operation` | 400 | The component was called with an operation it does not have |

## Limits

| Limit | Value | Where |
|---|---|---|
| Objects of one `request` (`object` plus `objects`) | 50 | `MAX_OBJECTS` |
| Jobs opened by one `startRun` call | 50 | `MAX_OBJECTS`; `limit` may lower it |
| Data of one job, as JSON text | 4 MiB | `MAX_DATA_BYTES` |
| Assets of one template | 100 | `request`, `startRun`, `jobInput` |
| Objects at one followed reference end | 100 | data rule `follow` |
| Title | 200 characters | `titlePattern` and the parameter `title` |
| File name before the extension | 120 characters | `store` |
| Attempts of one job | 3 | `MAX_ATTEMPTS` |
| Result file handed to `store` | 16 MiB | the kernel's limit for a ticket a module reads; `tpl.result_too_large` |
| Jobs and runs handled by one `upgradeStock` call | 50 by default, `limit` up to 100 | `DEFAULT_LIMIT`, `OBJECTS_PER_CALL` |
| Accounts whose request room one `upgradeStock` call finds or creates | 20 | `ROOMS_PER_CALL` |
| Time after which an `upgradeStock` call starts no further object | 5 s | `DEADLINE_MS` |
| Object failures with one error id before a run of `upgradeStock` stops | 3 | `SYSTEMIC_AFTER` |
| Pages of the room `tpl` read by one `upgradeStock` call | 20 | `PAGES_PER_CALL` |
| Failure marks read by one `upgradeStock` call in the step `report` | 1,000 | `MARKS_PER_REPORT_CALL` |
| Ids in `failedIds` and `unmarkedIds` | 50 | `MAX_FAILED_IDS` |

## Building, packing, tests

The operations are a WebAssembly component for the target `wasm32-wasip2`:

```sh
cd ops
cargo build --release --target wasm32-wasip2 -p tpl-ops
# result: target/wasm32-wasip2/release/tpl_ops.wasm
```

The script `tools/typecat/pack.mjs` of the i3cm base repository packs the module: the
catalog part built from `i3cm/`, the component, the files in `i3cm/i18n/` and the sources.
Check out the base repository at the tag `v0.12.4`, the kernel the module is built against. The
same checkout provides the packer and the directory `types`.

The module requires `dms`, so the packer and `typecat` need the published package of `dms`
(0.5.1) to resolve `dms:Document`. Pass it with `--module`:

```sh
node <base repository>/tools/typecat/pack.mjs <base repository>/types . \
  --wasm ops/target/wasm32-wasip2/release/tpl_ops.wasm \
  --version <x.y.z> --out <dir> \
  --module dms-0.5.1.tar.gz
```

The CI does this on a tag `v<x.y.z>`, and its release job signs the package and publishes it.

The tests of the operations run natively, without a kernel. Two test hosts implement
`Host`: a fake that serves prepared objects and records the orders (data rules, titles,
hashes, worker choice, the drone contract), and `World`, a stateful model of the kernel's
rooms, placements, assignments, rights, visibility, frozen objects, orders, hooks and
transactions (request rooms, target room, the delete hook, `upgradeStock`, each row of
`tpl:keeper`). `World` reads the module's catalog, as the kernel's `typecat` writes it, from the
file named by `TPL_CATALOG`; without it every test that builds a `World` fails:

```sh
node <base repository>/tools/typecat/typecat.mjs <base repository>/types \
  --module dms-0.5.1.tar.gz --module . --out /tmp/tpl-catalog.json
cd ops
TPL_CATALOG=/tmp/tpl-catalog.json cargo test -p tpl-logic
```

`World` is a model and does not replace a test against the kernel.

Beyond these tests, the module was tested end to end against a running kernel with a
drone in job mode: a Typst template to PDF, a DOCX template, and a DOCX template to PDF
with the worker `templates-office` and LibreOffice, and a LaTeX template to PDF with the
worker `templates-latex` and TeX Live. The ODT paths are covered by the
native tests of the library and of the operations.

## Known limitations

- `tpl:requester` assigned by hand at `tpl/requests`, `tpl` or `root` exposes every job (see
  [Never assign `tpl:requester` by hand elsewhere](#never-assign-tplrequester-by-hand-elsewhere)).
  The kernel does not yet offer a way to reserve a profile to the module's carrier.
- A caller who reads no room objects gets `tpl.target_ambiguous` for an object in several
  rooms when they may file in more than one of them.
- Jobs whose account was deleted stay in the room `tpl` after an upgrade.
- **Agents a person invited** (delegated accounts) cannot get `tpl:requester` from the module:
  the kernel reserves assignments for them to their person and the tenant administrators. Their
  `request` and `startRun` answer `tpl.requester_reserved` (409) and write nothing. A tenant
  administrator creates the room below `tpl/requests` named by the agent's account id and
  assigns `tpl:requester` to the agent there; after that the agent's requests work.
- **The kernel's rules run after the upgrade needs `place` for every type of an active
  template.** The carrier holds `place` in `tpl/active` for `tpl:Template` only. An active
  template that also carries an explicit type of another module fails the run with
  `placement.denied`, and the kernel holds the module in that tenant. The same can happen with
  an active template the carrier cannot read, such as a hidden one. Check for such templates
  before the upgrade (see [Upgrading from 0.1.x](#upgrading-from-01x)).
- `upgradeStock` lists the room `tpl` as the carrier and does not see hidden jobs or runs; they
  stay in `tpl`.
- The cost of one page of `startRun` is not yet measured against the kernel's time budget for
  an operation (10 s). `upgradeStock` stops itself after 5 s. The unit tests are not yet checked by a mutation run.

- No synchronous rendering yet. Every document goes through a drone, including a single
  letter and a preview. The worker `templates-office` cannot run as a preview at all: it
  needs a tool.
- A job does not keep a copy of the template. If the template's file, one of the
  attributes `engine`, `output`, `pdfRoute`, `pdfStandard`, `locale` or one of its assets
  changes before the job is rendered and stored, the job fails with `tpl.template_changed`
  and the document must be requested again.
- `texts` sent to `store` are ignored. `metrics` are returned to the drone but not stored.
- The module does not verify what a data operation does. It checks the name (`ns:…Data`)
  and the tenant's allow-list.
- A result larger than 16 MiB cannot be stored (`tpl.result_too_large`).
- ODT to PDF needs the worker `templates-office`. There is no built-in converter for ODT.
- LaTeX templates write PDF only, with no standard, `a-2b` or `a-3b`, and never with an
  e-invoice. A LaTeX template can read the files its process can read in the tool
  container; see [SECURITY.md](SECURITY.md) for what the deployment must do.
- `purpose` is a convention. Nothing stops two templates with the same purpose in a room.
- DOCX to PDF with `pdfRoute` `worker` works only with a worker `templates` built with the
  feature `docx-pdf`. The request does not check this; with the default build the jobs
  fail at the drone with `worker.bad_task`.
- The data are cleared from a finished job; earlier versions of the job, kept by the
  kernel's versioning, may still hold them. A document can be checked against `dataHash`,
  but the module does not make it again from the job.
- A renderer that attaches a `tpl:Attempt` to a job makes the job unlockable. The module
  cannot detach it.
