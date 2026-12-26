# Architecture

This page explains how the parts of this repository fit together: the library, the module `tpl`,
the three workers and the drones that run them, and where data and trust cross a boundary. The
details are in the developer, operator and tenant administrator guides; the reasons are in the
[decision records](decisions/README.md).

```mermaid
flowchart TB
  subgraph Tenant["i3cm kernel (one tenant)"]
    Caller["Person, agent or module<br/>tpl:request / tpl:startRun"]
    Author["Author<br/>draft, tpl:publish"]
    Ops["Module tpl<br/>operations component (ops/)<br/>WebAssembly in the kernel"]
    Objects[("tpl:Template (series)<br/>tpl:Edition (frozen) + tpl:Asset<br/>tpl:Run, tpl:Config")]
    Waiting[("dms:Document without content<br/>+ tpl:Rendering (edition, data)")]
    Doc[("dms:Document with content<br/>+ tpl:Generated")]
    Fail["Kernel: attempts, waiting time,<br/>tpl:RenderingFailure, failure list"]
  end
  subgraph Drone["Renderer drone (profile tpl:renderer)"]
    W1["worker templates<br/>Typst, DOCX, ODT, Factur-X<br/>no tools"]
    W2["worker templates-office<br/>DOCX/ODT filled, then PDF"]
    W3["worker templates-latex<br/>LaTeX filled, then PDF"]
  end
  OpDrone["Operations drone templates-run<br/>(profile tpl:producer)"]
  LO["Tool container<br/>LibreOffice (soffice)"]
  TeX["Tool container<br/>TeX Live (pdflatex)<br/>isolating runner"]
  Author --> Ops
  Caller --> Ops
  Ops --> Objects
  Caller -->|"request: caller's order"| Waiting
  OpDrone -->|"tpl:stepRun: carrier creates documents"| Ops
  Drone -->|"lock document, tpl:renderInput"| Ops
  Drone -->|"upload, tpl:store"| Ops
  Drone -->|"failed attempt: fail"| Fail
  Waiting -->|"store: content set,<br/>tpl:Rendering taken off"| Doc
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
A template error therefore ends the task before a tool sees a byte. Why the work is split this
way: [0008](decisions/0008-one-tool-free-worker-component.md).

## The module `tpl`

The module brings templates into an i3cm tenant. It consists of:

- **Types and profiles** (`i3cm/`, TypeScript compiled by the kernel's `typecat`): the series
  `tpl:Template` with its editions `tpl:Edition` and their assets `tpl:Asset`, `tpl:Retired`; the
  part type `tpl:Rendering` on a waiting document and `tpl:Generated` on a made one; the run
  `tpl:Run` with `tpl:RunPending`, `tpl:RunMissing`, `tpl:RunReport`, `tpl:RunCancel`; the marker
  types `tpl:Attempt` and `tpl:Resolve`; `tpl:Config` and `tpl:UpgradeFailure` (and `tpl:Job` and
  `tpl:Settings` of 0.2, kept for the stock); the rooms `tpl` and `tpl/requests`; the profiles
  `user`, `issuer`, `generatedReader`, `runner`, `producer`, `requester`, `author`, `admin`,
  `steward`, `renderer` and `keeper`, all without conditions; the carrier `system`; the hooks; the
  named filters; three aspects ([0021](decisions/0021-rights-through-rooms-without-conditions.md),
  [0033](decisions/0033-a-template-is-a-series-with-frozen-editions.md)). See
  [developer/types.md](developer/types.md).
- **The operations component** (`ops/`): the crate `tpl-logic` holds the logic against a small
  `Host` trait, the crate `tpl-ops` connects it to the kernel's module interface. The component
  runs inside the kernel as WebAssembly, in the order of the call. See
  [developer/operations.md](developer/operations.md).

The module requires the kernel's `base` and the mandatory modules `dms` and `tasks`. It is not
mandatory itself: a tenant administrator activates it.

### Series and editions

A template is a **series** (`tpl:Template`): what it is for and which edition is in force. An
**edition** (`tpl:Edition`) holds the template file, the technique, the data rule and the title
pattern, with its assets as parts. An author writes a draft with their own rights; **only the
module's carrier freezes**, in `tpl:publish`: it holds the series, numbers the draft, freezes it and
makes it `current`, in one order. A published edition never changes. A proof (`tpl:proof`) is a
frozen copy of the draft from which one document is made
([0033](decisions/0033-a-template-is-a-series-with-frozen-editions.md)).

### How a document is made

1. A caller asks for a document with `tpl:request`. The operation checks the series and the
   caller's rights and reads the data **in the caller's identity**, by the data rule of the edition
   in force (or takes the data the caller gives). **The caller's own order** creates the
   `dms:Document` at once, in the room where it goes, without content, with `tpl:Rendering`: the
   series, **the edition in force**, the requester, the worker and the data; a module that asks
   can add its mark ([0031](decisions/0031-documents-created-with-the-callers-rights.md),
   [0034](decisions/0034-the-requester-names-the-edition.md)).
2. A drone that runs that worker locks by its work filter (`@tpl:toRender`,
   `@tpl:toRenderOffice`, `@tpl:toRenderLatex`), asks `tpl:renderInput` for the task and the inputs
   of that edition, and runs the worker.
3. The drone uploads the file and calls `tpl:store`. In one order of the carrier the operation sets
   the file as the content, takes `tpl:Rendering` off and attaches `tpl:Generated` (edition, data
   hash, engine, tool version, `generatedAt`). Module code never reads the file.
4. A failed attempt goes to the kernel. **The kernel counts**, waits between attempts and, at the
   third or a final failure, attaches `tpl:RenderingFailure`; the module's hook attaches a task for
   `tpl:steward`. The failure is resolved in the kernel's failure list
   ([0035](decisions/0035-failures-counted-by-the-kernel.md)).

There is no queue beside the documents: what is still to be made is a document that carries
`tpl:Rendering`, and what was made is one that carries `tpl:Generated`
([0023](decisions/0023-part-type-on-the-document-instead-of-a-job-queue.md)). A limit of the
processing (data over 4 MiB, more than 100 objects at a followed reference end) does not refuse
the request: the document gets `rejectedWith`, and the module reports it as failed within a minute
(schedule `failRejected`, [0039](decisions/0039-the-module-reports-the-failures-it-knows.md)).
Callers ask how far a document or a run is with `tpl:state` and `tpl:runState`; they do not read
`tpl:Rendering`.

**Batch runs.** `tpl:startRun` selects the objects in the caller's identity and has the carrier
write a `tpl:Run` in the target room, with `tpl:RunPending`. The operations drone `templates-run`
calls `tpl:stepRun`, which checks the objects and then creates the documents portion by portion
as the carrier, each step in one order
([0036](decisions/0036-batch-runs-created-by-the-carrier.md)).

**Hooks** hold writes made past the operations to the same rules: `before` hooks refuse what must
never happen (`guardMarker`, `guardRendering`, `guardRunWrite`, `guardRunDelete`,
`guardRunCancel`, `guardRenderingFields`, `guardEditionDelete`, `guardTemplateDelete`);
`transaction` hooks check the end state of every order (`checkRendering`, `checkEdition`,
`checkTemplate`, `checkRun`); `after` hooks follow the kernel's failure types (`onFailure`,
`onResolve`).

**Who writes.** The caller creates the document it asks for (`create` on `dms:Document` from
`dms`, on `tpl:Rendering` from `tpl:issuer`); an author writes series and drafts. The carrier
`tpl:system` publishes, makes proofs, writes runs and their documents, sets the content, ends
documents and runs, writes the tasks and brings the stock over. The kernel counts failures and
attaches and takes off the failure types. The drones write nothing: they hold no write right, lock
their work by filter through a marker type (`tpl:Attempt`, `tpl:RunAttempt`) and report failed
attempts to the kernel's `fail` under that lock
([0038](decisions/0038-drones-lock-and-report-without-write.md)).

The module itself never renders ([0013](decisions/0013-module-does-not-render.md)). A document
has content only after a drone has done its work; an instance without the drone for a worker
keeps those documents waiting.

## Drones

Drones are programs that work for a tenant under their own drone account. They come from their
own project and are configured in the kernel's control panel (see the kernel's tenant
administrator guide, *Drone accounts*). For this module a drone needs:

- for rendering, the profile `tpl:renderer`, which lets it read the part `tpl:Rendering` of a
  document (not the document itself), series, editions and assets, and lock documents waiting for
  their rendering (through the right to create `tpl:Attempt`, which it never uses to attach
  anything; [0025](decisions/0025-marker-types-for-locking-and-resolving.md));
- the filter of the worker it runs, and that worker's signed package, fetched from the kernel;
- for `templates-office` and `templates-latex`, a runner in a tool container with LibreOffice or
  TeX Live;
- for batch runs, an operations drone `templates-run` with the profile `tpl:producer` and read
  rights on the selected objects.

The drone loop, its retries and the rule which errors count as failures of a document are in
[developer/interfaces.md](developer/interfaces.md#the-contract-for-drones).

## Data and trust boundaries

| Boundary | What crosses | What holds it |
|---|---|---|
| Caller → module | series id, object ids, parameters, given data, the mark of a requesting module | every check runs in the caller's identity first: read the series and its edition in force, read every object, create a `dms:Document` with `tpl:Rendering` in the target room (`tpl:issuer`); `request` writes in the caller's own order, so the kernel checks every link and the mark against the caller |
| Module past `request` → rendering | `tpl:Rendering` attached in an order of its own | `guardRendering` and `checkRendering` check the write right on the document, content, series, the edition in force, worker, requester and data size |
| Author → edition | a draft, published by the carrier | only the carrier freezes (`checkEdition`); a published edition never changes, so a waiting document is made from what was in force at the request |
| Objects → data of the document | the data, kept as a text of `tpl:Rendering` on the document | read with the caller's rights at the request; what the caller cannot read is not in the data ([0011](decisions/0011-data-read-at-request.md)). Data the caller gives (`data`) are its own; the edition's data rule does not apply to them |
| Module → its carrier | the document, its parts and its links to the objects | the carrier `tpl:system` reads every type, but only inside the module's operations and only after the caller's checks ([0002](decisions/0002-carrier-reads-every-type.md)) |
| Template author → data operations | the name of an operation that computes data | only operations on the tenant's allow-list (`tpl:Config`) run, with the requester's rights ([0012](decisions/0012-data-operations-allow-list.md)) |
| Document → drone | task, data, edition and asset contents, checksums | the drone reads only through `tpl:renderer`: the part `tpl:Rendering`, editions and assets; the edition is frozen and read by its id ([0034](decisions/0034-the-requester-names-the-edition.md)); the drone's `write` serves only the kernel's `fail` |
| Failed document → people | the data and the failure's message | only `tpl:steward` (in the rooms it is assigned at) and `tpl:admin` read them; the task's subject names the series and the error id, never the title or the worker's description ([0024](decisions/0024-tasks-only-for-final-failures.md)) |
| Tenant template → engine | Typst source, DOCX/ODT archives, LaTeX source, assets | templates, data and assets are untrusted; each engine enforces its own sandbox (no packages or plugins in Typst, archive allow-lists in DOCX/ODT, escaping everywhere) |
| Component → tool container | a filled document, picture and font files | fixed command lines with no value from template or data; the container must have no network and only its working directory writable |
| LaTeX template → tool container | a program that TeX runs | TeX does not limit reading: a runner that isolates each task is required in production ([0001](decisions/0001-latex-only-with-isolating-runner.md)) |
| Result → tenant | the generated file | treated as tenant content; the document lies in the room of the first object from the request on, where everyone who reads that room sees it ([0009](decisions/0009-document-in-room-of-source.md)) |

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
| Operations crates `tpl-logic`, `tpl-ops` | 0.5.0-alpha.3, the version of the module package |
| Worker interface | `i3cm:worker@0.1.0` |
| Kernel the module is built against | commit `698b4bc` (before 0.13.0-beta.1), with `blockers` and `clone` (`minKernel` still 0.13.0-alpha.3, to move to 0.13.0-beta.1 before the release; `kernelFeatures` `failures`, `module-transactions`, `blockers`, `clone`) |
| Modules the package is built against | `dms` 0.6.0-alpha.2, `tasks` 0.7.0-alpha.11 |

## What comes next

What comes next is **planned, not built**; see [next-milestone.md](next-milestone.md).
