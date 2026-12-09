# Templates in a tenant

This page describes version 0.2.0 (kernel 0.12.4 or later, see the top of
[MODULE.md](../../MODULE.md)).

## Templates and assets

A template is a `tpl:Template` in the room `tpl`; its content is the template file. Create
templates there, not in `tpl/active`: a template created directly in `tpl/active` is readable
by every user whatever its status. Every file the template uses (logo, fonts, Typst includes,
pictures) is a `tpl:Asset`, linked to the template and named as the template uses it.
Authors (`tpl:author`) create and change both.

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
affect open jobs. Changing the file, an asset, or `engine`, `output`, `pdfRoute`, `pdfStandard`,
`locale` or `eInvoice` makes open jobs fail with `tpl.template_changed`; ask for those documents
again ([0010](../decisions/0010-template-hash.md)).

### Practical rules for DOCX and ODT templates

- Embed pictures instead of linking them; save vector graphics as EMF or PNG.
- Remove fields that include files, attached document templates, mail merge settings, macros and
  OLE objects; such templates are refused.
- Accept all tracked changes before saving a document as a template.
- Put sample data into the template's text `sample` so that authors can check it.

## Asking for documents

- One document: `tpl:request` with the template and the object (or several objects, at most 50).
- Many documents: `tpl:startRun` with the template, the type and a named filter or an expression;
  one job per object, 50 per call, continued with `after` and `run`.

The document is filed in the room of the first object as a `dms:Document` that concerns the
objects, with `tpl:Generated` recording template hash, data hash and engine
([0009](../decisions/0009-document-in-room-of-source.md)). Clients that may repeat a call send an
`Idempotency-Key`.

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
| See failed documents | filter `@tpl:failedJobs`; the job's `error.txt` names the error and the next step |
| Template error (`template.…`, `docx.…`, `latex.…`, `einvoice.…`) | the author fixes the template, then the document is asked for again |
| Tool error or timeout (`office.…`, `latex.timeout`, `latex.tool_error`) | tell the operator; the drone or its tool container needs attention |
| `tpl.template_changed` | the template changed after the request; ask again |
| Jobs that stay `open` | no drone runs for that worker in the tenant; check the drone control panel |
| Clean up | users delete their own finished jobs; the job's data are already cleared when it ends, only the hashes stay |
| Check a document | compare `tpl:Generated.dataHash` and `templateHash` with the job; the module does not make a document again from a finished job, because the job's data text is cleared |
| A new data operation | add its name to `dataOperations` in `tpl:Settings` |

The job's data are removed from the job text when it ends; earlier versions of the job object
may still hold them, as every version in i3cm does.
