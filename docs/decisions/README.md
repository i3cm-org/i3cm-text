# Decision records

Decisions that shape this repository, in the format of MADR (Markdown Architectural Decision
Records). Each record states its context, the decision, the alternatives considered and the
consequences. A record is never rewritten in substance: a later decision supersedes it and the old
record points to its successor. Decisions for the next milestone that are made but not built carry the status "accepted, not
yet built"; everything else about the milestone is described in
[next-milestone.md](../next-milestone.md).

Status values: **accepted** — decided by the product owner and in effect; **accepted (implemented
on `main`)** — chosen during development, built and in effect, open to revision; **accepted
(recorded from the implementation)** — a rule the code already follows, written down as a record;
**accepted for now** — in effect, with a known open question; **accepted, not yet built** — decided
for the next milestone. Records 0001 and 0002 carry the date of the decision; the others carry the
day they were recorded.

New records start from [the template](0000-template.md).

| Record | Decision | Status |
|---|---|---|
| [0001](0001-latex-only-with-isolating-runner.md) | LaTeX in production only with a runner that isolates each task | accepted |
| [0002](0002-carrier-reads-every-type.md) | The module's carrier reads every type | accepted |
| [0003](0003-docx-tag-language.md) | DOCX tag language: a subset of docxtpl, block tags lifted automatically | accepted (implemented) |
| [0004](0004-two-routes-docx-to-pdf.md) | Two routes from DOCX to PDF; LibreOffice is the default | accepted |
| [0005](0005-odt-same-tag-language.md) | ODT uses the same tag language as DOCX | accepted (implemented) |
| [0006](0006-small-locale-table.md) | Locale formatting from a small built-in table instead of ICU4X | accepted (implemented) |
| [0007](0007-no-typst-packages-or-plugins.md) | No Typst packages or plugins in tenant templates | accepted (implemented) |
| [0008](0008-one-tool-free-worker-component.md) | One tool-free worker component; tools in separate workers | accepted (implemented) |
| [0009](0009-document-in-room-of-source.md) | A generated document is filed in the room of the source object | accepted (implemented) |
| [0010](0010-template-hash.md) | Jobs record a template hash, not the object version | superseded by 0034 |
| [0011](0011-data-read-at-request.md) | Data are read at the request, with the requester's rights, and stored with the job (since 0.3: on the document) | accepted (recorded); place of the data changed by 0023 |
| [0012](0012-data-operations-allow-list.md) | Data operations only from a tenant allow-list | accepted (recorded) |
| [0013](0013-module-does-not-render.md) | The module does not render; every document goes through a drone | accepted for now |
| [0014](0014-deterministic-engines.md) | Engines are deterministic and touch no file system, network or clock | accepted (recorded) |
| [0015](0015-package-allow-lists.md) | Template packages are checked against allow-lists before filling | accepted (recorded) |
| [0016](0016-e-invoice-amounts-computed-once.md) | E-invoice amounts are computed once; templates cannot attach files | accepted (recorded) |
| [0017](0017-authors-docx-odt-typst-for-integrators.md) | Authors maintain templates in DOCX and ODT; Typst is for integrators | accepted, not yet built |
| [0018](0018-final-pdf-through-libreoffice.md) | The final PDF from a DOCX or ODT template always comes from LibreOffice | accepted, not yet built |
| [0019](0019-e-invoice-stays.md) | The e-invoice (Factur-X) stays in the module | accepted, not yet built |
| [0020](0020-mandatory-module-text.md) | Templates, runs and results move into the mandatory module `text` | accepted, not yet built |
| [0021](0021-rights-through-rooms-without-conditions.md) | Rights through rooms instead of conditions (`tpl` 0.2.0) | accepted; point 7 superseded by 0022, points 2 and 3 by 0033 |
| [0022](0022-the-stock-moves-by-an-operation.md) | The stock of earlier versions moves by a repeatable operation, not a lifecycle hook | accepted |
| [0023](0023-part-type-on-the-document-instead-of-a-job-queue.md) | A part type on the document instead of a job queue (`tpl` 0.3.0) | accepted; points 1, 2, 3, 8 changed by 0034–0036 |
| [0024](0024-tasks-only-for-final-failures.md) | Tasks only for final failures | accepted; points 2 and 4 changed by 0031, points 1–4 by 0035 |
| [0025](0025-marker-types-for-locking-and-resolving.md) | Marker types for locking and resolving | accepted; points 2 and 4 changed by 0031, point 2 widened in 0.5 |
| [0026](0026-configuration-type-replaces-settings.md) | Configuration type replaces settings | accepted |
| [0027](0027-a-run-holds-its-documents.md) | A run holds its documents | superseded by 0036 for runs of 0.5 |
| [0028](0028-two-work-views-no-page-for-users.md) | Two work views, no page for users | accepted |
| [0029](0029-transitional-settings-page.md) | A transitional settings page for the module's configuration | accepted, transitional |
| [0030](0030-requesting-separate-from-reading-generated.md) | The right to request is separate from the right to read generated documents | accepted |
| [0031](0031-documents-created-with-the-callers-rights.md) | Documents are created with the caller's rights and may carry another module's mark | accepted; changes 0024 and 0025; the task at a limit changed by 0035 |
| [0032](0032-job-type-goes-once-no-tenant-holds-a-job.md) | The job type of 0.2 goes once no tenant holds a job | accepted; removal in a later version |
| [0033](0033-a-template-is-a-series-with-frozen-editions.md) | A template is a series with frozen editions; only the carrier freezes | accepted |
| [0034](0034-the-requester-names-the-edition.md) | The requester names the edition, and a hook checks it | accepted; supersedes 0010 |
| [0035](0035-failures-counted-by-the-kernel.md) | Failures are counted by the kernel; errors known at the request wait for the drone | accepted; changed by 0038 and 0039 |
| [0036](0036-batch-runs-created-by-the-carrier.md) | Batch runs are created by the carrier for the operations drone | accepted; supersedes 0027 for new runs |
| [0037](0037-the-stock-moves-per-template.md) | The stock moves per template | accepted |
| [0038](0038-drones-lock-and-report-without-write.md) | Drones lock and report without write | accepted; changes 0035 |
| [0039](0039-the-module-reports-the-failures-it-knows.md) | The module reports the failures it knows | accepted; changes 0035 |
| [0040](0040-one-transaction-per-series-in-the-upgrade.md) | One transaction per series in the upgrade | accepted |
