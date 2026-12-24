# Next milestone: the mandatory module `text` (planned)

> **Status: planned, not built.** Everything on this page describes intent for the next milestone,
> aligned with kernel 0.12. The specification is not yet published and is being revised; the
> implementation is paused. Nothing here is available on `main`, and nothing
> here is final. Where a point is undecided it is listed under [Open questions](#open-questions);
> do not build on it.

> **Versions 0.2 to 0.4 of `tpl`** already build parts of this page: rights through rooms
> instead of conditions (0.2.0), and in 0.3.0 (kernel 0.12.7 or later) results handed over as the
> kernel's pickup tickets without the module reading them, and documents created at the request
> instead of a job queue (see the top of [MODULE.md](../MODULE.md) and
> [decision 0023](decisions/0023-part-type-on-the-document-instead-of-a-job-queue.md)); in 0.4.0
> documents created with the caller's rights, with the mark of a requesting module
> ([decision 0031](decisions/0031-documents-created-with-the-callers-rights.md)). The
> module still carries the namespace `tpl`. The rest of this page is still planned.

## Why

The kernel is moving to version 0.12. Two of its changes affect this module directly:

- **Rights without conditions.** Kernel 0.12 refuses module packages whose rights carry
  conditions (`when`). The module `tpl` 0.1.9 uses conditions (active templates, own jobs);
  `tpl` 0.2.0 expresses the same with rooms.
- **Templates, runs and results become a base function.** The kernel's direction is that making
  texts and documents from data through templates belongs to every installation. The module that
  carries it becomes a **mandatory module** named `text`, which takes over `tpl`. The repository
  becomes `i3cm-org/i3cm-text`.

## Intended shape

Points marked **decided** are decisions of the product owner (records
[0017](decisions/0017-authors-docx-odt-typst-for-integrators.md) to
[0020](decisions/0020-mandatory-module-text.md)) or follow from the kernel; points marked
**proposed** are proposals of the specification and may change.

- *decided* — **Namespace `text` instead of `tpl`.** Types, filters, operations and error ids move from
  `tpl…` to `text…`. The library and its four engines stay as they are.
- *decided* — **Rights without conditions, through rooms.** Templates are authored in a module room; active
  templates are additionally placed in a room of their own by a placement rule, which is where
  users get read access. Requests and runs live in request rooms that the module's carrier creates
  and assigns.
- *proposed* — **A park room for base templates.** Templates that modules bring along live in a park room,
  apart from the templates of the tenant; documents are always rendered from ordinary templates.
- *built in `tpl` 0.3.0* — **Pickup tickets in `store` without reading the bytes.** `store` passes the
  drone's pickup ticket into its order unchanged. The module has no size limit of its own for a
  result; the kernel's upload limit bounds it.
- *decided* — **The final PDF from DOCX or ODT always through LibreOffice.** The PDF of a Word or LibreOffice
  template must look like the document in the office program. The built-in converter is meant to
  serve previews only, marked as approximate; the attribute `pdfRoute` is meant to go.
- *decided* — **Authors work in DOCX and ODT; Typst is for integrators.** People who maintain templates do so
  as Word or LibreOffice files, uploaded and tried out. Typst templates are written by integrators
  and modules. Using an active template stays open to every user, whatever its engine.
- *decided* — **Factur-X is offered, not enforced.** The e-invoice stays as it is (Typst, PDF/A-3b, EN16931
  and BASIC). Whether an invoice must carry one is decided by the module that owns invoices, not
  by `text`.
- *decided* — **Text templates through the kernel crate `i3cm-text`.** Texts (plain text, HTML, Markdown,
  Typst or LaTeX source) are to be filled by the template engine of the kernel crate `i3cm-text`,
  with the escaping of the target format. The module does not build its own escaping for text
  formats. The module's own crates keep names other than `i3cm-text`.
- *proposed* — **Data as key-value pairs.** A new form of data rule binds names to the object and to objects at
  its reference ends; the current forms are meant to stay readable.
- *proposed* — **Unknown locales refused.** Instead of formatting an unknown locale as English, the module and
  the workers are meant to refuse it, following the rule that nothing falls back silently.
- *proposed* — **Documents are never overwritten.** Making a document again creates a new document that refers
  to the old one.
- *proposed* — **Hooks.** Checks that in 0.1.9 are conditions or not done at all are meant to move into hooks of
  the module. Version 0.3.0 has a hook that refuses to freeze a document still waiting for its
  rendering; version 0.4.0 checks a rendering attached past `request`
  (`guardRendering`, `checkRendering`); checking a template when it becomes active is still
  planned.
- *proposed* — **The failure state in the kernel.** The state of a rendering that failed (state,
  attempts, error) is meant to move into a function of the kernel; in 0.4 the module reads and
  writes it in one place only, so that the move touches no operation.
- *proposed* — **One order at a limit.** When a request hits a limit, the module's carrier now
  attaches the task in a second order of the same operation. An answer of the kernel at the limit
  is meant to replace that second order.
- *proposed* — **Protected references.** A kernel that refuses to delete an object other objects
  link to would make `discard` fail where it now ends such references without notice; how the
  module then ends a document others refer to is open.

What stays: the threat model, the engines' sandboxes and the requirement of an isolating runner
for LaTeX in production. A rule about who may write which engine is a rule about roles, not a
security boundary; templates stay untrusted.

## Open questions

These points are undecided. The specification makes proposals for some of them; none is decided.

1. **Migration from `tpl` to `text`.** Kernel 0.12 has no way to rename a module or a namespace,
   and an activated module stays in a tenant. Whether instances with `tpl` active get a takeover in
   the kernel, a transitional package with an adoption step, or are set up anew is open. Operators
   of such instances stay on `tpl` (0.2.x on kernel 0.12.4 and later, 0.3.x and 0.4.x on kernel
   0.12.7 and later) and do not plan
   the move to `text` before this is published.
2. **Request rooms per identity or per run.** Whether the rooms for requests and runs are one per
   requesting identity or one per run is open, including how they are found again and kept from
   being created twice.
3. **Who builds search → text objects.** The base function "a search gives hits, each hit runs
   through a template and becomes a text object" may live in `text` or elsewhere; which types it
   uses and who builds it is open.
4. **Rendering text templates in bulk.** Whether bulk rendering runs page by page in the module's
   operations, driven by the caller, or through a drone acting for the run is open.
5. **Preview delivery and instant rendering.** Whether a preview is rendered instantly, and how
   its bytes reach the caller without creating an object, is open; equally whether documents may
   ever be rendered instantly or always through a drone.
6. **LaTeX and plain text templates for authors or integrators only.** The decision covers Typst;
   whether LaTeX templates and plain text templates are restricted to integrators like Typst, or
   may be written by authors, is open.
7. **Base templates on upgrade.** Whether an upgrade may replace a copy of a base template that
   nobody changed, or never overwrites an existing template at all (as today), is open.
8. **Who installs base templates of other modules, and where they live.** Whether each module keeps
   its base templates in its own park room or in the park room of `text`, who installs them, and
   who may read them there, is open.
9. **The stored document behind a PDF.** Whether a document from a DOCX or ODT template keeps the filled office file
   as well as the PDF made from exactly those bytes, and how a PDF is made again after the office
   file was edited, is open.
10. **Letterhead.** Whether document templates use a letterhead object of the base is open.
11. **Where LaTeX filling and locale formatting live.** Whether they move into the kernel crate is
    open.
12. **Rights of the carrier and the target room.** The reviews found the carrier's rights in the
    draft incomplete (placement, request rooms, results), and the rule for choosing the target
    room when an object lies in several rooms is not settled.
13. **What the template hash covers.** A hash for "adapted by the tenant" must cover more than the
    rendering hash does today (title pattern, data rule, texts); its format for `text` is not
    fixed.
14. **The drone interface.** Filter names, operation names and the parameter that carries the
    result change with the namespace and the pickup tickets; this needs alignment with the drones.
15. **The first version number** of the package `text`.
16. **The carrier's read access.** Whether the carrier of `text` keeps read access to every type,
    as the carrier of `tpl` has today ([0002](decisions/0002-carrier-reads-every-type.md)), is open.

## Not planned

- No editor for Typst in the user interface.
- IDML and other desktop publishing formats are not supported today and are not part of the
  specification.
