# Architecture

This page explains how the parts of this repository fit together: the library, the module `tpl`,
the three workers and the drones that run them, and where data and trust cross a boundary. The
details are in the developer, operator and tenant administrator guides; the reasons are in the
[decision records](decisions/README.md).

```mermaid
flowchart TB
  subgraph Tenant["i3cm kernel (one tenant)"]
    Caller["Person, agent or module<br/>tpl:request / tpl:startRun"]
    Ops["Module tpl<br/>operations component (ops/)<br/>WebAssembly in the kernel"]
    Objects[("Objects<br/>tpl:Template, tpl:Asset,<br/>tpl:Job, tpl:Run, tpl:Settings")]
    Doc[("dms:Document<br/>+ tpl:Generated")]
  end
  subgraph Drone["Drone (own account, profile tpl:renderer)"]
    W1["worker templates<br/>Typst, DOCX, ODT, Factur-X<br/>no tools"]
    W2["worker templates-office<br/>DOCX/ODT filled, then PDF"]
    W3["worker templates-latex<br/>LaTeX filled, then PDF"]
  end
  LO["Tool container<br/>LibreOffice (soffice)"]
  TeX["Tool container<br/>TeX Live (pdflatex)<br/>isolating runner"]
  Caller --> Ops
  Ops --> Objects
  Drone -->|"lock job, tpl:jobInput"| Ops
  Drone -->|"upload, tpl:store / tpl:fail"| Ops
  Ops --> Doc
  W2 -->|run-tool| LO
  W3 -->|run-tool| TeX
```

## The library

The crate at the root of the repository (`src/`) fills a template with JSON data and returns a
document. It has four engines and one data model:

| Engine | Template | Result |
|---|---|---|
| Typst | Typst source | PDF, optionally PDF/A or PDF/UA, optionally with an embedded Factur-X e-invoice |
| DOCX | Word document with Jinja-style tags in its text | DOCX; PDF with the optional feature `docx-pdf` |
| ODT | OpenDocument text with the same tags | ODT |
| LaTeX | LaTeX source with `\VAR{…}` and `\BLOCK{…}` tags | LaTeX source (the worker typesets it) |

What all engines share:

- **One set of inputs:** the template, the data as a JSON value, a map of assets (pictures,
  fonts, includes) by name, and options (locale, document date, PDF standard, e-invoice profile,
  limits).
- **One set of formatting rules:** numbers, money and dates by the same locale table, in the Rust
  filters and in the Typst helper module alike.
- **No environment:** the engines run in-process and never touch the file system, the network or
  a clock. The same input always gives the same output bytes ([0014](decisions/0014-deterministic-engines.md)).
- **Errors as values:** `{id, description, hint}`, with a stable id and the next step in `hint`.

The DOCX and ODT engines are one engine with two dialects; the LaTeX engine uses the same tag
language with another spelling. The tag languages are in
[developer/template-language.md](developer/template-language.md).

## The three workers

A worker is a WebAssembly component of the kernel's world `i3cm:worker@0.1.0`. It never sees the
database, the network or the file system; it reads inputs and writes outputs through its host,
and may ask the host to run a tool. The repository has three, one per kind of work:

| Worker | Directory | Does | Tools |
|---|---|---|---|
| `templates` | `worker/` | Typst → PDF (with Factur-X), DOCX → DOCX, ODT → ODT; DOCX → PDF only in a build with `docx-pdf` | none |
| `templates-office` | `worker-office/` | fills DOCX or ODT, then has LibreOffice convert it to PDF | `soffice` |
| `templates-latex` | `worker-latex/` | fills LaTeX, then has pdfLaTeX typeset it in two passes | `pdflatex` |

The filling always happens inside the component, with the library. Only the conversion to PDF
by LibreOffice or pdfLaTeX runs outside, in a tool container the drone reaches through a runner.
A template error therefore ends the job before a tool sees a byte. Why the work is split this
way: [0008](decisions/0008-one-tool-free-worker-component.md).

## The module `tpl`

The module brings templates into an i3cm tenant. It consists of:

- **Types and profiles** (`i3cm/`, TypeScript compiled by the kernel's `typecat`): the types
  `tpl:Template`, `tpl:Asset`, `tpl:Job`, `tpl:Attempt`, `tpl:Run`, `tpl:Settings`,
  `tpl:Generated` and `tpl:UpgradeFailure`; the rooms `tpl`, `tpl/active` and `tpl/requests`; the placement rule
  `activeTemplate`; the profiles `user`, `requester`, `author`, `admin`, `renderer` and
  `keeper`, all without conditions; the carrier `system`; the hook `guardJobDelete`; the operation
  `upgradeStock` for the stock of earlier versions; five named filters; three aspects
  ([0021](decisions/0021-rights-through-rooms-without-conditions.md),
  [0022](decisions/0022-the-stock-moves-by-an-operation.md)). See
  [developer/types.md](developer/types.md).
- **The operations component** (`ops/`): the crate `tpl-logic` holds the logic against a small
  `Host` trait, the crate `tpl-ops` connects it to the kernel's module interface. The component
  runs inside the kernel as WebAssembly, in the order of the call. See
  [developer/operations.md](developer/operations.md).

The module requires the kernel's `base` and the mandatory module `dms`. It is not mandatory
itself: a tenant administrator activates it.

### How a document is made

1. An author saves a template as a `tpl:Template` (the template file is its content) and its
   files as `tpl:Asset` objects.
2. A caller asks for a document with `tpl:request`, or for many with `tpl:startRun`. The
   operation checks the template and the caller's rights, reads the data **in the caller's
   identity**, and opens a `tpl:Job` holding the data, a hash of the template's state and the
   worker that will render it.
3. A drone that runs that worker lists its work filter (`@tpl:openJobs`,
   `@tpl:openOfficeJobs`, `@tpl:openLatexJobs`), locks a job, asks `tpl:jobInput` for the task
   and the inputs, and runs the worker.
4. The drone uploads the file and calls `tpl:store`, which files it as a `dms:Document` that
   concerns the job's objects, attaches `tpl:Generated` (template hash, data hash, engine and
   tool version) and closes the job. A worker error goes to `tpl:fail`.

The module itself never renders ([0013](decisions/0013-module-does-not-render.md)). A document
exists only after a drone has done its work; an instance without the drone for a worker keeps
those jobs open.

## Drones

Drones are programs that work for a tenant under their own drone account. They come from their
own project and are configured in the kernel's control panel (see the kernel's tenant
administrator guide, *Drone accounts*). For this module a drone needs:

- the profile `tpl:renderer`, which lets it read jobs, templates and assets and lock open jobs
  (through the right to create `tpl:Attempt`, which it never uses to attach anything);
- the filter of the worker it runs, and that worker's signed package, fetched from the kernel;
- for `templates-office` and `templates-latex`, a runner in a tool container with LibreOffice or
  TeX Live.

The drone loop, its retries and the rule which errors count as failures of a job are in
[developer/interfaces.md](developer/interfaces.md#the-drone-job-contract).

## Data and trust boundaries

| Boundary | What crosses | What holds it |
|---|---|---|
| Caller → module | template id, object ids, parameters | every check runs in the caller's identity first: read the template, read every object, create a `dms:Document` in the target room |
| Objects → job data | the data of the document | read with the caller's rights at the request; what the caller cannot read is not in the data ([0011](decisions/0011-data-read-at-request.md)) |
| Module → its carrier | links of the job and the document to the objects | the carrier `tpl:system` reads every type, but only inside the module's operations and only after the caller's checks ([0002](decisions/0002-carrier-reads-every-type.md)) |
| Template author → data operations | the name of an operation that computes data | only operations on the tenant's allow-list (`tpl:Settings`) run, with the requester's rights ([0012](decisions/0012-data-operations-allow-list.md)) |
| Job → drone | task, data, template and asset contents, checksums | the drone reads only through `tpl:renderer`; the template hash is checked at `jobInput` and `store` ([0010](decisions/0010-template-hash.md)) |
| Tenant template → engine | Typst source, DOCX/ODT archives, LaTeX source, assets | templates, data and assets are untrusted; each engine enforces its own sandbox (no packages or plugins in Typst, archive allow-lists in DOCX/ODT, escaping everywhere) |
| Component → tool container | a filled document, picture and font files | fixed command lines with no value from template or data; the container must have no network and only its working directory writable |
| LaTeX template → tool container | a program that TeX runs | TeX does not limit reading: a runner that isolates each task is required in production ([0001](decisions/0001-latex-only-with-isolating-runner.md)) |
| Result → tenant | the generated file | treated as tenant content; filed in the room of the first object, where everyone who reads that room sees it ([0009](decisions/0009-document-in-room-of-source.md)) |

The threat model is stated once, in [SECURITY.md](../SECURITY.md#threat-model): templates, data
and assets are untrusted; the caller who sets options and limits is trusted. What the
deployment must add is listed in [operator/security.md](operator/security.md).

## Versions

| Part | Version on `main` |
|---|---|
| Library `i3cm-templates` | 0.1.0, Typst pinned to exactly 0.15.1 |
| Worker `templates` | 0.1.2 |
| Worker `templates-office` | 0.1.1 |
| Worker `templates-latex` | 0.1.2 |
| Operations crates `tpl-logic`, `tpl-ops` | 0.2.0, the version of the module package |
| Module interface | `i3cm:module@0.11.0` |
| Worker interface | `i3cm:worker@0.1.0` |
| Kernel the module is built against | `v0.12.4` (`minKernel` 0.12.4) |

## What comes next

The next milestone turns `tpl` into the mandatory module `text` for kernel 0.12. It is
**planned, not built**; see [next-milestone.md](next-milestone.md).
