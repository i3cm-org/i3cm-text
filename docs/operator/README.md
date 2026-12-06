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
   Check that the module was packed against the `dms` types of the kernel you run; the module on
   `main` was tested with kernel `v0.11.1`.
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
  module has no lifecycle hooks today, so an upgrade does not touch tenant data.
- **Workers:** install the new package and restart. Open jobs are rendered by whichever version
  the drones run when they take them. A job records the tool version in `toolVersion` and in
  `tpl:Generated.engine`.
- **Templates and upgrades:** a job fails with `tpl.template_changed` if its template changed
  after the request; an upgrade of the module or a worker does not change templates.
- **Kernel 0.12:** the next milestone replaces `tpl` by the mandatory module `text`. How an
  instance with `tpl` active gets there is an **open question**; see
  [../next-milestone.md](../next-milestone.md). Do not plan a kernel upgrade of such an instance
  before that path is published.

## Day to day

- **Queues:** the kernel's drone control panel shows the queue per filter. A growing queue of
  `@tpl:openOfficeJobs` or `@tpl:openLatexJobs` means the drone or its tool container is down.
- **Failed jobs:** `@tpl:failedJobs` lists them; the text `tpl:error` of a job holds
  `<errorId>: <description>` and the hint. Template errors are for the template's author; tool
  errors (`office.tool_error`, `latex.tool_error`, timeouts) for the operator.
- **Measured:** a Typst invoice renders in about 20 ms in WebAssembly; a one-page DOCX through
  LibreOffice took about 1.8 s end to end through a drone. The first compilation of a worker takes
  seconds; the kernel caches the compiled code.
