# Operator guide

The operator installs the module `tpl` and its workers into an i3cm instance and runs the drones
and tool containers that render documents. Tenants activate and set up the module themselves; see
[../tenant-admin/README.md](../tenant-admin/README.md).

| Page | Content |
|---|---|
| this page | what to install, in which order, upgrades |
| [workers-and-drones.md](workers-and-drones.md) | the three workers, the renderer drones and the operations drone and their configuration, the LibreOffice and LaTeX routes, limits, Factur-X validation |
| [security.md](security.md) | what the deployment must provide |

The kernel's own operator guide (in [i3cm-base](https://github.com/i3cm-org/i3cm-base), `docs/operator/`)
describes installing modules and workers, trusted signing keys and tool offers in general.

## What a working setup needs

| Part | Needed for | Without it |
|---|---|---|
| Module package `tpl`, with the modules `dms` and `tasks` | every document | — |
| An operations drone `templates-run` | batch runs (`tpl:startRun`) | runs stay in the stage `checking`; single documents are not affected |
| Worker package `templates` and a drone running it | Typst → PDF, DOCX → DOCX, ODT → ODT | those documents stay without content, waiting |
| Worker package `templates-office`, a drone running it, a LibreOffice tool container | DOCX or ODT → PDF (the default route) | those documents stay without content, waiting |
| Worker package `templates-latex`, a drone running it, a TeX Live tool container with an isolating runner | LaTeX → PDF | those documents stay without content, waiting; do not offer LaTeX without the isolating runner |

Tenants that use no Word or LibreOffice templates with PDF output need no LibreOffice; tenants
that use no LaTeX need no TeX Live. Install only what the tenants use.

## Install

1. **Build or obtain the packages.** The module package and the three worker packages, each
   signed by a key the instance trusts (development instances also take unsigned ones). How to
   build and pack: [../developer/building-and-testing.md](../developer/building-and-testing.md).
   Version 0.5.0-beta.5 needs kernel 0.13.0-beta.5 or later (kernel features `failures`,
   `module-transactions`, `blockers`, `clone` and `query-room`; a kernel without them refuses the package) and the modules `dms`
   0.7.0-alpha.15 or later and `tasks` 0.8.0-alpha.3 or later (the versions it is built against).
   The three worker packages are unchanged.
2. **Install the module** with the kernel's `module install`. From 0.3.0-alpha.2 the package
   carries browser code (`ui/tpl/`) and page templates; the server serves them to the frame, and
   it reads the template files once after a start, so pages count after the next start.
3. **Install the workers** with the kernel's `worker install` and restart the server; workers load
   at start. `GET /v1/workers` lists them; `templates` is previewable, the other two declare tools
   and are not.
4. **Provide the tool containers** for LibreOffice and TeX Live and the runner in each; see
   [workers-and-drones.md](workers-and-drones.md).
5. **Start the drones** for each worker that tenants need, with the configuration in
   [workers-and-drones.md](workers-and-drones.md#drones). Each renderer works under a drone account
   with the profile `tpl:renderer`; the operations drone `templates-run` under one with
   `tpl:producer`. A tenant administrator creates the accounts.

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
- **Templates and upgrades:** a document is made from the edition it names, which is frozen; an
  upgrade of the module or a worker does not change editions.
- **What comes next** is described in [../next-milestone.md](../next-milestone.md). The next
  pre-release of this version is planned to need a kernel with local names per call, so that two
  equal calls in one operation work.

### From 0.5.0-beta.4 to 0.5.0-beta.5

Install the package and restart the server; the kernel stays (0.13.0-beta.5 or later). The module
sync gives the carrier `tpl:system` the right `grant` on `base:Assignment` at `tpl` (it had it at
`tpl/requests`). In each tenant where the last answer of `upgradeStock` named `activeRoom` as
`kept`, a `tpl:admin` (or a tenant administrator) runs `upgradeStock` again (`{}`, then with each
`next`): it moves the assignments of `tpl:user` at `tpl/active` to `tpl`, ends those of other
modules' profiles there where the carrier holds every right of the profile (others are marked and
stay), and deletes the room once it is empty (see the table below). A `next` kept from a run of
0.5.0-beta.4 goes on as well: the step `activeRoom` then does the moves. Where the room is gone, the
run writes nothing. A room named `active` below `tpl` that an account made is the tenant's own and
is not touched (`activeRoom.unconfirmed`). Before, read the residual risks in
[SECURITY.md](../../SECURITY.md#residual-risks-of-the-rights): `tpl:user` at `tpl` reads every
series in `tpl` and below.

### From 0.5.0-beta.1, 0.5.0-beta.2 or 0.5.0-beta.3 to 0.5.0-beta.4

**Upgrade the kernel first** to 0.13.0-beta.5 or later, following the kernel's upgrade order (both
images of that tag) and reading its upgrade notes; a kernel before refuses the package. Then
install the package and restart the server; the drones and the stock stay as they are, and
`upgradeStock` has nothing to do. The version changes nothing but the kernel it needs: from kernel
0.13.0-beta.5 on, a series, an edition or a run that hangs at a whole over another module's part
reference (or the kernel's folder references) runs the module's delete guards when that whole is
deleted.

### From 0.5.0-beta.1 or 0.5.0-beta.2 to 0.5.0-beta.3

Install the package and restart the server; the drones and the stock stay as they are, and
`upgradeStock` has nothing to do. The version runs on kernel 0.13.0-beta.1 and on later kernels.

### From 0.4.x to 0.5.0-beta.5

In 0.5 a template is a series of frozen editions, the kernel counts failed attempts, and batch runs
are made by an operations drone. **The drones change with the module**, and **nobody can ask for a
document until `upgradeStock` has run** in the tenant. The order:

1. **Before the update:** have running batch runs of 0.4 finished (`startRun` with `run` and
   `after` until no `next` comes); a run of 0.4 cannot be continued in 0.5. Then **stop the
   drones**.
2. **Upgrade the kernel** to 0.13.0-beta.5 or later, following the kernel's upgrade order (both
   images of that tag) and reading its upgrade notes, **install** `tpl` 0.5.0-beta.5 and
   restart the server. Coming from an instance with an earlier `tpl` 0.5 pre-release on kernel
   0.13.0-alpha.1: run the kernel's `module check` on the kept packages first; this package needs
   the new kernel.
3. **In each tenant, at once,** an account with `tpl:admin` (or a tenant administrator) calls
   `POST /v1/modules/tpl/ops/upgradeStock` with `{}`, then with `{"next": …}` from each answer,
   **until an answer has no `more`**. Only a person's account may call it: an agent account gets
   `operation.human_only` (409). Until then `request` and `startRun` answer
   `tpl.not_converted`; waiting documents stay. A `next` kept from 0.4 is refused: start without it.
   An `upgradeStock` started under a 0.5 pre-release before 0.5.0-beta.1 and resumed after the
   update may answer `query.bad_after` on its stored cursor: start it again with `{}`; what it
   brought over stays. One started under 0.5.0-beta.1 goes on with its `next`.
   A dry run first (`{"dryRun": true}`) names the series that would fail and counts what the steps
   over `tpl/active` would do with its assignments (`wouldEnd` and `wouldRemove` are upper bounds:
   the kernel's refusals are not foreseen); do not run it beside a real run: there is one transaction of `upgradeStock` per tenant, and a dry run rolls back the
   one of a real run, which then begins that series again.
4. **Read the last answer** (table below).
5. **Start the renderers with the configuration of 0.5** (filters `@tpl:toRender…`, failed attempts
   to the kernel's `fail`; see [workers-and-drones.md](workers-and-drones.md#drones)). The
   assignment of `tpl:renderer` stays; the profile brings its new rights along. A renderer still
   configured for 0.4 calls `tpl:fail`, which is gone.
6. **Set up the operations drone** `templates-run` under a drone account with `tpl:producer` and
   read rights in the rooms where the selected objects lie, if tenants use batch runs.

| In the last answer | Meaning | What to do |
|---|---|---|
| `failed`, `failedIds` | objects passed over, each marked with a task for `tpl:admin` | clear the cause, then run with `{"retryFailed": true}` |
| `templates.left`, `templates.marked`, `templates.duplicatePurpose` | templates not yet brought over, marked (duplicate asset names, a taken purpose), series sharing a purpose in a room | fix and run again |
| `documents.left`, `documents.rejected` | documents not yet brought over; waiting documents rejected (template changed, template was a draft) | the stewards retry them with the edition in force, or discard them; once reported as failed, `tpl:admin` retries them in the kernel's failure list |
| `runs.closed`, `runs.ids` | the count of runs of 0.4 that were not through, closed, and their ids | have them started again |
| `activeRoom` | `removed`, or `kept` with the room's id, the assignments still at it (`assignments`) and their profiles (`profiles`); `unconfirmed` names a room `active` of the tenant's, left alone. The calls of the steps `activeAssignments` and `activeRoom` name what they did: `moved` (`tpl:user` moved from `tpl/active` to `tpl`, same holder and mask), `ended` and `endedProfiles` (other modules' profiles ended there), `left` and `leftProfiles` (other profiles of `tpl`, such as `tpl:author`, left in place), `refused` (copies of invited agents, rule-made ones, refusals of the kernel such as a profile the carrier may not end; marked ones again as `marked`) | `tpl:user` needs nothing. Assign `tpl:author` (and other `tpl` profiles named in `profiles`) again at `tpl` or below and end the old ones by hand; a later version moves them. End the other modules' profiles that stay by hand. An invited agent's copy of `tpl:user` there acts nowhere once the series are out: the person or a tenant administrator assigns `tpl:user` to the agent at `tpl` and ends the copy. Clear the causes of marked ones, run again (with `retryFailed` for marked ones) |
| `stock` | `"converted"` once nothing is left | — |

**The report counts the whole stock** in sections, over as many calls as it needs; expect many
calls of `upgradeStock` for a large stock. Details:
[MODULE.md, Upgrading from 0.4](../../MODULE.md#upgrading-from-04).

### From earlier versions

Upgrade to 0.4.0-alpha.1 first, as that version's documentation describes (from 0.2.x and 0.1.x
through 0.3.x), then to 0.5. `upgradeStock` of 0.5 still has the steps of 0.2 and 0.3 (`config`,
`runs`, `jobs`, `requestRooms`, `marks`).

## Day to day

- **Queues:** the kernel's drone control panel shows the queue per filter. A growing queue of
  `@tpl:toRenderOffice` or `@tpl:toRenderLatex` means the drone or its tool container is down; a
  growing `@tpl:runPending` means the operations drone is down.
- **Failed documents and runs:** the kernel's failure list (failure contexts `tpl:render` and
  `tpl:run`) shows them to `tpl:admin`, with the message `<errorId>: <description>`; each carries a
  task. Template errors are for the template's author; tool errors (`office.tool_error`,
  `latex.tool_error`, timeouts) for the operator. Between two attempts the kernel waits.
- **Size of results:** the module passes the drone's upload ticket on and never reads the file.
  The only bound on a result is the kernel's upload limit.
- **Measured:** a Typst invoice renders in about 20 ms in WebAssembly; a one-page DOCX through
  LibreOffice took about 1.8 s end to end through a drone. The first compilation of a worker takes
  seconds; the kernel caches the compiled code.

[tasks-upgrade]: https://github.com/i3cm-org/i3cm-tasks/blob/main/docs/operator/README.md#upgrading-to-070-alpha10-tasks-with-a-role-linked-into-a-series
