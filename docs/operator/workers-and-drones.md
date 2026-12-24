# Workers, drones and tools

## Drones

A drone is a program that works for one tenant under a drone account. The module needs two kinds.
The names below are complete for this version; the former filter names are dropped in a later
pre-release.

### Renderers

One configuration per worker, under a drone account with the profile `tpl:renderer` (created by
the tenant administrator, see [../tenant-admin/README.md](../tenant-admin/README.md#drone-accounts)):

| Worker | Filter to wake and lock | Tool |
|---|---|---|
| `templates` | `@tpl:toRender` | none |
| `templates-office` | `@tpl:toRenderOffice` | `soffice` → LibreOffice container |
| `templates-latex` | `@tpl:toRenderLatex` | `pdflatex` → TeX Live container |

The former names `@tpl:openRenderings`, `@tpl:openOfficeRenderings` and `@tpl:openLatexRenderings`
are gone: switch drone configurations that still name them before the update, or they find no
work. The filters leave out documents the module rejected (`rejectedWith`); the module reports
those itself, every minute (schedule `failRejected`).

- Type of the filters and processing type: `tpl:Rendering`. The kernel's lock leaves out documents
  with an open failure or in their waiting time; the drone filters nothing for it.
- Input: `tpl:renderInput {id}`. Result (done operation): `tpl:store`, with an `Idempotency-Key`.
- **Failed attempt:** not `tpl:fail` (gone; the kernel answers `module.unknown_operation`), but the
  kernel's `POST /v1/objects/{id}/fail` with `{"type": "tpl:Rendering", "message", "final", "tool",
  "toolVersion", "log"}`, after rolling back the drone's own work. `message` is
  `<errorId>: <description>`, at most 1 000 characters, nothing of the document's content; for an
  error of `renderInput` its id and description unchanged (the module keeps them under 900
  characters), for an error of the worker the worker's id and text. `tool` is the worker's name.
- `final`: `params.final` of an error of `renderInput`. **Final ids** (for a drone that does not
  read `params.final`, the list of failed ids): `tpl.rejected` (only for a document locked before
  the update, until `0.5.0-beta.1`), `tpl.broken_rendering`,
  `tpl.template_changed`, `tpl.no_current`, `tpl.data_too_large`, `tpl.no_data`. Not final:
  `tpl.not_converted` and every other refusal. Errors of the worker are classified by the drone as
  before.
- The kernel attaches `tpl:RenderingFailure` (failure context `tpl:render`) at the third attempt
  or a final one. The drone never reads or writes it.
- Dropped without a report: `tpl.not_found`, `tpl.rendering_closed`, `tpl.document_frozen`.
  `tpl.not_a_renderer` is a configuration error. `ticket.invalid`: upload again and call `store`
  with a new key. Other kernel errors (`lock.held`, `order.retry`, `version.changed`, 5xx): release
  the lock and try later.
- For the two tool workers, the mapping of the tool name to a runner in the tool's container. The
  drone replaces the placeholder `{cwd}` in arguments and environment with the absolute working
  directory of the tool run.

### The operations drone `templates-run`

| | |
|---|---|
| Filter to wake and lock | `@tpl:runPending` (type and processing type `tpl:RunPending`) |
| Step | `tpl:stepRun {id, tx?, portion}` → `{more, tx, progress}` |
| Clean-up | `tpl:failRun {id, tx?, kind, error}` → `{}` |
| Done | no done operation: `stepRun` answers `{"more": false}` |
| The kernel's `fail` | `"type": "tpl:RunPending"`; failure type `tpl:RunPendingFailure`, context `tpl:run`, 3 attempts |
| Profile | `tpl:producer`; read rights on the selected objects from the tenant |

- `tx` is always empty; the drone's key is `op:<id>:<lock>:<portion>`. `stepRun` does not read
  `portion` and never answers `repeated`: every call does the next portion from the stored state.
- **An error that ends the run for good is reported by `stepRun` itself:** it reports the failed
  attempt to the kernel's `fail` with `final`, under the drone's lock, and answers
  `{"more": false}`. The drone then calls neither `failRun` nor `fail`.
- Only when that report fails does the error come to the drone: an error of `stepRun` with
  `params.final: true` → `failRun` with `kind: "failed"`, then `fail` with `final` (under the same
  lock not counted twice: `"counted": false`); otherwise `kind: "retry"`, then `fail` without
  `final`. Errors that pass
  (`lock.held`, `version.changed`, `order.retry`, `tenant.busy`, `server.busy`,
  `idempotency.in_progress`, a lost answer) are repeated with the same key, without `failRun`.
- **Final ids** (for that fallback): `tpl.missing_data`, `tpl.not_readable`, `tpl.mark_denied`,
  `tpl.no_target_rights`, `tpl.bad_run`.

### What a drone may do

A drone never writes objects directly; it reports through `tpl:store`, `tpl:stepRun` and the
kernel's `fail`. Its account holds no write right: it locks its work by its filter through the
right to create a marker type (`tpl:Attempt` for a renderer, `tpl:RunAttempt` for the operations
drone), and the kernel's `fail` accepts its report under that lock, one counted attempt per lock
and object (a repeat answers `"counted": false`); report only what the drone holds locked. Only
the module's carrier
freezes editions; no drone freezes anything. A renderer reads only the part `tpl:Rendering` of a
document and the edition with its assets; after `store` it reads nothing of the document any more,
so a repeated `store` without the same key answers `tpl.not_found`. It runs a fresh worker instance
per document. What a drone must implement in full:
[MODULE.md, The drone contract](../../MODULE.md#the-drone-contract).

### Changing over from 0.4

Stop the drones, update the module and run `upgradeStock` in each tenant, then start the drones
with this configuration ([README.md](README.md#from-04x-to-050-alpha1)). A renderer configured for
0.4 does not work against 0.5: it calls `tpl:fail`.

## Worker `templates`

Typst → PDF (also PDF/A, PDF/UA and Factur-X), DOCX → DOCX, ODT → ODT. It needs no tools and no
container beyond the drone.

- The default build has **no** DOCX → PDF. A template with `pdfRoute` `worker` is accepted at the
  request, but a drone with the default build fails each such document with `worker.bad_task`. Offer
  `pdfRoute` `worker` only with a worker built with `--features docx-pdf`, and know that its
  layout is close to Word's, not identical ([0004](../decisions/0004-two-routes-docx-to-pdf.md)).
- A build without bundled fonts is smaller; every Typst document then needs its fonts as assets.

## Worker `templates-office` (LibreOffice)

Fills a DOCX or ODT template inside the component, then calls the tool `soffice` once:

```
/opt/collaboraoffice/program/soffice.bin
  -env:UserInstallation=file://{cwd}/profile
  --headless --norestore
  --convert-to pdf:writer_pdf_Export[:{"SelectPdfVersion":{"type":"long","value":"<1|2|3>"}}]
  --outdir out
  document.docx | document.odt
```

- The command is written for the official `collabora/code` image (no shell in it, hence
  `soffice.bin`). The kernel's tool offer `converter` runs that image for conversions; pin a fixed
  image version.
- Time limit: 120 seconds per conversion (`office.timeout`). The result must be
  `out/document.pdf` and start with `%PDF-`.
- Font assets are placed as `profile/user/fonts/<n>-<file name>`. That LibreOffice picks them up
  there is expected but **not tested**; install the fonts your templates need in the image if in
  doubt.
- PDF standards: none, `a-1b`, `a-2b`, `a-3b`.

## Worker `templates-latex` (pdfLaTeX)

Fills a LaTeX template inside the component, then runs `pdflatex` twice (page references need the
second pass), each pass with a time limit of 60 seconds:

```
pdflatex -no-shell-escape -interaction=nonstopmode -halt-on-error -file-line-error
  -no-parse-first-line -cnf-line=parse_first_line=f -cnf-line=shell_escape=f
  -cnf-line=openin_any=p -cnf-line=openout_any=p main.tex
```

with `shell_escape=f`, `openout_any=p`, `openin_any=p`, `MKTEX*=0`, `HOME={cwd}`,
`TEXMFVAR={cwd}/texmf-var`, `SOURCE_DATE_EPOCH` (midnight UTC of the document date) and
`FORCE_SOURCE_DATE=1` in the environment.

- `pdflatex` must be on the `PATH` of the tool container. The worker was tested with the official
  TeX Live 2026 image, scheme `small`. Templates can use exactly the packages of the image you
  offer; nothing is installed at run time.
- **A runner that isolates each task is required in production.** TeX does not limit reading
  (`openin_any` has no effect in current TeX Live): a template can read every file its process can
  read and print it into the PDF. The isolating runner gives each task its own user id and its own
  directory with mode 700, and itself runs as root inside the container. Without such a runner,
  only this operating rule is acceptable: one TeX container per drone, the drone works on one job
  at a time, serves one tenant, and the container holds no secrets
  ([0001](../decisions/0001-latex-only-with-isolating-runner.md)). The worker cannot check either.
- Limits: template 4 MiB, filled source 16 MiB, files carried between passes 16 MiB, PDF 64 MiB.
- PDF standards: none, `a-2b`, `a-3b`; the worker refuses a PDF without the PDF/A mark asked for.

## Limits

| Limit | Value | Set by |
|---|---|---|
| Template archive (workers) | 16 MiB; one part 32 MiB; all parts 64 MiB | worker, not changeable by the task |
| Pages of a Typst document | 2000 | library |
| Tag engine work per part | 50 000 000 fuel units | library |
| `image()` calls | 500 per document | library |
| Data of one document | 4 MiB | module; larger data give a rejected document (`tpl.data_too_large`), not a refusal |
| Objects per `request`, documents per `retry` or `discard` call | 50 | module |
| Objects per run; checked and created per `stepRun` | 20 000; 200 and 50 | module |
| Assets per edition | 100 | module |
| Result handed to `store` | the kernel's upload limit | kernel; the module does not read the file |
| Attempts per document or run step | 3 | kernel (`@retries(3)`), with a waiting time between attempts |
| LibreOffice conversion | 120 s | worker |
| pdfLaTeX pass | 60 s, two passes | worker |
| **Time and memory of a worker** | **none in the library** | **the host must set them** |

The library bounds single dimensions of a document. A Typst template can loop forever; only the
host's deadline stops it. The kernel runs workers with 256 MiB of memory; a Typst invoice peaks at
about 21 MiB. Give drones a deadline per job and a memory cap per store ([security.md](security.md)).

## Validating Factur-X output

The worker computes and checks the invoice and embeds `factur-x.xml` in a PDF/A-3b; its built-in
`check_pdf` checks the structure of every result, not PDF/A conformance. To validate:

- **The XML:** `tools/einvoice-check/check.py` checks against the Factur-X XSD of the profile and
  the EN 16931 Schematron for CII (release 1.3.17 was used). Needs Python with `lxml` and
  `saxonche`; the schemas and artefacts are not part of the repository.

  ```sh
  python3 tools/einvoice-check/check.py --xsd-root <dir with facturx-en16931/ and facturx-basic/> \
    --xslt <EN16931-CII-validation.xslt> invoice.xml
  ```

- **The PDF:** run the free Mustang validator (it uses veraPDF for PDF/A and the Schematron for
  the XML) on a result, preferably in a container without network:

  ```sh
  java -jar <Mustang-CLI jar> --action validate --source <pdf>
  ```

Sample outputs (both profiles, VAT category `O`, letters from Typst, DOCX through LibreOffice,
LaTeX) were found compliant with Mustang-CLI 2.26.0. That is a check of samples, not a guarantee:
fonts and pictures a template brings can make a PDF non-conforming. Validate your own templates.
