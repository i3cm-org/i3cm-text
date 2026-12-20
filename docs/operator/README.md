# Operator guide

The operator installs the module `tpl` and its workers into an i3cm instance and runs the drones
and tool containers that render documents. Tenants activate and set up the module themselves; see
[../tenant-admin/README.md](../tenant-admin/README.md).

| Page | Content |
|---|---|
| this page | what to install, in which order, upgrades |
| [workers-and-drones.md](workers-and-drones.md) | the three workers, drones, the LibreOffice and LaTeX routes, limits, Factur-X validation |
| [security.md](security.md) | what the deployment must provide |

The kernel's own operator guide (in [i3cm-base](https://github.com/i3cm-org/i3cm-base), `docs/operator/`)
describes installing modules and workers, trusted signing keys and tool offers in general.

## What a working setup needs

| Part | Needed for | Without it |
|---|---|---|
| Module package `tpl` | every document | — |
| Worker package `templates` and a drone running it | Typst → PDF, DOCX → DOCX, ODT → ODT | those jobs stay `open` |
| Worker package `templates-office`, a drone running it, a LibreOffice tool container | DOCX or ODT → PDF (the default route) | those jobs stay `open` |
| Worker package `templates-latex`, a drone running it, a TeX Live tool container with an isolating runner | LaTeX → PDF | those jobs stay `open`; do not offer LaTeX without the isolating runner |

Tenants that use no Word or LibreOffice templates with PDF output need no LibreOffice; tenants
that use no LaTeX need no TeX Live. Install only what the tenants use.

## Install

1. **Build or obtain the packages.** The module package and the three worker packages, each
   signed by a key the instance trusts (development instances also take unsigned ones). How to
   build and pack: [../developer/building-and-testing.md](../developer/building-and-testing.md).
   Version 0.2.x needs kernel 0.12.4 or later and the module `dms` 0.5.1 or later; the
   release package on the tag `v0.2.3` is signed by the organisation's key (the tags `v0.2.0`
   and `v0.2.1` have no published package; install 0.2.3 rather than 0.2.2, see the changelog).
2. **Install the module** with the kernel's `module install`.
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

- **Module:** install the new package; tenants keep their templates, jobs and documents. The
  module has no lifecycle hooks, so nothing holds a new version back in a tenant.
- **From 0.1.x to 0.2.x:** before the upgrade, check each tenant for active templates that also
  carry a type of another module, or are hidden: the module's carrier cannot place them, and the
  kernel's rules run would fail with `placement.denied` and hold the module in that tenant. Retire,
  unhide or clean them up first. Upgrade the kernel to 0.12.4 or later (it no longer loads 0.1.9)
  and install 0.2.3. The kernel then runs the module's rules over the whole stock of each tenant;
  when you install on running servers, **until that run is through, the module's operations and
  writes of its types answer `module.upgrade_pending` (409) there, reads work.** **On kernel 0.12.5
  or later, accept `tpl:user` as `dropped`:** the kernel's `i3cm-server upgrade-012` lists
  `tpl:user` under `dropped` (reason `condition`) in every tenant where it is assigned (directly or
  through `tpl:author`), because its rows in 0.1.x carried conditions, and the tenant is in
  `attention` (`dropped:tpl:user`). That is expected and correct to accept: the room `tpl/active`
  and the request rooms replace the conditions, the assignments of `tpl:user` stay, and the module
  builds no replacement assignments. With every server stopped, run `i3cm-server upgrade-012
  --accept-dropped <tenant>` for each such tenant, where the kernel's operator guide places it in
  its order for the upgrade to 0.12 (after the start migration and the module sync, before the
  servers start again). Install 0.2.3 before that point: `--apply` refuses while an active module is
  not loaded (`upgrade.modules_not_ready`), and 0.1.9 does not load. In that order the rules run
  during `--apply`, and tenants do not answer `module.upgrade_pending` once the servers are up. It
  accepts every entry of the tenant, so read the entries of other modules first. Tenants are served
  without it, but `upgrade-012 --finish` waits for it. Then, with the servers running, in each
  tenant, an account with `tpl:admin` (or a tenant administrator) calls `POST
  /v1/modules/tpl/ops/upgradeStock` with `{}`, then with `{"next": …}` from each answer, **until an
  answer has no `more`**. It moves the jobs and runs of 0.1.x into the requesters' request rooms. If
  the last answer has `failed` above 0, clear the cause and run again with `{"retryFailed": true}`.
  A call that ends with the kernel's `module.timeout` wrote nothing: repeat it with the same `next`
  and a smaller `limit` (default 50). `tpl.upgrade_systemic` means the same error hit several
  objects: fix the cause, then run again without `next` and without `retryFailed`; marked objects
  are passed over, the rest is tried. Use `retryFailed` only to retry the marked objects. Details
  and the behaviour changes: [MODULE.md, Upgrading from 0.1.x](../../MODULE.md#upgrading-from-01x).
- **Workers:** install the new package and restart. Open jobs are rendered by whichever version
  the drones run when they take them. A job records the tool version in `toolVersion` and in
  `tpl:Generated.engine`.
- **Templates and upgrades:** a job fails with `tpl.template_changed` if its template changed
  after the request; an upgrade of the module or a worker does not change templates.
- **Module `text`:** the next milestone replaces `tpl` by the mandatory module `text`. How an
  instance with `tpl` active gets there is an **open question**; see
  [../next-milestone.md](../next-milestone.md). This does not hold a kernel upgrade back: `tpl`
  0.2.x runs on kernel 0.12.4 and later.

## Day to day

- **Queues:** the kernel's drone control panel shows the queue per filter. A growing queue of
  `@tpl:openOfficeJobs` or `@tpl:openLatexJobs` means the drone or its tool container is down.
- **Failed jobs:** `@tpl:failedJobs` lists them; the text `tpl:error` of a job holds
  `<errorId>: <description>` and the hint. Template errors are for the template's author; tool
  errors (`office.tool_error`, `latex.tool_error`, timeouts) for the operator.
- **Measured:** a Typst invoice renders in about 20 ms in WebAssembly; a one-page DOCX through
  LibreOffice took about 1.8 s end to end through a drone. The first compilation of a worker takes
  seconds; the kernel caches the compiled code.
