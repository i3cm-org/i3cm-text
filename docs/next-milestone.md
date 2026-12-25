# What comes next (planned)

> **Status: planned, not built.** Everything on this page describes intent. Nothing here is
> available in a release, nothing here is final, and no version is promised. Where a point is
> undecided it is listed under [Open questions](#open-questions); do not build on it.

> **Already built in `tpl`:** rights through rooms instead of conditions (0.2.0); results handed
> over as the kernel's pickup tickets and documents created at the request instead of a job queue
> (0.3.0); documents created with the caller's rights, with the mark of a requesting module
> (0.4.0); series with frozen editions, failures counted by the kernel, batch runs through an
> operations drone (0.5.0-alpha.1). See [MODULE.md](../MODULE.md) and the
> [decision records](decisions/README.md).

## Next steps

- **Equal calls in one operation.** Two equal calls of `tpl:request` or `tpl:startRun` in one
  operation of another module fail today with `order.duplicate_ref`. A kernel with local names per
  call is meant to lift this; the module then needs that kernel.
- **Long transactions.** Batch runs and the bringing over of the stock write in one order per step
  today. When module code can open a transaction across calls, a run is meant to create its
  documents in one transaction, so that a cancelled run leaves nothing behind.
- **Reporting failures from module code.** When module code can report a failure to the kernel,
  a document rejected at the request is meant to fail at once, without waiting for a drone, and the
  drones' `write` right on the part they work on can go.
- **Copies by the kernel.** Copying an edition with its assets is done by the module today; a
  copy operation of the kernel is meant to replace it.
- **Views.** Lists of series, editions and documents for users who use templates (today they see no
  page of the module), and showing failed documents as such in the lists of `dms`.
- **Letterhead.** Document templates are meant to use a letterhead object of the base.
- **Mail texts.** Texts (plain text, HTML, Markdown) filled from templates, for example the body of
  a mail, through the template engine of the kernel crate `i3cm-text`, with the escaping of the
  target format.
- **Recurring runs** through a generator, and moving a series with its editions to another room.
- **Checking placeholders** of a draft against its sample before publication.

## The mandatory module `text`

Decided by the product owner (records [0017](decisions/0017-authors-docx-odt-typst-for-integrators.md)
to [0020](decisions/0020-mandatory-module-text.md)), not yet built:

- Making texts and documents from data through templates becomes a base function, carried by a
  **mandatory module `text`** that takes over `tpl`. Types, filters, operations and error ids move
  from `tpl…` to `text…`; the library and its engines stay.
- **Authors work in DOCX and ODT; Typst is for integrators.**
- **The final PDF from DOCX or ODT always comes from LibreOffice**; the built-in converter serves
  previews only.
- **Factur-X is offered, not enforced.**

What stays: the threat model, the engines' sandboxes and the requirement of an isolating runner for
LaTeX in production. Templates stay untrusted.

## Open questions

1. **Migration from `tpl` to `text`.** The kernel has no way to rename a module or a namespace;
   whether instances with `tpl` get a takeover, a transitional package or are set up anew is open.
2. **Preview delivery and instant rendering.** Whether a preview is rendered instantly, and how its
   bytes reach the caller without creating an object, is open.
3. **Base templates.** Where modules keep their base templates, who installs them, and whether an
   upgrade may bring a new edition of one nobody changed.
4. **The stored document behind a PDF.** Whether a document from a DOCX or ODT template keeps the
   filled office file as well as the PDF.
5. **Where LaTeX filling and locale formatting live**, and whether LaTeX and plain text templates
   are for integrators only.
6. **Unknown locales.** Whether the module and the workers refuse an unknown locale instead of
   formatting it as English.
7. **The carrier's read access.** Whether the carrier of `text` keeps read access to every type
   ([0002](decisions/0002-carrier-reads-every-type.md)).

## Not planned

- No editor for Typst in the user interface.
- IDML and other desktop publishing formats.
