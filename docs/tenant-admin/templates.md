# Templates in a tenant

This page describes version 0.3.x (kernel 0.12.7 or later, see the top of
[MODULE.md](../../MODULE.md)).

## Templates and assets

A template is a `tpl:Template` in the room `tpl`; its content is the template file. Create
templates there, not in `tpl/active`: a template created directly in `tpl/active` is readable
by every user whatever its status. Every file the template uses (logo, fonts, Typst includes,
pictures) is a `tpl:Asset`, linked to the template and named as the template uses it.
Authors (`tpl:author`) create and change both.

**In the browser,** the page "Maintain templates" lists every template by status (draft, active,
retired) with a filter over the name. A row opens the template in the tree. There:

- create a template and change its attributes (also `status` and `engine`) with the frame's
  "New…" and the object form;
- **set or replace the template file** in the template's node: the file goes up and becomes the
  template's content, with its name and format, so a new template gets its first file this way
  and a template can change from DOCX to Typst. The extension decides the format (`.typ`,
  `.docx`, `.odt`, `.tex`); another file is not sent. If the file does not fit `engine`, the page
  says so, also later at the template: change `engine` in the form as well;
- **replace the sample data and the description** (`sample.json`, checked as JSON, and
  `description.md`);
- **add a file** (asset) under its file name; a name the template's assets have already (case
  matters) and the name `template` are not sent.

A file that is there already is replaced only after a question. The page does not edit files in
the browser, and assets are replaced, deleted and renamed through the API. Every call runs with your
rights; a refusal of the kernel is shown as it is.

Through the API:

Create a DOCX template with a logo in one order, after uploading the two files (each upload
answers a ticket `tk_…`):

```json
{"ops": [
  {"op": "create", "ref": "t", "room": "<id of room tpl>", "types": {"tpl:Template": {
      "name": "Invoice", "kind": "invoice", "engine": "docx", "output": "pdf",
      "pdfStandard": "a-2b", "locale": "de-DE", "titlePattern": "Rechnung {number}",
      "forType": "sales:Invoice", "status": "draft"}}},
  {"op": "content", "id": "t", "ticket": "<ticket of invoice.docx>"},
  {"op": "create", "ref": "a", "room": "<id of room tpl>", "types": {"tpl:Asset": {"name": "logo.png"}}},
  {"op": "content", "id": "a", "ticket": "<ticket of logo.png>"},
  {"op": "link", "reference": "tpl:Asset.template", "from": "a", "to": "t"}
]}
```

| Choice | Where to read more |
|---|---|
| engine and output | Typst for people who write code; DOCX or ODT from Word or LibreOffice for everyone else; LaTeX only where the operator offers it with an isolating runner |
| PDF from DOCX or ODT | `pdfRoute` `office` (default, LibreOffice, faithful) or `worker` (built-in, approximate, needs a special worker build) |
| PDF standard | must fit the route: LibreOffice `a-1b`, `a-2b`, `a-3b`; LaTeX `a-2b`, `a-3b`; Typst also `a-2u`, `a-2a`, `a-3u`, `a-3a`, `a-4`, `ua-1`. Written in lower case |
| e-invoice | `eInvoice` on a Typst template with PDF output; the data must have the invoice form |
| data | `dataRule`: default, `follow` or `op`; see [../developer/interfaces.md](../developer/interfaces.md#the-data-model) |

Writing the template itself: [../developer/template-language.md](../developer/template-language.md).

### Status

- `draft`: only authors can use it, for trying it out.
- `active`: every `tpl:user` can read it and ask for documents. A rule places it in the room
  `tpl/active` as well, where users read it; with any other status the rule takes back the
  placement it made (a placement made by hand stays).
- `retired`: no longer offered; existing documents keep their reference.

Retiring, renaming, or changing the title pattern, data rule, kind, `forType` or texts does not
affect documents waiting for their rendering. Changing the file, an asset, or `engine`, `output`,
`pdfRoute`, `pdfStandard`, `locale` or `eInvoice` makes them fail with `tpl.template_changed`; a
steward retries them with the template as it is now, or discards them and they are asked for
anew ([0010](../decisions/0010-template-hash.md)).

### Practical rules for DOCX and ODT templates

- Embed pictures instead of linking them; save vector graphics as EMF or PNG.
- Remove fields that include files, attached document templates, mail merge settings, macros and
  OLE objects; such templates are refused.
- Accept all tracked changes before saving a document as a template.
- Put sample data into the template's text `sample` so that authors can check it.

## Asking for documents

- One document: `tpl:request` with the template and the object (or several objects, at most 50).
- Many documents: `tpl:startRun` with the template, the type and a named filter or an expression;
  one document per object, 50 per call, continued with `after` and `run`.

**Who may ask:** whoever reads the template (`tpl:user`) and, in the room where the document
goes, may create a `dms:Document` (from `dms`) and holds `tpl:issuer`. The caller creates the
document with these rights; it reads no data of other people's documents through them. See
[README.md, Who may ask for documents](README.md#who-may-ask-for-documents).

**The data rule applies only when the module reads the data.** A caller can give the data
itself (`data`, for example a module that composes a letter), or a module can create the
document itself; then the template's `dataRule` is not used and the data are what the caller
gives. An author who needs the data rule cannot rely on it for such callers.

The `dms:Document` is created at once, in the room `request` names (`room`) or else in the room of the first object, with its title and date
and the links to the objects it concerns, but without content
([0009](../decisions/0009-document-in-room-of-source.md),
[0023](../decisions/0023-part-type-on-the-document-instead-of-a-job-queue.md)). Until a drone has
rendered it, it carries the part `tpl:Rendering`; then the file is set and `tpl:Generated` records
template hash, data hash, engine and the time (`generatedAt`). So a document shows up in the lists of its room right away,
first without a file. `tpl:state` tells how far a document is, `tpl:runState` how far a run.
Clients that may repeat a call send an `Idempotency-Key`.

A request is refused only for rights, target and form (and for a template that cannot be used).
Limits of the processing do not refuse it: data over 4 MiB, or a followed reference end with more
than 100 objects, give a document in the state `failed`, with the error and a task for the
steward, and the answer says `"state": "failed"`.

## Base templates of other modules

A module that needs documents (invoices, dunning letters) can bring base templates. It marks them
with `purpose`, `<ns>:<purpose>`, for example `accounting:invoice`, and on activation or upgrade:

1. looks for a `tpl:Template` with that `purpose` in its room;
2. if one exists, does nothing: an author may have adapted it, and it is never overwritten;
3. if none exists, creates the template with its content and assets in one order.

Running this again changes nothing, so an upgrade of the module never replaces a template a
tenant adapted. A new version of a base template comes under a new purpose or is left to an
author. One template per purpose and room is a convention; nothing enforces it. The module then
asks for documents with `tpl:request`, naming the template it found by its purpose.

How base templates are brought and kept in the next milestone is **open**; see
[../next-milestone.md](../next-milestone.md).

## Everyday tasks

| Task | How |
|---|---|
| See failed documents | the steward: the page "Handle failed documents", the filter `@tpl:failedRenderings`, or the tasks with the role `tpl:steward`; the document's `error.txt` (text `tpl:renderingError`) names the error and the next step. See [README.md](README.md#the-steward) |
| Template error (`template.…`, `docx.…`, `latex.…`, `einvoice.…`) | the author fixes the template, then the steward calls `tpl:retry` for the failed documents |
| Tool error or timeout (`office.…`, `latex.timeout`, `latex.tool_error`) | tell the operator; the drone or its tool container needs attention. Then `tpl:retry` |
| `tpl.template_changed` | the template changed after the request; `tpl:retry` takes the template as it is now |
| `tpl.data_too_large`, `tpl.too_many_objects` on a failed document | a limit was reached at the request and no data are kept; narrow the data rule, then discard it; whoever needs it asks for a new one |
| Documents that stay without a file | no drone runs for that worker in the tenant, or the drone account lacks `tpl:renderer` in `root`; check the drone control panel |
| A document that is not wanted any more | `tpl:discard`, by the steward or by whoever asked for it; a direct delete is refused for people without `delete` on every type |
| Move a failed document | fix first, then move: retry or discard it, or assign a steward in the target room |
| Freeze a document | only once it is made; before that the kernel answers `tpl.rendering_pending` |
| A document with a file from elsewhere | the drone's report releases it: the module's parts come off, the document stays with its file. One that had failed already: the steward or whoever asked for it calls `tpl:discard` (`released`). Then it can be frozen |
| Check a document | `tpl:Generated.dataHash` and `templateHash` say what it was made from; the module does not make a finished document again, because its data end with `store` |
| A new data operation | add its name on the page "Template settings", or to `dataOperations` in `tpl:Config` |

The data of a document are stored on it only until it is made; on a failed document they stay
until the steward ends it. Earlier versions of the object may still hold them, as every version
in i3cm does.
