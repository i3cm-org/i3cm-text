# Workers, drones and tools

## Drones

A drone is a program that works for one tenant under a drone account. For this module a drone is
configured with:

- a drone account with the profile `tpl:renderer` (created by the tenant administrator, see
  [../tenant-admin/README.md](../tenant-admin/README.md#drone-accounts));
- the work filter (on the type `tpl:Rendering`) and the worker it runs:

| Worker | Filter | Tool |
|---|---|---|
| `templates` | `@tpl:openRenderings` | none |
| `templates-office` | `@tpl:openOfficeRenderings` | `soffice` → LibreOffice container |
| `templates-latex` | `@tpl:openLatexRenderings` | `pdflatex` → TeX Live container |

- for the two tool workers, the mapping of the tool name to a runner in the tool's container. The
  drone replaces the placeholder `{cwd}` in arguments and environment with the absolute working
  directory of the tool run.

A drone never writes objects directly; it reports through `tpl:store` and `tpl:fail`. It runs a
fresh worker instance per document. What a drone must implement is in
[MODULE.md, The drone contract](../../MODULE.md#the-drone-contract) and
[../developer/interfaces.md](../developer/interfaces.md).

## What changes for drones in 0.3

The three worker components, their task, their inputs and their error ids are unchanged; they
need no new version. What changes is what the drone does around them:

| | 0.2 | 0.3 |
|---|---|---|
| Type of the work filter | `tpl:Job` | `tpl:Rendering`, a part of the `dms:Document` |
| Filters | `@tpl:openJobs`, `@tpl:openOfficeJobs`, `@tpl:openLatexJobs` | `@tpl:openRenderings`, `@tpl:openOfficeRenderings`, `@tpl:openLatexRenderings` |
| What is locked | the job | the document; the lock holds the whole document |
| Input | `tpl:jobInput {id}` | `tpl:renderInput {id}`, same answer (`worker`, `task`, `inputs`) |
| `id` of `renderInput`, `store`, `fail` | the job | the document |
| Answers | name `job` | name `document` |
| `Idempotency-Key` | required with `fail` | required with `store` and `fail` |
| Size of the result | at most 16 MiB | bounded only by the kernel's upload limit |

A drone with the configuration of 0.2 finds no work: its filters no longer exist
(`filter.unknown`). The order of the change is in [README.md](README.md#from-02x-to-03x).

The drone reads only the part `tpl:Rendering` of a document, and the template and its assets
with its own right; it does not read the document itself. After `store` it reads nothing of the
document any more. So:

- **Send `store` and `fail` with the kernel's header `Idempotency-Key`,** and repeat a call
  after a lost answer with the same key and the same body: the kernel then gives the first
  answer and writes nothing. Without the key a repeated `store` answers `tpl.not_found` (the
  part is gone; the document was made, drop it), and a repeated `fail` counts as a further
  attempt. The module cannot enforce the header. The kernel stores successful answers only:
  after an error the key is free and the repeat runs anew.
- React to the answers of `renderInput`, `store` and `fail` like this:

| Answer | Meaning | The drone |
|---|---|---|
| a `tpl.…` error of `renderInput` or `store` other than those in the next two rows, for example `tpl.template_changed`, `tpl.content_present`, `tpl.broken_rendering` | this document cannot be made as it is | calls `fail` with `status` `failed` and the `errorId`, `description` and `hint` of the answer |
| `tpl.not_found` (404), `tpl.rendering_closed` (409), `tpl.document_frozen` (409) | made, discarded, deleted, failed already or no longer changeable | drops it; no `fail` |
| `tpl.not_a_renderer` (400) | the account lacks `tpl:renderer`, or a `tpl:Attempt` is attached to the document | logs a configuration error; does not report it as a failure of the document |
| `ticket.invalid` | the upload ticket expired or was used | uploads the file again and calls `store` with the new ticket and a **new** `Idempotency-Key`; no `fail` |
| other errors of the kernel (`lock.held`, `order.retry`, `version.changed`, `object.not_found`, 5xx) | not a failure of the document | releases the lock and tries again later; no `fail` |

A document can vanish under a drone (`tpl:discard`, or a delete by someone who may delete every
type of it); the next call then answers `tpl.not_found`. `fail` may answer `state` `released`:
someone put a file into the document, and the module took its parts off; the drone drops it. A
drone never attaches `tpl:Attempt`, never sets a content itself and never touches the task of a
failed document.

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
| Data of one document | 4 MiB | module; larger data give a failed document (`tpl.data_too_large`), not a refusal |
| Objects per `request`, documents per `startRun`, `retry` or `discard` call | 50 | module |
| Assets per template | 100 | module |
| Result handed to `store` | the kernel's upload limit | kernel; the module does not read the file |
| Attempts per document | 3 | module |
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
