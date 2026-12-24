# Operator guide

The operator installs the module `tpl` and its workers into an i3cm instance and runs the drones
and tool containers that render documents. Tenants activate and set up the module themselves; see
[../tenant-admin/README.md](../tenant-admin/README.md).

| Page | Content |
|---|---|
| this page | what to install, in which order, upgrades |
| [workers-and-drones.md](workers-and-drones.md) | the three workers, drones and what changes for them in 0.3, the LibreOffice and LaTeX routes, limits, Factur-X validation |
| [security.md](security.md) | what the deployment must provide |

The kernel's own operator guide (in [i3cm-base](https://github.com/i3cm-org/i3cm-base), `docs/operator/`)
describes installing modules and workers, trusted signing keys and tool offers in general.

## What a working setup needs

| Part | Needed for | Without it |
|---|---|---|
| Module package `tpl`, with the modules `dms` and `tasks` | every document | — |
| Worker package `templates` and a drone running it | Typst → PDF, DOCX → DOCX, ODT → ODT | those documents stay without content, waiting |
| Worker package `templates-office`, a drone running it, a LibreOffice tool container | DOCX or ODT → PDF (the default route) | those documents stay without content, waiting |
| Worker package `templates-latex`, a drone running it, a TeX Live tool container with an isolating runner | LaTeX → PDF | those documents stay without content, waiting; do not offer LaTeX without the isolating runner |

Tenants that use no Word or LibreOffice templates with PDF output need no LibreOffice; tenants
that use no LaTeX need no TeX Live. Install only what the tenants use.

## Install

1. **Build or obtain the packages.** The module package and the three worker packages, each
   signed by a key the instance trusts (development instances also take unsigned ones). How to
   build and pack: [../developer/building-and-testing.md](../developer/building-and-testing.md).
   Version 0.3.x needs kernel 0.12.7 or later and the modules `dms` 0.6.0-alpha.2 or later and
   `tasks` 0.7.0-alpha.11 or later (the versions 0.3.0-alpha.2 is built against).
   The three worker packages are unchanged against 0.2.x.
2. **Install the module** with the kernel's `module install`. From 0.3.0-alpha.2 the package
   carries browser code (`ui/tpl/`) and page templates; the server serves them to the frame, and
   it reads the template files once after a start, so pages count after the next start.
3. **Install the workers** with the kernel's `worker install` and restart the server; workers load
   at start. `GET /v1/workers` lists them; `templates` is previewable, the other two declare tools
   and are not.
4. **Provide the tool containers** for LibreOffice and TeX Live and the runner in each; see
   [workers-and-drones.md](workers-and-drones.md).
5. **Start the drones** for each worker that tenants need. Each drone works under a drone account
   that a tenant administrator creates with the profile `tpl:renderer`.

```sh
docker compose -f deploy/compose.yaml run --rm server module install tpl-<version>.tar.gz
docker compose -f deploy/compose.yaml run --rm server worker install templates-0.1.2.tar.gz
docker compose -f deploy/compose.yaml run --rm server worker install templates-office-0.1.1.tar.gz
docker compose -f deploy/compose.yaml run --rm server worker install templates-latex-0.1.2.tar.gz
docker compose -f deploy/compose.yaml restart server
```

(Commands as in the kernel's compose setup; adapt the file and service names to yours.)

## Upgrades

- **Module:** install the new package; tenants keep their templates and documents. The module
  has no lifecycle hooks, so nothing holds a new version back in a tenant. The stock of an
  earlier version is brought over by the operation `upgradeStock`, called per tenant.
- **Workers:** install the new package and restart. A waiting document is rendered by whichever
  version the drones run when they take it; the tool version is recorded in
  `tpl:Generated.engine`.
- **Templates and upgrades:** a document fails with `tpl.template_changed` if its template
  changed after the request; an upgrade of the module or a worker does not change templates.
- **Module `text`:** the next milestone replaces `tpl` by the mandatory module `text`. How an
  instance with `tpl` active gets there is an **open question**; see
  [../next-milestone.md](../next-milestone.md).

### From 0.3.x to 0.4.0-alpha

In 0.4 the caller creates the document it asks for, with its own rights, and needs the new
profile `tpl:issuer` for that. **After the update nobody can ask for a document until the tenant
administrator has assigned `tpl:issuer`.** Documents already waiting are still rendered. Drones
and worker components need no change. The order:

1. **Stop the tenant's drones.**
2. **Install** `tpl` 0.4.0-alpha and restart the server.
3. **In each tenant,** an account with `tpl:admin` (or a tenant administrator) calls
   `POST /v1/modules/tpl/ops/upgradeStock` with `{}`, then with `{"next": …}` from each answer,
   **until an answer has no `more`**, and reads the last answer: `failed`, `jobType`,
   `requestRooms` and `renderingRooms`. A `next` kept from 0.3 is refused (`tpl.bad_params`):
   start without it.
4. **The tenant administrator assigns `tpl:issuer`** at the rooms where documents are made
   (`renderingRooms` names the rooms where documents wait now), to the persons and accounts that
   ask, and `tpl:issuer` with `tpl:user` to the carrier of a module that asks with its carrier
   (see [../tenant-admin/README.md](../tenant-admin/README.md#who-may-ask-for-documents)).
5. **The tenant administrator assigns `tpl:generatedReader`** to the drone account of a module
   that looks for its finished documents, at the rooms where they lie.
6. **Start the drones.**

| Number in the last answer | Meaning | What to do |
|---|---|---|
| `requestRooms.removed`, `requestRooms.kept` | empty request rooms deleted with their assignments; rooms kept because they hold runs | nothing |
| `jobs.left`, `jobs.frozen`, `jobs.marked` (`jobs.more` above 1000) | jobs of 0.2 still in the tenant: not yet taken apart, frozen, or marked as failed | a frozen job is unfrozen by whoever froze it, a marked one cleared (`retryFailed`); then run again |
| `jobType` | `"free"`: no job is left; `"held"`: some are | a later version removes the type `tpl:Job`; upgrade to it only when every tenant answers `"free"` ([0032](../decisions/0032-job-type-goes-once-no-tenant-holds-a-job.md)) |
| `renderingRooms` | rooms with documents waiting or failed, with counts (at most 1000 documents read, 50 rooms named) | the tenant administrator assigns `tpl:issuer` and `tpl:steward` there |

Details: [MODULE.md, Upgrading from 0.3.0-alpha](../../MODULE.md#upgrading-from-030-alpha).

### From 0.2.x to 0.3.x

A tenant with stock of 0.2 can also go straight to 0.4.0-alpha: the steps below with the package
of 0.4, then steps 4 and 5 of the section above. A later version without the type `tpl:Job`
can no longer take jobs apart.

Version 0.3 has no job queue. A request creates the `dms:Document` at once, without content,
with the part type `tpl:Rendering`; drones find their work there. **Drones configured for 0.2
find no work after the upgrade** (their filters no longer exist; the kernel answers
`filter.unknown`), so the drones change together with the module. The three worker components
need no new version. The order:

1. **Stop the tenant's drones.** No drone then holds a lock on an open job while the stock is
   brought over.
2. **Install** kernel 0.12.7 or later, `dms` 0.6.0-alpha.2 or later and `tasks` 0.7.0-alpha.11 or
   later, then `tpl` 0.3.x. `tasks` must be active in every tenant that uses `tpl`. Pass the
   tasks named in `failed` and `frozenSkipped` of the sync answer of `tasks` on to the tenant
   administrator: they are tasks still linked into a series, and where `tpl` attached one, it
   cannot take it off until the link is gone (see the [operator guide of `tasks`][tasks-upgrade],
   "Upgrading to 0.7.0-alpha.10").
3. **In each tenant,** an account with `tpl:admin`, assigned as usual with the profile's
   rooms (or a tenant administrator), calls `POST /v1/modules/tpl/ops/upgradeStock` with `{}`, then with `{"next": …}` from each
   answer, **until an answer has no `more`**. If the last answer has `failed` above 0, clear the
   cause and run again with `{"retryFailed": true}`.
4. **The tenant administrator assigns `tpl:steward`** in the rooms where documents are made (see
   [../tenant-admin/README.md](../tenant-admin/README.md#the-steward)). Without it nobody sees
   the tasks of finally failed documents.
5. **Check the assignment of `tpl:renderer` on each drone account.** In 0.3 the profile reads
   `tpl:Rendering` and creates `tpl:Attempt` in `root`, because waiting documents lie in the
   rooms they go to. An assignment made the usual way, with the profile's rooms, carries the new
   rights. One made at the room `tpl` with `profileRooms: false` acts only there and does not
   reach documents in other rooms: end it and assign the profile again with its rooms.
6. **Start the drones with the configuration of 0.3**; see
   [workers-and-drones.md](workers-and-drones.md#what-changes-for-drones-in-03).

Between steps 2 and 3, new requests work at once and go the way of 0.3. Open jobs of 0.2 wait:
no drone finds them until `upgradeStock` has turned them into waiting documents. A run that was
started in 0.2 can be continued; `runState` counts its earlier documents only after step 3.

What `upgradeStock` does with the stock:

| Stock of 0.2 | What happens |
|---|---|
| Templates, assets, documents with `tpl:Generated` | stay, unchanged, frozen ones too |
| Open jobs | become documents waiting for their rendering, in the room the job named |
| Done jobs | are deleted; the document stays and is linked to its run |
| Failed jobs, and open jobs without their template or data | are deleted |
| Runs | stay and get the links to their documents |
| `tpl:Settings` | their `dataOperations` move into the one `tpl:Config`; the settings are deleted |
| Failure marks of 0.2 | get a task for the role `tpl:admin` |
| Assignments, request rooms | stay; `tpl:steward` is new, `tpl:renderer` to be checked |

**Numbers the tenant administrator reports to you.** Add them up over all answers of a run:

| Number | Meaning | What to do |
|---|---|---|
| `jobs.converted` | open jobs that became waiting documents | nothing; the drones render them |
| `jobs.finished` | done jobs taken apart | nothing |
| `jobs.dropped.failed` | failed jobs of 0.2, deleted | nothing was filed for them; whoever needs such a document asks for it again |
| `jobs.dropped.incomplete` | open jobs whose template or data were gone, deleted | as above |
| `jobs.rehomed`, `rehomedIds` (at most 50 job ids) | converted jobs whose target room was gone or not recorded: their document lies in the room `tpl` | the tenant decides where these documents belong and moves them once they are made |
| `failed`, `failedIds` | objects passed over and marked (`tpl:UpgradeFailure`, with a task for `tpl:admin`) | clear the cause (often a lock a drone held: step 1), then `{"retryFailed": true}` |

A call that ends with the kernel's `module.timeout` wrote nothing: repeat it with the same
`next` and a smaller `limit` (default 50). `tpl.upgrade_systemic` means the same error hit
several objects: fix the cause, then run again without `next` and without `retryFailed`; marked
objects are passed over, the rest is tried. Use `retryFailed` only to retry the marked objects.
`config.exists` means two calls ran at the same time; repeat the call. Details:
[MODULE.md, Upgrading from 0.2.x](../../MODULE.md#upgrading-from-02x) and
[`upgradeStock`](../../MODULE.md#upgradestock).

### From 0.1.x

Upgrade to 0.2.3 first, as that version's documentation describes (kernel 0.12.4 or later,
accepting `tpl:user` as `dropped`, `upgradeStock` of 0.2), then to 0.3.x. `upgradeStock` of 0.3
still moves runs left in the room `tpl` into request rooms. See
[MODULE.md, Upgrading from 0.1.x](../../MODULE.md#upgrading-from-01x).

## Day to day

- **Queues:** the kernel's drone control panel shows the queue per filter. A growing queue of
  `@tpl:openOfficeRenderings` or `@tpl:openLatexRenderings` means the drone or its tool container
  is down.
- **Failed documents:** `@tpl:failedRenderings` lists them, for whoever reads `tpl:Rendering`
  there (a `tpl:steward` in its rooms); the text `tpl:renderingError` holds `<errorId>:
  <description>` and the hint. Each carries a task for the role `tpl:steward`. Template errors
  are for the template's author; tool errors (`office.tool_error`, `latex.tool_error`, timeouts)
  for the operator. The steward ends a failed document with `tpl:retry` or `tpl:discard`.
- **Size of results:** the module passes the drone's upload ticket on and never reads the file.
  The only bound on a result is the kernel's upload limit.
- **Measured:** a Typst invoice renders in about 20 ms in WebAssembly; a one-page DOCX through
  LibreOffice took about 1.8 s end to end through a drone. The first compilation of a worker takes
  seconds; the kernel caches the compiled code.

[tasks-upgrade]: https://github.com/i3cm-org/i3cm-tasks/blob/main/docs/operator/README.md#upgrading-to-070-alpha10-tasks-with-a-role-linked-into-a-series
