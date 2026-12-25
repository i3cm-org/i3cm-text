# Templates in a tenant

This page describes version 0.5.0-alpha.3 (kernel 0.13.0-alpha.3 or later, see the top of
[MODULE.md](../../MODULE.md)).

## Series, editions and assets

A template is a **series** (`tpl:Template`) in the room `tpl` or a room below it: its name, its
kind, what it is for (`purpose`) and the type of object it is offered on (`forType`). The template
file and everything that decides how a document looks are in its **editions** (`tpl:Edition`):

- the **draft**: the edition being worked on, at most one per series, written by authors
  (`tpl:author`) with their own rights: the file as its content, `engine`, `output`, `pdfRoute`,
  `pdfStandard`, `eInvoice`, `locale`, `dataRule`, `titlePattern`, the texts `sample` and
  `description`, and its assets;
- **published editions**, numbered 1, 2, 3 …, frozen: they never change again;
- the **edition in force** (`current`): the one `request` and `startRun` use.

Every file an edition uses (logo, fonts, Typst includes, pictures) is a `tpl:Asset`, a part of the
edition, named as the template uses it. Names are unique within an edition, and none is called
`template`.

**In the browser,** the page "Maintain templates" lists the series the author reads, with their
editions; what it offers in detail is described in
[../developer/pages.md](../developer/pages.md). Every call runs with your rights.

### The life of a template

| Step | Operation | What happens |
|---|---|---|
| Create a series | create `tpl:Template` in `tpl` | `name`, `kind`, `forType`, `purpose` |
| Start a draft | `tpl:draft {"template", "engine", "output"}` | an empty draft for a new series; for a series with an edition in force, a copy of it with all assets |
| Work on it | the API, as `tpl:author` | upload the file, set the fields, add assets |
| Check it | `tpl:check {"edition"}` | lists what keeps it from being published (no file, a technique that cannot be written, asset names, the data rule); placeholders are not checked |
| Try it | `tpl:proof {"template", "room", "object" \| "data"}` | a frozen proof copy of the draft and a document made from it in `room`, from the object's data, the given data or the draft's `sample` |
| Publish it | `tpl:publish {"template"}` | the module numbers the draft, freezes it and makes it the edition in force. Waiting documents keep the edition they were asked for with |
| Throw a draft away | `tpl:discardDraft {"template"}` | deletes the draft and its assets; a published edition or a proof is never deleted (`tpl.edition_frozen`): retire the series instead. While something else still points at the draft (a task's `concerns`, a document of another module), `tpl.referenced`: remove that reference first |
| Stop offering a series | `tpl:retire {"template", "reason"}`, `tpl:revive` | `request` and `startRun` refuse a retired series; documents already waiting are still made |
| Start a new series from an edition | `tpl:cloneAsNew {"edition", "name", "purpose"?, "room"?}` | a new series whose draft is a copy of the edition |

Only the module publishes: authors cannot freeze an edition, and a published edition cannot be
changed. A correction is always a new draft and a new edition.

Through the API, a draft of a new DOCX series with a logo (after `tpl:draft` answered the draft
`E`, and after uploading the two files, each upload answering a ticket `tk_…`):

```json
{"ops": [
  {"op": "update", "id": "E", "types": {"tpl:Edition": {
      "pdfStandard": "a-2b", "locale": "de-DE", "titlePattern": "Rechnung {number}"}}},
  {"op": "content", "id": "E", "ticket": "<ticket of invoice.docx>"},
  {"op": "create", "ref": "a", "room": "<id of the series' room>", "types": {"tpl:Asset": {"name": "logo.png"}}},
  {"op": "content", "id": "a", "ticket": "<ticket of logo.png>"},
  {"op": "link", "reference": "tpl:Asset.edition", "from": "a", "to": "E"}
]}
```

| Choice | Where to read more |
|---|---|
| engine and output | Typst for people who write code; DOCX or ODT from Word or LibreOffice for everyone else; LaTeX only where the operator offers it with an isolating runner |
| PDF from DOCX or ODT | `pdfRoute` `office` (default, LibreOffice, faithful) or `worker` (built-in, approximate, needs a special worker build) |
| PDF standard | must fit the route: LibreOffice `a-1b`, `a-2b`, `a-3b`; LaTeX `a-2b`, `a-3b`; Typst also `a-2u`, `a-2a`, `a-3u`, `a-3a`, `a-4`, `ua-1`. Written in lower case |
| e-invoice | `eInvoice` on a Typst edition with PDF output; the data must have the invoice form |
| data | `dataRule`: default, `follow` or `op`; see [../developer/interfaces.md](../developer/interfaces.md#the-data-model) |

Writing the template itself: [../developer/template-language.md](../developer/template-language.md).

### Practical rules for DOCX and ODT templates

- Embed pictures instead of linking them; save vector graphics as EMF or PNG.
- Remove fields that include files, attached document templates, mail merge settings, macros and
  OLE objects; such templates are refused.
- Accept all tracked changes before saving a document as a template.
- Put sample data into the draft's text `sample`, so that a proof can be made without an object.

## Asking for documents

`tpl:request {"template", "object"}` makes one document; `tpl:startRun {"template", "room", "type",
"where"}` makes one per selected object, through the drone for batch runs. Both always take the
edition in force. Who may do it: [README.md, Who may ask for documents](README.md#who-may-ask-for-documents).
Parameters: [MODULE.md, Operations for people](../../MODULE.md#operations-for-people).

## Base templates of other modules

A module that needs documents (for example invoices) can bring a series along and find it again by
its `purpose` (for example `accounting:invoice`). It creates the series and its first draft only if
no series of that purpose exists in its room, publishes it, and never overwrites a series that
exists: an author may have published a new edition. `purpose` is unique per room among series that
are not retired; a second series with the same purpose is refused (`tpl.purpose_taken`). To adapt a
base template, make a new draft of its series and publish it. See
[MODULE.md, Base templates of other modules](../../MODULE.md#base-templates-of-other-modules).

## Everyday tasks

| Task | How |
|---|---|
| See failed documents | the steward: the page "Handle failed documents", the filter `@tpl:failedRenderings`, or the tasks with the role `tpl:steward`; `tpl:admin`: the kernel's failure list. See [README.md](README.md#the-steward) |
| Template error (`template.…`, `docx.…`, `latex.…`, `einvoice.…`) | the author fixes it in a new draft and publishes it; `tpl:admin` retries the failed documents in the failure list (they keep their edition), or the steward discards them and they are asked for again |
| Tool error or timeout (`office.…`, `latex.timeout`, `latex.tool_error`) | tell the operator; then retry in the failure list |
| `tpl.template_changed`, `tpl.no_current` on a document from the stock | retry it with the edition in force: `tpl:retry {"document", "edition": "current"}`, before a drone reports it |
| `tpl.data_too_large`, `tpl.too_many_objects` | a limit was reached at the request and no data are kept; narrow the data rule in a new edition, discard the document, and have it asked for again |
| Documents that stay without a file | no drone runs for that worker in the tenant, or the drone account lacks `tpl:renderer`; check the drone control panel |
| A document that is not wanted any more | `tpl:discard`, by the steward or by whoever asked for it |
| A batch run stopped | `tpl:runState {"run"}` names the missing objects; fix them or the rights, then `tpl:retryRun {"run"}` |
| Freeze a document | only once it is made; before that the kernel answers `object.no_freeze` |
| Check a document | `tpl:Generated` names the edition and the data hash it was made from |
| A new data operation | add its name on the page "Template settings", or to `dataOperations` in `tpl:Config` |

The data of a document are stored on it only until it is made. Earlier versions of the object may
still hold them, as every version in i3cm does.
