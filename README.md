# i3cm-templates

**i3cm brings agentic work to systems of record.** AI agents are fast, flexible and productive. Business software has to be traceable, true to its data and reliable. i3cm joins the two. Every change is a transaction and creates a new version, nothing is overwritten, and every state can be traced and restored. That makes it safe to let agents work directly on the data a business depends on. The same base scales from one person's knowledge store to replacing an ERP.

**Agents work the way they already do.** Today's agents are at home with Unix tools and file systems: `ls`, `cat`, `grep`, `find`, editors and pipes. i3cm meets them there instead of inventing a protocol of their own. The data appears as a file system, and Unix tools read and write it, with the same rights and the same versioning as the API. Agents need no adapter and no training on a new interface, so they work at full speed; our current tests confirm this.

**From notes to an application — if you want one.** Agents like to work in plain Markdown files: notes, decisions, task lists. In i3cm such a working folder is data from the first line — every file is an object with a type and a history — and it can stay that way: flexible, changed by agents and people as the work requires. When a way of working has proven itself, it can be turned into an application with rights, checks and a user interface, while the files remain the same objects. An existing wiki is brought in with one tool, and a mere pile of documents is first turned into such a wiki the way agents already do well.

**Quickstart.** One command starts i3cm on your machine: `podman run --rm -it -v $XDG_RUNTIME_DIR/podman/podman.sock:/run/podman.sock ghcr.io/i3cm-org/i3cm-start:<version> up single`. Details, Docker, macOS and Windows, and the start prompts for agents are in [i3cm-start](https://github.com/i3cm-org/i3cm-start) ([start prompts](https://github.com/i3cm-org/i3cm-start/tree/main/prompts)).

**Under heavy development.** i3cm is young and moves fast. Interfaces, data formats and module contracts are not stable yet, and by design they will change until 1.0. Pin exact versions and expect breaking changes.

**Built with agentic software engineering.** Agents write most of the code, tests and documentation. People set the direction, make the decisions and are responsible for the result. Agents built on other models than the one that wrote a change review it, and every design decision is recorded.

**Free as a base, open for business.** We believe that base software like this should be free: it opens up many possibilities and leaves users in control of their own systems. That is why i3cm is open source under Apache-2.0. We invite everyone to contribute general-purpose modules as open source too, and we also want specialised software on top of i3cm to be offered under commercial licenses. Apache-2.0 allows both, and its explicit patent grant protects everyone who uses or contributes to i3cm.

**Contributions welcome.** Ideas, questions, bug reports and code are all welcome. Topics where help is especially wanted are collected in the [Discussions](https://github.com/i3cm-org/i3cm-base/discussions). The [documentation](https://github.com/i3cm-org/i3cm-base/tree/main/docs) explains the concepts.

**This repository** is the `tpl` module of [i3cm](https://github.com/i3cm-org/i3cm-base). Modules bring the business functions, such as tasks, documents and mail. The kernel provides objects, versions, rights and the interfaces for people and agents.

## What this repository contains

Fill a document template with JSON data and get a document back.

The crate has four engines and one data model. All formats are offered alike:

| Engine | Template | Result |
|---|---|---|
| Typst (`typst_engine`) | Typst source text | PDF, optionally PDF/A or PDF/UA |
| DOCX (`docx`) | Word document with Jinja-style tags in its text | DOCX; PDF with the feature `docx-pdf` |
| ODT (`odt`) | OpenDocument text with the same tags in its text | ODT |
| LaTeX (`latex`) | LaTeX source with `\VAR{…}` and `\BLOCK{…}` tags | LaTeX source; the worker `templates-latex` typesets it to PDF, optionally PDF/A |

All engines take the same inputs: the template, the data as a `serde_json::Value`, a map of
assets (images, fonts, includes) and `Options`. All format numbers, money and dates by the
same locale rules. All run in-process and never touch the file system, the network or a
clock. The same input always yields the same output bytes.

The DOCX and the ODT engine are one engine with two dialects. They share the tag
language, the filters, the limits and the error ids.

The directory `worker/` wraps the library as a WebAssembly component (`wasm32-wasip2`),
the worker `templates`. The directory `worker-office/` holds a second worker,
`templates-office`. It fills a DOCX or ODT template like the first and then converts the
result to PDF with LibreOffice, which runs as a tool outside the component. The directory
`worker-latex/` holds a third worker, `templates-latex`. It fills a LaTeX template and
typesets it with pdfLaTeX, which also runs as a tool outside the component.

The directories `i3cm/` and `ops/` hold the i3cm module `tpl`, version 0.5.0-beta.5, for kernel
0.13.0-beta.5 or later and the modules `base`, `dms` and `tasks`. See [MODULE.md](MODULE.md).

- **A template is a series of numbered, frozen editions.** An author writes a draft (the template
  file, its technique, its assets), tries it with a proof, and publishes it; the module numbers and
  freezes it and makes it the edition in force. A change counts only after publication
  ([decision 0033](docs/decisions/0033-a-template-is-a-series-with-frozen-editions.md)).
- **A document exists from the request on.** `tpl:request` creates the `dms:Document` at once,
  without content, in the caller's own order, with the part type `tpl:Rendering` naming the edition
  in force and holding the data read with the caller's rights. A new edition never changes a waiting
  document ([decision 0034](docs/decisions/0034-the-requester-names-the-edition.md)).
- **Drones render.** The module does not render itself: a drone running one of the workers takes
  the document through a named filter, asks `tpl:renderInput` and hands the file to `tpl:store`,
  which turns it into a finished document with `tpl:Generated`.
- **The kernel counts failures.** Failed attempts go to the kernel, which waits between them and,
  at the limit, attaches a failure type; the module attaches a task for the role `tpl:steward`.
  Failures are resolved in the kernel's failure list
  ([decision 0035](docs/decisions/0035-failures-counted-by-the-kernel.md)).
- **Batch runs** (`tpl:startRun`) are written by the module's carrier and worked off by an
  operations drone, up to 20 000 documents per run
  ([decision 0036](docs/decisions/0036-batch-runs-created-by-the-carrier.md)).
- Pages for the browser frame: "Maintain templates" for authors, "Handle failed documents" for
  stewards and the transitional "Template settings" for module administrators.

**Updating from 0.4 breaks:** nobody can ask for a document until `tpl:upgradeStock` has brought the
stock over; it moves `tpl:user` from the room `tpl/active` to `tpl` (the room is gone); the drones change with the
module (`tpl:fail` is gone, new filter names); `startRun` has a new form. See
[MODULE.md, Upgrading from 0.4](MODULE.md#upgrading-from-04) and [CHANGELOG.md](CHANGELOG.md).
The three worker components are unchanged. Rights are granted through rooms (see
[MODULE.md, Rooms and rights](MODULE.md#rooms-and-rights)).

The reference documentation (architecture, developer, operator and tenant administrator
guides, decision records and the planned next milestone) starts at
[docs/README.md](docs/README.md).

License: Apache-2.0.

## Quick start

```sh
cargo test

# Typst template to PDF
cargo run --release --example render -- \
  examples/typst/invoice.typ examples/data/invoice.json /tmp/out.pdf examples/assets/logo.png

# DOCX template to DOCX
cargo run --release --example render -- \
  examples/docx/invoice.docx examples/data/invoice.json /tmp/out.docx examples/assets/logo.png

# DOCX template to PDF
cargo run --release --features docx-pdf --example render -- \
  examples/docx/invoice.docx examples/data/invoice.json /tmp/out.pdf examples/assets/logo.png
```

The example takes `<template> <data.json> <out> [asset…]`. A template ending in `.typ` goes
to the Typst engine, anything else to the DOCX engine. Assets are passed by path; the
template sees each one by its file name. The example sets `today` to `2026-11-29` and prints
the render time.

`examples/` holds a letter and an invoice for each engine, with data in `examples/data/`.
The DOCX examples are generated by `cargo run --example build_docx_templates`, so that they
stay reproducible. Real templates come from Word or LibreOffice.

### As a library

```rust
use i3cm_templates::{Assets, Options, docx, typst_engine};

let data = serde_json::json!({ "name": "Erika" });
let mut assets = Assets::new();           // BTreeMap<String, Vec<u8>>
assets.insert("logo.png".into(), std::fs::read("logo.png")?);
let options = Options { today: "2026-11-29".into(), ..Options::default() };

// Typst
let r = typst_engine::render("#import \"/i3cm.typ\": data\nHello #data.name!", &data, &assets, &options)?;
// r.pdf: Vec<u8>, r.pages: usize, r.warnings: Vec<String>

// DOCX
let template = std::fs::read("letter.docx")?;
let filled: Vec<u8> = docx::fill(&template, &data, &assets, &options)?;
```

Public functions:

| Function | Purpose |
|---|---|
| `typst_engine::render(template, data, assets, options)` | PDF, page count, compiler warnings |
| `typst_engine::render_text(…)` | Text of each page, for tests and quick checks |
| `typst_engine::count_images(…)` | Number of images placed in the document |
| `docx::fill(template, data, assets, options)` | The filled DOCX |
| `docx::check(template, options)` | Syntax check without data |
| `docx::body_text(docx)` | Text of the document body, for tests and checks |
| `docx::to_pdf(docx, fonts, pdf_a)` | DOCX to PDF; feature `docx-pdf` |
| `odt::fill(template, data, assets, options)` | The filled ODT |
| `odt::check(template, options)` | Syntax check without data; the parts that carry tags |
| `odt::body_text(odt)` | Text of `content.xml`, for tests and checks |
| `latex::fill(template, data, assets, options)` | The filled LaTeX source |
| `latex::escape(text)` | A text escaped for LaTeX, as the engine writes values |
| `format::number`, `format::money`, `format::date` | The formatting rules used by all engines |
| `check_asset_name(name)` | The rule for plain relative names: asset names of the Typst engine, names passed to `image()` in DOCX and ODT, and entry names of DOCX and ODT archives |
| `is_font_name(name)` | Whether an asset counts as a font by its name |

The module `minidocx` writes small DOCX files from paragraphs and tables. The tests and
`build_docx_templates` use it. It is not a general DOCX writer.

### Cargo features

| Feature | Default | Effect |
|---|---|---|
| `bundled-fonts` | on | Typst's fonts in the binary: Libertinus Serif, New Computer Modern, DejaVu Sans Mono |
| `docx-pdf` | off | `docx::to_pdf`, DOCX to PDF in pure Rust through `office2pdf` (layout by Typst) |

Without `bundled-fonts` the Typst engine has only the fonts passed as assets.

## The Typst engine

The template is plain Typst (0.15). It sees a virtual project and nothing else:

| Path | Content |
|---|---|
| `/main.typ` | The template |
| `/data.json` | The data |
| `/i3cm.typ` | The helper module |
| `/<name>` | Every asset under its name, for example `/logo.png` or `/parts/header.typ` |

### The helper module

Import it with `#import "/i3cm.typ": *` or name what you need.

| Name | Meaning |
|---|---|
| `data` | The data, the same as `json("/data.json")` |
| `locale` | `Options::locale` as a string |
| `today` | `Options::today` as a string (`YYYY-MM-DD`) |
| `number(value, decimals: 2, locale: locale)` | A number as a string, for example `1.234,50` |
| `money(value, currency: "EUR", locale: locale)` | An amount as a string, for example `1.216,00 €` |
| `date(iso, style: "short", locale: locale)` | A date as a string; `style` is `"short"` or `"long"` |

```typst
#import "/i3cm.typ": data, money, date

Invoice #data.invoice.number of #date(data.invoice.date)

#table(columns: 2,
  ..data.items.map(it => (it.text, money(it.total))).flatten())

#if "note" in data [#data.note]
```

Values from the data are Typst values. A string stays text even when it looks like markup
or code. `datetime.today()` returns `Options::today`.

### Assets and fonts

- An asset is addressed by its name: `image("logo.png")`.
- A name is a plain relative path such as `logo.png` or `fonts/Brand.otf`: at most 255
  bytes, segments separated by `/`, no leading `/`, no empty, `.` or `..` segment, no
  backslash, no control characters. Anything else is `template.bad_asset`.
- An asset whose name ends in `.typ` is a source file and can be imported or included. It
  must be UTF-8.
- An asset whose name ends in `.otf`, `.ttf`, `.ttc` or `.otc` (any case) is loaded as a
  font and is then available by its family name in `set text(font: …)`. A font file that
  does not parse is refused with `template.bad_font`.
- The names `main.typ`, `data.json` and `i3cm.typ` are reserved (`template.bad_asset`).
  So is `factur-x.xml`, in any case.
- An asset whose content is WebAssembly is refused, whatever its name
  (`template.bad_asset`).

### What is refused

- Packages: `#import "@preview/…"` fails with a compile error. This is by design.
- Plugins: `plugin` is replaced by `none` in the standard library, also as `std.plugin`. A
  template cannot call it at all, not even with bytes it builds itself; a call fails at
  compile time (`template.compile_failed`). As a second layer, an asset
  whose content starts with the WebAssembly signature (`\0asm`) is refused before
  compilation, whatever it is called, and reading a file ending in `.wasm` (any case) is
  denied.
- Files outside the virtual project: there are none. `read("/etc/passwd")` is a compile
  error (`file not found`).
- Templates larger than `Limits::max_template_bytes` (`template.too_large`; checked by
  `render`, `render_text` and `count_images`).
- Documents with more pages than `Limits::max_pages` (`template.too_many_pages`).
- Attachments: a template that calls `pdf.attach` is refused with `template.attachment`,
  by `render`, `render_text` and `count_images` alike. See
  [E-invoices](#e-invoices-factur-x--zugferd).

### PDF standards

`Options::pdf_standard` selects a standard. Accepted values, case-insensitive: `a-1b`,
`a-2b`, `a-2u`, `a-2a`, `a-3b`, `a-3u`, `a-3a`, `a-4`, `ua-1`. `None` writes a plain PDF.
An unknown name is `template.bad_option`. If the export fails, for example because the
document does not meet the standard, the error is `template.pdf_failed`.

With an e-invoice the only accepted standard is `a-3b`, also in any case here. The module
`tpl` is stricter about spelling: its check of an edition compares the edition's `pdfStandard`
exactly, in lower case (see [MODULE.md](MODULE.md)).

The PDF's timestamp is `Options::today` and its document identifier is fixed, so the output
is reproducible.

Sample outputs were checked with a PDF/A validator: a letter written as PDF/A-3b and as
PDF/A-2b was found compliant. See
[Validating the PDF](#validating-the-pdf) for the tool, the samples and what this does
and does not show.

### Errors

Compile errors come back as `template.compile_failed`. The description has one line per
error in the form `file:line:column: message`, with Typst's hints appended as
`(hint: …)`:

```
main.typ:2:2: unknown variable: data
```

`Rendered::warnings` uses the same line format.

| Error id | Cause |
|---|---|
| `template.compile_failed` | Typst reported errors |
| `template.pdf_failed` | PDF export failed, for example a violated PDF standard |
| `template.too_large` | Template larger than `max_template_bytes` |
| `template.too_many_pages` | More pages than `max_pages` |
| `template.bad_option` | `today` is not a date, or unknown PDF standard; with an e-invoice, a standard other than `a-3b` |
| `template.attachment` | The template attaches files (`pdf.attach`) |
| `template.bad_asset` | Reserved or invalid asset name, a `.typ` asset that is not UTF-8, or a WebAssembly asset |
| `template.bad_font` | A font asset that is not a font |

A render with an e-invoice can also give the ids `einvoice.…`; see the errors in
[E-invoices](#e-invoices-factur-x--zugferd).

## The DOCX tag language

The template is a normal `.docx`. Tags are written as text in the document. The syntax is
Jinja, evaluated by MiniJinja, and follows a subset of docxtpl's conventions.

Tags are processed in the document body, headers, footers, footnotes and endnotes
(`word/document.xml`, `word/headerN.xml`, `word/footerN.xml`, `word/footnotes.xml`,
`word/endnotes.xml`). All other parts of the archive are copied unchanged. A template may
have at most 64 template parts (document, headers, footers, footnotes, endnotes), counted
whether or not they carry tags.

Tags are evaluated only in document text (the `w:t` elements). `{{` or `{%` in an
attribute, an XML comment or any other place passes through literally.

### Placeholders

```
Dear {{ customer.name }},
```

- The value is escaped (`&`, `<`, `>`, `"`, `'`). Data cannot inject markup or further
  tags. Values are always escaped; only `image()` writes markup. The filters `safe`,
  `escape` and `e` do not exist, and using one is `docx.render_failed`.
- A newline in the value becomes a line break, a tab becomes a tab. Carriage returns and
  characters that XML does not allow are dropped.
- `null` prints nothing.
- The formatting of the place where the tag starts applies to the value.

Word often splits a tag over several runs (spell checking, formatting changes). The engine
joins such a tag before rendering; the tag takes the formatting of the run where it starts.
A tag must open and close in the same paragraph, otherwise `docx.unclosed_tag`.

Inside a tag, typographic quotes (`„ “ ” « » ‚ ‘ ’`) are read as plain quotes and
non-breaking spaces as spaces. Word's autocorrect therefore does not break a tag.

### Control flow inside a paragraph

```
Total{% if vip %} (VIP price){% endif %}: {{ total|money }}
{% for tag in tags %}{{ tag }}{% if not loop.last %}, {% endif %}{% endfor %}
```

An inline `{% for %}` or `{% if %}` should end in the paragraph where it starts. If a block
cuts the document structure apart, the filled part is no longer well-formed XML and `fill`
returns `docx.broken_structure` instead of a broken file.

Jinja comments (`{# … #}`) are not supported. `{#` is ordinary text and is printed as it
stands.

### Whole paragraphs: `{%p … %}`

A paragraph that contains `{%p … %}` is removed and replaced by the plain tag. Use it to
repeat or drop whole paragraphs:

```
{%p if discount %}
We grant {{ discount.percent }} % discount until {{ discount.until|date }}.
{%p endif %}
```

Any other text in a paragraph with a `{%p … %}` tag is dropped with the paragraph.

The only paragraph of a table cell is never removed, because a cell must keep one
paragraph. A tag there is evaluated inline. Text in nested paragraphs (text boxes) does not
count for the paragraph around them.

### Whole table rows: `{%tr … %}`

A table row that contains `{%tr … %}` in any cell is removed and replaced by the plain
tag. Use it for one row per item:

| Pos. | Text | Amount |
|---|---|---|
| `{%tr for i in items %}` | | |
| `{{ loop.index }}` | `{{ i.text }}` | `{{ i.sum\|money }}` |
| `{%tr endfor %}` | | |

An empty list leaves no row behind. A `{%tr … %}` tag inside a nested table acts on the
row of the nested table, not on the outer row.

The whitespace-control forms `{%-p … %}` and `{%-tr … %}` work the same way and keep
their `-`.

### Automatic lifting

A paragraph or table row whose only text is a single `{% … %}` tag is treated as if the
tag had been written with `p` or `tr`. So `{% for i in items %}` alone in a row, or
`{% endif %}` alone in a paragraph, works and leaves no empty row or paragraph. This does
not apply to a tag that starts with `{%-`, and not to the only paragraph of a table cell.
For a row, text in nested tables does not count.

If lifting removes every paragraph of a table cell, the cell gets one empty paragraph, so
the table stays valid.

### Filters

| Filter | Arguments | Example | Result (`de-DE`) |
|---|---|---|---|
| `money` | currency code, default `"EUR"` | `{{ 1234.5\|money }}`, `{{ a\|money("USD") }}` | `1.234,50 €`, `1.234,50 $` |
| `number` | decimals, `0` to `10`, default `2` | `{{ 2.25\|number(1) }}` | `2,3` |
| `date` | `"short"` (default) or `"long"` | `{{ d\|date("long") }}` | `29. November 2026` |

`money` and `number` accept numbers and numeric strings (`"12.5"`). `date` takes a string
that starts with exactly `YYYY-MM-DD` (four, two and two digits) and is a real calendar
date. Anything else is a render error, and so is `number` with more than 10 decimals.
MiniJinja's built-in filters, tests and functions are available as well, except the
filters `safe`, `escape` and `e`.

### Variables and macros

Inline assignment works: `{% set total = net + tax %}`. Block assignment
(`{% set x %}…{% endset %}`) and macros (`{% macro %}`) are not supported for output: their
result is text that is already escaped and gets escaped again when printed, so `&` would
appear as `&amp;` in the document.

### Images

```
{{ image("logo.png") }}
{{ image("logo.png", width_mm=40) }}
{{ image("logo.png", width_mm=40, height_mm=12) }}
```

`image(name, width_mm=…, height_mm=…)` places the asset `name` inline.

- With one of `width_mm` and `height_mm`, the other follows from the aspect ratio.
- With neither, the size is the pixel size at 96 dpi.
- A given size must be above 0 and at most 2000 mm, otherwise the render fails. A computed
  size is scaled down to fit 2000 mm.
- PNG, JPEG and GIF are supported. The type is detected from the content.
- The name must be a plain relative path, as for Typst assets. An invalid or unknown name
  is a render error.
- A document may call `image()` at most 500 times.
- An asset used several times is stored once in the output. Media file names never collide
  with files the template already contains.
- Images work in the body, headers, footers, footnotes and endnotes.

### Context variables

The template sees:

- every top-level key of the data object, for example `customer`, `items`;
- `data`: the whole data value (useful when a key is not a valid name, or when the data is
  not an object);
- `today`: `Options::today`;
- `locale`: `Options::locale`.

These three names always win over top-level keys of the same name. Such keys stay readable
as `data.today`, `data.locale` and `data.data`.

### Undefined values

- Printing an undefined value is an error: `{{ customer.nmae }}` fails with
  `docx.render_failed` and names the tag.
- Testing it is not: `{% if fax %}Fax {{ fax }}{% endif %}` prints nothing when `fax` is
  missing.

### No includes

`{% include %}`, `{% import %}` and `{% extends %}` are errors. A template is one document.

### Checking a template

`docx::check(template, options)` reads the archive, joins the tags and parses every part
without rendering. It reports unclosed tags and syntax errors, such as a `{% for %}`
without `{% endfor %}`. On success it returns the names of the parts that contain tags in
their text; braces in attributes or comments do not count. It does not need data and
therefore cannot find misspelled names.

`check` and `fill` apply the archive limits of `options.limits` before they parse anything.
`body_text` always uses the default limits.

### Errors

A description that concerns one part starts with the part name, for example
`word/document.xml: …`. Errors about the archive as a whole do not: not a ZIP archive, the
size limit, an entry that occurs twice. Render errors quote the tag in which they
occurred.

| Error id | Cause |
|---|---|
| `docx.bad_archive` | Not a ZIP archive; `word/document.xml` is missing; an entry occurs twice, has a name that is not a plain relative path, or is not text, a picture or a font; an XML part (`.xml`, `.rels`, `.rdf`) whose extension is not lower case |
| `docx.external_link` | The template refers to something outside the package; see [What a template may contain](#what-a-template-may-contain) |
| `docx.too_large` | Template, an entry, the entry count, the unpacked total, the number of template parts, a filled part or the filled total exceeds a limit |
| `docx.bad_xml` | A part is not well-formed UTF-8 XML, contains a DTD, an unknown entity or a reference to a character XML does not allow, or nests elements deeper than 256; or a relationship id needed for an image is already taken |
| `docx.unclosed_tag` | A tag does not close in its paragraph |
| `docx.render_failed` | Syntax error, undefined value, filter or `image()` error, fuel exhausted |
| `docx.broken_structure` | The filled part is not well-formed: a block spans structural boundaries |
| `docx.write_failed` | Writing the output archive failed |
| `docx.pdf_failed` | `docx::to_pdf` failed |

### What a template may contain

A filled document is later opened by an office program. A template must not lead that
program to read or fetch anything else. So the engine checks the whole package before it
fills, for DOCX and for ODT. The rules are allow-lists.

The package may hold:

- XML parts (`.xml`, `.rels`, `.rdf`), with the extension in lower case;
- pictures: `.png`, `.jpg`, `.jpeg`, `.gif`, `.bmp`, `.tif`, `.tiff`, `.emf`, `.wmf`;
- fonts: `.odttf`, `.ttf`, `.otf`;
- in ODT also `mimetype`, `layout-cache` and the entries under `ObjectReplacements/`.

Pictures and fonts may have their extension in any case.

Every other entry is `docx.bad_archive`: a file without an allowed extension, SVG
pictures, macros (`.xba`, `.xlb`, `vbaProject.bin`), OLE objects and other binary
embeddings (`.bin`), embedded office files such as `.docx`. So is an entry that occurs twice, and an ODT whose `mimetype` is not
that of a text document.

An embedded OpenDocument object that is stored as XML (`Object 1/content.xml` and so on)
is not refused by this list. Its parts are XML and are checked like all other parts.

A DOCX template is refused with `docx.external_link` if

- a relationship that is not external points out of the package. The target is resolved
  against the folder of its part and may have no scheme, backslash or `%`;
- the main document is not `word/document.xml`;
- an external relationship is not of the hyperlink type, or its id is used by an element
  other than a hyperlink (`hyperlink`, `hlinkClick`, `hlinkHover`);
- any part contains `altChunk`, `attachedTemplate`, `subDoc` or `mailMerge`;
- an attribute `src`, `href`, `url` or `link` outside a hyperlink holds an address (a value
  with `:`, `//` or a backslash);
- it has a field of the type `INCLUDEPICTURE`, `INCLUDETEXT`, `INCLUDE`, `LINK`, `DDE`,
  `DDEAUTO` or `IMPORT`. The type is the first word of the field's instruction, wherever
  the instruction is written and however it is split.

An ODT template is refused with `docx.external_link` if

- a link attribute (`href`, `image-data`, `target-location`, `datasource`, `data-source`,
  `src`, `url`, `database-name`, with any prefix) does not name an existing entry under
  `Pictures/`, `ObjectReplacements/` or an embedded object `Object N`. A leading `./` is
  allowed; `%`, `?`, `#`, `:`, `&` and backslashes are not;
- it has an element of dynamic data exchange (DDE);
- it has `meta:template` in a part other than a `meta.xml`, with or without a link.

Hyperlinks may point anywhere: external hyperlink relationships in DOCX, `text:a` and
`draw:a` in ODT. In ODT, `meta:template` in a `meta.xml` is accepted and removed from the
filled document.

In practice: embed pictures instead of linking them, save vector pictures as EMF or as
PNG, and remove fields that include files, an attached document template, mail merge
settings, macros and OLE objects. [SECURITY.md](SECURITY.md) has the rules in full.

### ODT templates

`odt::fill`, `odt::check` and `odt::body_text` do for OpenDocument text what the `docx`
functions do for Word documents. The tag language is the same: `{{ … }}`, `{% … %}`,
`{%p … %}`, `{%tr … %}`, the filters and `image()`. What differs is the file format:

- Tags are evaluated in `content.xml` and in `styles.xml`, where headers and footers
  live. All other entries are copied unchanged.
- Document text lies directly in `text:p`, `text:h`, `text:span` and `text:a`. Tags are
  evaluated only there. A tag split over several spans is merged, as with Word's runs.
- In a printed value, a line feed becomes `text:line-break` and a tab `text:tab`. Spaces
  are kept. A space at the start or at the end of the value, after another space or after
  a line feed is written as `text:s`; ODF would drop it otherwise.
- `{%p … %}` works on `text:p` and `text:h`, `{%tr … %}` on `table:table-row`.
- `image()` writes an inline `draw:frame`, anchored as a character, with its size in
  millimetres. The file goes to `Pictures/` and is listed in `META-INF/manifest.xml`.
- In the output, the entry `mimetype` stays first and uncompressed, as the format asks.
- What the package may hold and refer to is described in
  [What a template may contain](#what-a-template-may-contain).
- An archive without `content.xml`, or with another `mimetype` than that of an
  OpenDocument text, is `docx.bad_archive`.
- `meta:template` is removed from every `meta.xml`.

The errors share the ids of the DOCX engine (`docx.…`), also for ODT files. The limits are
the same.

There is no ODT to PDF in the library. The worker `templates-office` does it with
LibreOffice.

### DOCX to PDF

With the feature `docx-pdf`, `docx::to_pdf(docx, fonts, pdf_a)` converts a DOCX to PDF in
pure Rust. `fonts` is a list of font files; fonts named by the document must be among them
or among Typst's bundled fonts. `pdf_a = true` writes PDF/A-2b. The layout is close to
Word's for letters and invoices, not identical.

The other way from DOCX to PDF is LibreOffice. It is not part of the library; see
[The worker `templates-office`](#the-worker-templates-office).

## LaTeX templates

A LaTeX template is a whole `.tex` document, from `\documentclass` to `\end{document}`,
with placeholders. `latex::fill(template, data, assets, options)` fills it and returns the
LaTeX source of the document. Turning that source into a PDF is not part of the library:
the worker `templates-latex` runs pdfLaTeX on it. Code: `src/latex.rs`; tests:
`tests/latex.rs`.

The tag language is the one of the DOCX and ODT engines (Jinja, evaluated by MiniJinja),
with another spelling, so that the tags do not clash with LaTeX:

| Tag | Use |
|---|---|
| `\VAR{ customer.name }` | prints a value |
| `\BLOCK{ for item in items }` … `\BLOCK{ endfor }` | loops and conditions (`if`, `elif`, `else`, `endif`, `set`) |
| `\COMMENT{ … }` | a comment of the template; nothing is written |

```latex
\BLOCK{ for it in items }
\VAR{it.pos} & \VAR{it.text} & \VAR{it.total | money(invoice.currency)} \\
\BLOCK{ endfor }
```

- A tag ends at the first `}`. So no tag may contain a `}`.
- The engine does not read LaTeX. A tag inside a LaTeX comment (`% \VAR{x}`) is still
  evaluated. Use `\COMMENT{…}` to comment out a tag.
- A template must be UTF-8 and contain `\documentclass` (`latex.bad_template`).
- The filters `money`, `number` and `date` are those of the other engines, with the same
  locale rules. The filters `safe`, `escape` and `e` do not exist.
- The context is the same as in DOCX: the keys of the data, plus `data`, `today` and
  `locale`.
- Printing a missing value is an error (`latex.render_failed`); test with `is defined` or
  use `default`. A value that is none prints nothing.

### Escaping

Every printed value is escaped for LaTeX, so data never become commands. The rules, as in
`latex::escape`:

| In the value | Written |
|---|---|
| start of every value that is not empty | `{}` first. So a value never becomes the optional argument (`[…]`) or the star of the command before it, such as `\\` or `\item` |
| `\` | `\textbackslash{}` |
| `{` `}` | `\{` `\}` |
| `#` `$` `%` `&` `_` | `\#` `\$` `\%` `\&` `\_` |
| `~` `^` | `\textasciitilde{}` `\textasciicircum{}` |
| `<` `>` `\|` | `\textless{}` `\textgreater{}` `\textbar{}` |
| `"` | `\textquotedbl{}` |
| `[` `]` | `{[}` `{]}` |
| no-break space (U+00A0) | `~` |
| narrow no-break space (U+202F) | `\,` |
| line ends inside the value: LF, CR LF, CR, U+2028, U+2029, U+0085 | `\newline{}`; several in a row give one |
| line ends at the start or the end of the value | dropped (a `\newline` at the start of a paragraph is an error in TeX) |
| tab | a space |
| invisible characters: U+200B to U+200D, U+2060, U+FEFF, soft hyphen (U+00AD) | dropped |
| other control characters | dropped |

A value that is empty, that holds only line ends, or that holds only characters that are
dropped gives nothing, not even `{}`. The result of a filter is escaped like any value. There is no way to print a value unescaped.

Characters pdfLaTeX cannot typeset pass the escaping and fail later, when TeX runs. An
emoji in the data, for example, ends the job with `latex.compile_failed`.

### Images

`\VAR{image("logo.png", width_mm=40)}` places an asset with `\includegraphics`. It is the
only output that is not escaped.

- The name must be an asset, a plain relative path of letters, digits, `.`, `_`, `-` and
  `/`. No segment may start with a dot, and the name may not start with `main.` (TeX's own
  files).
- The type must be PNG, JPEG or PDF (`.png`, `.jpg`, `.jpeg`, `.pdf`).
- `width_mm` and `height_mm` are optional, above 0 and at most 2000. With both, the
  picture is stretched to that size; with one, the aspect ratio is kept.
- The template loads `graphicx` itself.

### PDF standards

`Options::pdf_standard` may be `a-2b` or `a-3b` (any case) or `None`. Any other value is
`template.bad_option`; so is an e-invoice, which only the Typst engine embeds.

For PDF/A the engine puts `\DocumentMetadata{pdfstandard=…, lang=…}` before the
template. `lang` is the language part of the locale (`de` for `de-DE`). It is `de` when
that part is empty or not made of ASCII letters. A template may not contain
`\DocumentMetadata` itself: the word `DocumentMetadata` in the template, or in the filled
source, is `latex.bad_template`. A template could still build the command while TeX runs.
So the worker also looks at the result: a PDF that does not carry the PDF/A mark that
was asked for is refused with `latex.pdf_standard`.

### Limits and errors

The template may be at most `Limits::max_template_bytes`, the filled source at most
`Limits::max_part_bytes` (`latex.too_large`). Loops are bounded by `Limits::jinja_fuel`.

| Error id | Cause |
|---|---|
| `latex.bad_template` | Not UTF-8, no `\documentclass`, or the template sets `\DocumentMetadata` |
| `latex.render_failed` | Syntax error in a tag, undefined value, filter or `image()` error, fuel exhausted. The description names the line and quotes it |
| `latex.too_large` | Template, filled source, the files carried between the passes, or the PDF exceeds a limit |
| `template.bad_option` | A PDF standard other than `a-2b` or `a-3b`, or an e-invoice |
| `latex.bad_asset` | Worker: a picture asset is named like TeX's own files (`main.…`) or a segment starts with a dot |
| `latex.compile_failed` | Worker: pdfLaTeX stopped or wrote no PDF. The description carries only TeX's first error message, at most 200 characters |
| `latex.timeout` | Worker: a pass did not finish within 60 seconds |
| `latex.pdf_standard` | Worker: the PDF is not marked with the PDF/A part that was asked for |
| `latex.tool_error` | Worker: the host could not run the tool or fetch a file |

### Examples

`examples/latex/letter.tex` and `examples/latex/invoice.tex` are the letter and the
invoice of the other engines, with `examples/data/letter.json` and
`examples/data/invoice.json`. They use `babel`, `lmodern`, `graphicx`, `geometry` and
`fancyhdr`; the invoice also `tabularx` and `booktabs`. The test `the_examples_fill` fills
both.

## E-invoices (Factur-X / ZUGFeRD)

The Typst engine can embed an electronic invoice in the PDF it writes. The invoice follows
EN 16931 in the syntax UN/CEFACT CII D16B and is embedded as Factur-X 1.0 (ZUGFeRD 2.x).
The picture and the XML come from the same data: the engine reads the invoice from the
data, checks it, computes every amount, hands the data with the computed amounts to the
template and writes the XML from them. Code: `src/einvoice.rs`; tests: `tests/einvoice.rs`.

Set `Options::e_invoice` to a profile:

| Profile | Value | What it leaves out |
|---|---|---|
| EN16931 | `factur-x-en16931` | nothing |
| BASIC | `factur-x-basic` | the seller's `contact`, `lines[].sellerId`, `lines[].description`, `payment.accountName`, `payment.bic` |

Any other value is `einvoice.bad_profile`. The fields BASIC leaves out may still be in the
data and can be shown by the template; they are only not written to the XML.

Only the Typst engine embeds an e-invoice, and only in PDF/A-3b. With a profile set, the
PDF is written as `a-3b`; `Options::pdf_standard` may be `None` or `a-3b` (in any case),
anything else is `template.bad_option`. There is no XRechnung syntax (UBL or plain CII without PDF), and
nothing is sent anywhere: the result is a PDF.

### The data

The data of the template must hold an invoice in this fixed form. Other keys are left
alone and reach the template unchanged (the example uses `lines[].unitName`).

```json
{ "invoice": { "number": "R-2026-0815", "date": "2026-11-29", "currency": "EUR",
               "type": "380", "dueDate": "2026-12-13", "paymentTerms": "…",
               "period": { "start": "2026-11-01", "end": "2026-11-30" },
               "deliveryDate": "2026-11-30", "buyerReference": "…", "orderReference": "…",
               "note": "…", "exemptionReasons": { "E": "…" } },
  "seller": { "name": "…", "street": "…", "postcode": "…", "city": "…", "country": "DE",
              "id": "…", "vatId": "DE123456789", "taxNumber": "…", "registration": "HRB …",
              "email": "…", "contact": { "name": "…", "phone": "…", "email": "…" } },
  "buyer":  { "name": "…", "street": "…", "postcode": "…", "city": "…", "country": "DE",
              "vatId": "…", "number": "…", "email": "…" },
  "payment": { "means": "58", "iban": "…", "bic": "…", "accountName": "…" },
  "lines": [ { "id": "1", "name": "…", "description": "…", "sellerId": "…",
               "quantity": 4, "unit": "H87", "unitPrice": 62.5,
               "vatCategory": "S", "vatRate": 19 } ] }
```

`invoice` (required):

| Field | | Rule |
|---|---|---|
| `number` | required | identifier |
| `date` | required | `YYYY-MM-DD`, a calendar date, exactly ten characters |
| `currency` | required | currency code of ISO 4217, checked against the code list (BR-CL-03) |
| `type` | optional, default `380` | `380` invoice, `381` credit note, `384`, `389` or `326` |
| `dueDate` | optional | date |
| `paymentTerms` | optional | text |
| `period` | optional | object with `start` and `end`, both required dates; the end may not lie before the start |
| `deliveryDate` | optional | date |
| `buyerReference`, `orderReference` | optional | identifier |
| `note` | optional | text |
| `exemptionReasons` | optional | object: a text per VAT category. Every key must be one of `S`, `Z`, `E`, `AE`, `G`, `O`; another key is refused. Reasons are written to the XML only for `E`, `AE`, `G` and `O` |

`seller` and `buyer` (both required):

| Field | | Rule |
|---|---|---|
| `name` | required | text |
| `country` | required | country code of ISO 3166-1, checked against the code list (BR-CL-14) |
| `street`, `postcode`, `city` | optional | text |
| `vatId` | optional | VAT identifier: 4 to 20 ASCII letters and digits, the first two capital letters; white space is removed. The first two letters are not compared with `country` |
| `email` | optional | text |
| `id` | optional, seller only | identifier of the seller (BT-29), written as `ram:ID` of the seller |
| `taxNumber`, `registration` | optional, seller only | identifier |
| `contact` | optional, seller only | object with `name`, `phone`, `email`, all optional |
| `number` | optional, buyer only | identifier: the buyer's number at the seller |

`payment` (optional):

| Field | | Rule |
|---|---|---|
| `means` | optional, default `58` | payment means code (UNTDID 4461): `10`, `30`, `42`, `48`, `57` or `58` |
| `iban` | required for `30`, `42` and `58`, and whenever `bic` or `accountName` is given | 5 to 34 letters and digits; white space is removed |
| `bic`, `accountName` | optional | identifier |

An account is named by its IBAN. A `bic` or an `accountName` without an `iban`, or one of
the means `30`, `42`, `58` without it, gives `einvoice.missing`. The account is written to
the XML only when there is an IBAN. The means `10`, `48` and `57` need no account:
`{"means": "10"}` is a complete payment.

`lines` (required, 1 to 1000 entries):

| Field | | Rule |
|---|---|---|
| `name` | required | text |
| `quantity` | required | number; may be negative (a returned item) |
| `unit` | required | unit code of UN/ECE Recommendations 20 and 21, checked against the code list (BR-CL-23), for example `C62`, `H87`, `HUR`, `DAY`, `LS` |
| `unitPrice` | required | net price, number, not negative |
| `vatRate` | required | percent, 0 to 100; above 0 for `S`, exactly 0 for `Z`, `E`, `AE`, `G`, `O` |
| `vatCategory` | optional, default `S` | `S` standard rate, `Z` zero rate, `E` exempt, `AE` reverse charge, `G` export outside the EU, `O` not subject to VAT |
| `id` | optional, default the position from 1 | identifier |
| `sellerId` | optional | identifier |
| `description` | optional | text |

The VAT category `K` (intra-community supply) is refused for now: it needs a delivery
address, which the engine does not write.

Category `O` (not subject to VAT) follows the rules BR-O:

- It stands alone. An invoice with `O` has no line of another category.
- `invoice.exemptionReasons.O` is required.
- `vatRate` is 0 in the data. The XML carries no rate for `O`.
- The VAT identifiers of seller and buyer are left out of the XML, even if the data give
  them.
- The seller is therefore named by `id` or `registration`; one of them is required.

Texts are trimmed, at most 1000 characters long and may hold no control characters except
line feeds, and no character XML forbids. An identifier is a text on one line of at most
200 characters. The identifiers are `invoice.number`, `invoice.buyerReference`,
`invoice.orderReference`, `seller.id`, `seller.taxNumber`, `seller.registration`,
`buyer.number`, `payment.bic`, `payment.accountName`, `lines[].id` and
`lines[].sellerId`. A blank text counts as absent: a required field
that is blank gives `einvoice.missing`. A JSON number is accepted for a text field and is
written as its text.

A number may be given as a JSON number or as a text. It is a decimal number with at most
6 decimals and an absolute value of at most 10^12; exponent notation is refused. A line
total beyond that bound is refused too.

A JSON number with more than 15 significant digits is refused. JSON numbers arrive as
binary floating point, and beyond 15 digits the decimal the sender meant may already be
lost. Send such amounts as text: `"unitPrice": "1234567890.123456"`.

The invoice totals are bounded more tightly: net and gross may not exceed 10^11. The
picture shows the totals as numbers of the template, which are binary floating point;
below that bound their cents are exact.

Currency, country and unit codes are checked against the code lists of the EN 16931
validation artefacts for CII, release 1.3.17 (`src/einvoice_codes.rs`). A code that is not
on its list is `einvoice.bad_data`.

### What the engine computes

The amounts are computed, not taken from the data; the one exception is the VAT booked from
gross prices (below). The engine adds them to the data the template sees, all as numbers:

- `lines[i].total`: quantity times unit price;
- `totals.net`: the sum of the line totals;
- `totals.taxes`: one entry per VAT category and rate, with `category`, `rate`, `base`
  (the sum of the line totals of that category and rate) and `amount` (the VAT);
- `totals.tax`: the sum of the VAT amounts;
- `totals.gross`: net plus tax;
- `totals.due`: equal to `gross`.

The same values go into the XML. If the data already give `lines[i].total`, or `totals`
with `net`, `tax`, `gross` or `due`, each given amount must agree with the computed one
after rounding to two decimals. Otherwise the error is `einvoice.amount_mismatch`, which
names the field, the given and the computed amount. Leave the amounts out of the data,
except for the VAT booked from gross prices.

**VAT booked from gross prices.** A seller who prices gross takes the VAT out of the gross
sum of each rate, and that amount may lie one cent from base times rate: 15.00 at 19 % is
booked as 12.61 net and 2.39 VAT, while 12.61 times 19 % gives 2.40. The data may then give
the booked VAT in `totals.taxes`:

```json
"totals": { "taxes": [
  { "category": "S", "rate": "19.00", "base": "12.61", "amount": "2.39" }
] }
```

- one entry for each VAT category and rate of the lines, in any order, none twice and none
  other; otherwise `einvoice.amount_mismatch` (a pair of the lines twice: `einvoice.bad_data`);
- `rate` and `amount` are required in each entry; `category` defaults to `S`, as at the
  lines; an empty list gives nothing;
- `base`, if given, has at most two decimals and must agree with the computed base;
- `amount`, at most two decimals: for the standard-rated category `S` it may lie at most
  0.01 from base times rate rounded to two decimals and never has the opposite sign of the base (a returned line
  makes a negative base); a category without VAT, and a base of 0, keep 0. Otherwise
  `einvoice.amount_mismatch`;
- the invoice then carries these amounts, in the XML as well, and `totals.tax`,
  `totals.gross` and `totals.due` follow from them (12.61 + 2.39 = 15.00 in the example).

The bound fits VAT taken out of the gross sum of each rate. VAT taken out of each line and
summed can lie further off on many lines; such data are refused.

The validation rules of EN 16931 (BR-CO-17, BR-S-09) and XRechnung accept such an amount.
Numbers may be given as JSON numbers or as texts (`"2.39"`); texts avoid floating point.
Without `totals.taxes` the VAT is computed as below.

Arithmetic is decimal, in whole millionths, never in floating point. Each amount is
rounded once, from the exact product, to two decimals, half away from zero:

- a line total from quantity times price;
- the VAT of a category and rate from its base times the rate, unless the data give it in
  `totals.taxes` (see above). VAT is computed per category and rate on the summed base, not
  per line.

Sums add rounded amounts and are not rounded again. Example: 1216.00 at 19 % gives 231.04;
3 times 0.333333 gives 1.00.

### Rules enforced

Beyond the form of the data, these rules of EN 16931 are checked. A breach is
`einvoice.bad_data`, with the rule in the description.

| Rule | What is checked |
|---|---|
| BR-16 | An invoice has at least one line |
| BR-27 | The net price of a line is not negative |
| BR-CO-9 | A VAT identifier begins with two capital letters. Only this form is checked; the prefix is not compared with the party's `country` |
| BR-S-02, BR-Z-02, BR-E-02 | With category `S`, `Z` or `E` the seller has `vatId` or `taxNumber` |
| BR-AE-02 | With `AE` the seller has `vatId` or `taxNumber` and the buyer has `vatId` |
| BR-G-02 | With `G` the seller has `vatId` |
| BR-E-10, BR-AE-10, BR-G-10, BR-O-10 | With `E`, `AE`, `G` or `O`, `invoice.exemptionReasons` gives the reason for that category |
| BR-O-11 to BR-O-14 | Category `O` is not combined with another category in one invoice |
| BR-O-02, BR-O-05 | With `O`, the XML carries no VAT identifier of seller or buyer and no rate |
| BR-CO-26 | The seller has `id`, `registration` or `vatId`; with category `O`, `id` or `registration` |
| BR-50 | An account is named by its IBAN: see `payment` |
| BR-CL-03, BR-CL-14, BR-CL-23 | Currency, country and unit codes are on their code lists |
| BR-CO-25 | An amount due above 0 needs `dueDate` or `paymentTerms` |

Also refused: an invoice whose total or VAT is negative. Write a credit note (type `381`)
with positive amounts instead. A single line with a negative quantity is fine.

The engine does not check every rule of EN 16931. Use the validators below for that.

### Limits

Not supported, and not written to the XML:

- allowances and charges on document level (BG-20, BG-21);
- allowances and charges on line level (BG-27, BG-28);
- a prepaid amount (BT-113): the amount due always equals the gross amount;
- a cash discount as structured data: it can only be stated as text in `paymentTerms`;
- the reference to a preceding invoice (BG-3), also for the types `381` and `384`;
- a price base quantity: `unitPrice` is the price of one unit;
- a payee different from the seller;
- a delivery address. This is why category `K` is refused.

Bounds: at most 1000 lines, line amounts up to 10^12, totals up to 10^11, texts of 1000
characters, identifiers of 200.

The post-processing of the PDF depends on the layout Typst writes. The crate therefore
pins `typst`, `typst-layout` and `typst-pdf` to exactly 0.15.1 in `Cargo.toml`. With
another layout the result would be `einvoice.pdf_layout`, not a damaged file.

### Templates

The template shows the invoice from `data`, including the computed `lines[i].total` and
`totals`. It does not attach anything itself:

- The engine appends the attachment of `factur-x.xml` to the template, with the
  relationship `alternative` and the media type `text/xml`.
- A template may not call `pdf.attach`, with or without an e-invoice. A document with any
  other attachment than the engine's own is refused with `template.attachment`. The rule
  holds in `render`, `render_text` and `count_images`.
- The asset name `factur-x.xml` is reserved, in any case (`template.bad_asset`). With an
  e-invoice the template can read the engine's file `/factur-x.xml`, but it cannot
  replace it.

After the export the engine adds the Factur-X schema and values to the XMP metadata of
the PDF and checks the structure of the result.

### Errors

| Error id | Cause |
|---|---|
| `einvoice.bad_profile` | The profile is not `factur-x-en16931` or `factur-x-basic` |
| `einvoice.missing` | A required field is missing; the description names it, for example `lines[0].unit` |
| `einvoice.bad_data` | A field has the wrong form or breaks one of the rules above |
| `einvoice.amount_mismatch` | An amount given in the data differs from the computed one |
| `einvoice.pdf_layout` | The PDF does not have the layout the post-processing expects. This is a fault of the renderer, not of the template |
| `template.attachment` | The template attaches files |
| `template.bad_option` | A PDF standard other than `a-3b` was asked together with an e-invoice |

### Example

`examples/typst/einvoice.typ` with `examples/data/einvoice.json` is an invoice with four
lines at two VAT rates. The tests in `tests/einvoice.rs` render it; the worker test
`worker/tests/task.rs` runs it as a job. From code:

```rust
let options = Options {
    today: "2026-11-29".into(),
    e_invoice: Some("factur-x-en16931".into()),
    ..Options::default()
};
let r = typst_engine::render(&template, &data, &assets, &options)?;
```

`einvoice::prepare(data, profile)` gives the data with the computed amounts and the XML
without rendering. `einvoice::check_pdf(pdf, profile)` checks the structure of a result.

### Validating

The XML can be validated with free tools. `tools/einvoice-check/check.py` checks each
given file against

- the Factur-X XSD of its profile. The script expects the schemas in the folders
  `facturx-en16931/` and `facturx-basic/`, as the `factur-x` Python package ships them;
- the EN 16931 Schematron for CII, as the compiled XSLT `EN16931-CII-validation.xslt` of
  the CEN validation artefacts (release `en16931-cii-1.3.17` was used).

It needs the Python packages `lxml` and `saxonche`. Neither the schemas nor the artefacts
are part of this repository.

```sh
python3 tools/einvoice-check/check.py --xsd-root <dir with the schema folders> \
  --xslt <EN16931-CII-validation.xslt> invoice.xml
```

The script prints each finding and ends with status 0 when every file passes. Schematron
findings flagged as warnings do not fail a file.

The test `external_validation` runs such a command over generated invoices. It is marked
`#[ignore]`, so a normal `cargo test` skips it. Run it on request, with the command in the
environment variable `I3CM_EINVOICE_CHECK`; the files are appended as arguments. Without
the variable the test fails.

```sh
I3CM_EINVOICE_CHECK="python3 tools/einvoice-check/check.py --xsd-root <dir> --xslt <xslt>" \
  cargo test --test einvoice -- --ignored
```

It covers nine cases, each in both profiles: the example; reverse charge (`AE`); a credit
note (`381`); parties with a country only; a line with a negative quantity; cash payment
(means `10`, no account); a seller named by `id` without `vatId` and `registration`; an
invoice not subject to VAT (`O`); and a rounding case with one line and payment means
`30`.

### Validating the PDF

The engine has one built-in check of the PDF, `check_pdf`. It is a check of the structure,
not of PDF/A conformance:

- the catalog has an output intent and exactly one associated file (`/AF`);
- that file specification is `factur-x.xml` with the relationship `Alternative`, and its
  embedded file has the type `text/xml`;
- it is the only embedded file in the name tree;
- the XMP metadata identify PDF/A part 3 (`pdfaid:part`) and carry the Factur-X extension
  schema (prefix `fx`) with file name, document type `INVOICE`, version `1.0` and the
  conformance level of the profile.

PDF/A conformance was checked on sample outputs with the free Mustang validator
(Mustang-CLI 2.26.0). It validates PDF/A with veraPDF and the embedded XML with the
Factur-X and EN 16931 Schematron. The Typst samples were produced by this code with Typst
0.15.1. The DOCX sample was filled by this code and converted to PDF/A-2b by LibreOffice
(the Collabora Online image; its version was not recorded). The LaTeX samples were filled
by this code and typeset by pdfLaTeX (TeX Live 2026, scheme `small`).

| Sample | Result |
|---|---|
| The e-invoice example, profile EN16931 | PDF/A-3b compliant, XML valid, valid overall |
| The e-invoice example, profile BASIC | PDF/A-3b compliant, XML valid, valid overall |
| A minimal invoice with VAT category `O` | PDF/A-3b compliant, XML valid, valid overall |
| A letter from a Typst template as PDF/A-3b | PDF/A compliant |
| A letter from a Typst template as PDF/A-2b | PDF/A compliant |
| A DOCX template to PDF/A-2b through LibreOffice | PDF/A compliant |
| A letter from a LaTeX template as PDF/A-2b | PDF/A compliant, no failed assertion |
| An invoice from a LaTeX template as PDF/A-3b | PDF/A compliant, no failed assertion |

- For the three e-invoices veraPDF reported no failed assertion.
- Each of the three XML files has one warning, `PEPPOL-EN16931-R008` ("no empty
  elements"), for `ApplicableHeaderTradeDelivery`. The CII schema requires that element,
  and it stays empty when the invoice has no delivery date.
- Mustang reports the documents without an e-invoice as "invalid" overall, only because
  they carry no e-invoice. Their PDF/A check passed.

This is a check of sample outputs with one version of one validator. It is not a
guarantee for every template. A template brings its own content, for example fonts and
images, and can still lead to a PDF that does not conform. `check_pdf` remains the only
check that runs with every render.

To repeat the check for your own templates, run Mustang-CLI on a result. The check
described here was run with Java 21 in a container without network:

```sh
java -jar <Mustang-CLI jar> --action validate --source <pdf>
```

## Locale formatting

The rules live in `src/format.rs` (DOCX filters) and `src/i3cm.typ` (Typst helpers). A test
compares the two.

Four locales are built in. The tag is matched without regard to case; `_` counts as `-`.
The language is the part before the first `-`, the region is the next part; anything after
that is ignored (`de-CH-1996` is Swiss German).

| Locale tag | Number | Money | Short date | Long date |
|---|---|---|---|---|
| `de`, `de-DE`, `de-AT`, other `de-*` | `1.234,50` | `1.234,50 €` | `29.11.2026` | `29. November 2026` |
| `de-CH` | `1'234.50` | `1'234.50 CHF` | `29.11.2026` | `29. November 2026` |
| `fr`, `fr-*` | `1 234,50` | `1 234,50 €` | `29/11/2026` | `29 novembre 2026` |
| everything else (`en`, `en-US`, `en-GB`, …) | `1,234.50` | `€1,234.50` | `11/29/2026` | `November 29, 2026` |

Details:

- Rounding is half away from zero on the shortest decimal form of the value, the one a
  person reads, not on its binary approximation: `1.005` gives `1,01`, `2.675` gives
  `2,68`, `1.004999999` gives `1,00`, `0.5` with zero decimals gives `1`.
- A value that rounds to zero carries no minus sign.
- `number` always prints exactly the requested decimals, at most 10. The DOCX filter and
  the Typst helper refuse more than 10; `format::number` clamps to 10.
- `money` uses two decimals, zero for `JPY`.
- Currency symbols: `EUR` €, `USD` $, `GBP` £, `JPY` ¥. `CHF` and every other code are
  printed as the code.
- Where the symbol follows the number, a no-break space (U+00A0) separates them. In the
  English pattern a negative amount is `-$5.50`.
- The French group separator is a narrow no-break space (U+202F).
- Dates are read from the first ten characters, which must be exactly `YYYY-MM-DD` in
  digits; a time after the date is ignored. There is no time zone handling and no weekday. Only real calendar dates are
  accepted (`2026-02-29` is refused), by the DOCX filter and the Typst helper alike.
- English dates use the US order for every non-German, non-French locale, including
  `en-GB`.

Templates should not format amounts themselves, and should not compute them. Take totals
from the data.

## Options and limits

```rust
pub struct Options {
    pub locale: String,               // default "de-DE"
    pub today: String,                // default "2026-01-01"
    pub pdf_standard: Option<String>, // default None; Typst engine only
    pub e_invoice: Option<String>,    // default None; Typst engine only
    pub limits: Limits,
}
```

`today` is the document date. The engines never read a clock, so the caller must set it.
The default is a fixed date, not the current day. Only the Typst engine validates it: a
`today` that is not a calendar date is `template.bad_option`. The DOCX engine passes the
string into the context as it is, and so does the ODT engine. The worker validates
`today` for all engines.

| `Limits` field | Default | Applies to |
|---|---|---|
| `max_template_bytes` | 32 MiB | Typst source; DOCX archive |
| `max_part_bytes` | 64 MiB | One unpacked entry of a DOCX archive; one filled part |
| `max_total_bytes` | 256 MiB | All unpacked entries of a DOCX archive; all filled parts together |
| `max_entries` | 2000 | Entries of a DOCX archive |
| `jinja_fuel` | 50 000 000 | Work of the tag engine per document part (roughly instructions) |
| `max_pages` | 2000 | Pages of a Typst document |

Fixed bounds, not configurable: 64 template parts per DOCX (document, headers, footers,
footnotes, endnotes), element nesting of 256 in a
DOCX part, 500 `image()` calls, image sides of 2000 mm, 10 decimals in `number`, asset
names of 255 bytes, a recursion limit of 64 in the tag engine.

The two workers do not use the defaults for the archive limits. They set
`max_template_bytes` to 16 MiB, `max_part_bytes` to 32 MiB and `max_total_bytes` to
64 MiB. The task cannot change them.

The limits bound a single document. They do not bound time or memory in general. The host
must add a time limit and a memory limit; see [SECURITY.md](SECURITY.md).

Errors are values of `Error { id, description, hint }`. `id` is stable, `description` says
what went wrong, `hint` names the next step where one is known.

## The worker component

`worker/` builds the library as a WebAssembly component for the world `worker` in
`worker/wit/worker.wit`. The component exports

```
run: func(task: string, inputs: list<input-ref>) -> result<output, error>
```

and imports a `host` interface. It reads inputs with `read-input`, hands the result over
with `write-output` and logs compiler warnings with `log`. It uses no tools and needs no
file system or network access.

### Task

The task is a JSON object:

| Field | Values | Default |
|---|---|---|
| `engine` | `"typst"`, `"docx"`, `"odt"`; any other value is `worker.bad_task` | `"typst"` |
| `output` | `"pdf"`, `"docx"`, `"odt"` | `"pdf"` for `typst`, `"docx"` for `docx`, `"odt"` for `odt` |
| `data` | any JSON value | `{}` |
| `locale` | locale tag | `"de-DE"` |
| `today` | `YYYY-MM-DD`, a real calendar date | required |
| `pdfStandard` | see [PDF standards](#pdf-standards) | none |
| `eInvoice` | `"factur-x-en16931"` or `"factur-x-basic"`; only with `typst` → `pdf`, else `worker.bad_task`. See [E-invoices](#e-invoices-factur-x--zugferd) | none |
| `name` | base name of the output file | `"document"` |

```json
{ "engine": "typst", "output": "pdf", "data": { "name": "Erika" },
  "locale": "de-DE", "today": "2026-11-29", "pdfStandard": "a-3b",
  "name": "invoice-R-2026-0815" }
```

Valid combinations are `typst` → `pdf`, `docx` → `docx` and `odt` → `odt`. `docx` → `pdf`
is valid only in a build with the feature `docx-pdf`. Any other combination is
`worker.bad_task`; `odt` → `pdf` belongs to the worker `templates-office`.

The default build has no `docx-pdf`. The module `tpl` sends `docx` → `pdf` documents to this
worker when the edition's `pdfRoute` is `worker`, and it accepts such an edition at
publication. A drone with the default build then fails each of these documents with
`worker.bad_task`. Use `pdfRoute` `worker` only with a worker built with `docx-pdf`.

For `docx` → `pdf`, `pdfStandard` may only be `"a-2b"` or absent; any other value is
`worker.bad_task`. Fonts for the conversion are the assets with a font name (`.otf`,
`.ttf`, `.ttc`, `.otc`, any case).

`today` is required and must be a valid date. A task without it, or with a value that is
not a calendar date, is `worker.bad_task`; the worker has no clock to fall back on.

### Inputs

- `template`: the template's content: Typst source, a DOCX file or an ODT file. Required; without it the
  error is `worker.bad_input`.
- Every other input is an asset. Its input name is the name the template uses, for example
  `logo.png` or `fonts/Brand.otf`.

### Outputs

- One file, `<name>.pdf`, `<name>.docx` or `<name>.odt`. Characters in `name` other than letters, digits,
  `-`, `_` and `.` are replaced by `_`. The name is cut to 100 characters and leading dots
  are removed; an empty result becomes `document`.
- Metrics: `bytes` (size of the file) and, for Typst, `pages`.
- `tool-version`, for example `templates 0.1.0, typst 0.15.1`.
- Errors carry the library's `id`, `description` and `hint`.

### Build

```sh
cd worker
cargo build --release --target wasm32-wasip2
# result: target/wasm32-wasip2/release/i3cm_worker_templates.wasm
```

| Build | Flags | Size | gzip |
|---|---|---|---|
| With bundled fonts (default) | none | 37 MB | 15 MB |
| Without bundled fonts | `--no-default-features` | 28 MB | 9 MB |
| With DOCX to PDF | `--features docx-pdf` | 47 MB | 18.5 MB |

Without bundled fonts, every Typst job must bring its fonts as assets.

## The worker `templates-office`

`worker-office/` builds a second component for the same world
(`worker-office/wit/worker.wit`). Its name is `templates-office`. It makes PDF from DOCX
and ODT templates with LibreOffice:

1. It fills the template with the data, with the same library call as the worker
   `templates` (`docx::fill` or `odt::fill`). A template error ends the job before
   LibreOffice is called.
2. It asks the host to run LibreOffice on the filled document, through the tool `soffice`.
3. It fetches the PDF, checks that it starts with `%PDF-` and hands it over.

The component does not contain LibreOffice. It calls the host functions `run-tool` and
`fetch-tool-file`; the drone maps the tool name `soffice` to a runner in a container with
LibreOffice. The command is written for the official `collabora/code` image. Because the
worker needs a tool, it runs only in a drone. It cannot run as a preview.

### Task, inputs, outputs

The task has the fields of the worker `templates` (see [Task](#task)), with these
differences:

| Field | Values | Default |
|---|---|---|
| `engine` | `"docx"` or `"odt"` | `"docx"` |
| `output` | only `"pdf"` | `"pdf"` |
| `pdfStandard` | `"a-1b"`, `"a-2b"`, `"a-3b"` | none: plain PDF |

Any other engine, output or standard is `worker.bad_task`. `today` is required and must be
a calendar date, as in the worker `templates`.

Inputs are `template` (the DOCX or ODT file) and the assets by name. Without `template` the error is
`worker.bad_input`.

The output is one file, `<name>.pdf`, with the same rule for `name` as in the worker
`templates`. The only metric is `bytes`. `tool-version` is `templates-office <version>,
LibreOffice`; it does not name the version of LibreOffice.

### The tool call

The worker places the filled document as `document.docx`, or `document.odt` for an ODT
template, in the working directory of the tool run and runs

```
/opt/collaboraoffice/program/soffice.bin
  -env:UserInstallation=file://{cwd}/profile
  --headless --norestore
  --convert-to pdf:writer_pdf_Export
  --outdir out
  document.docx
```

with a time limit of 120 seconds. Then it fetches `out/document.pdf`. For an ODT template
the last argument is `document.odt`; everything else is the same.

- `{cwd}` is a placeholder. The drone replaces it with the absolute working directory of
  the tool run. So LibreOffice keeps its profile inside that directory.
- The binary is `soffice.bin`, not `soffice`: in that image `soffice` is a shell script,
  and the image has no shell.
- With `pdfStandard`, the filter carries LibreOffice's option `SelectPdfVersion`: `1` for
  PDF/A-1b, `2` for PDF/A-2b, `3` for PDF/A-3b. For `a-2b` the argument is
  `pdf:writer_pdf_Export:{"SelectPdfVersion":{"type":"long","value":"2"}}`.

### Fonts

Assets with a font name (`.otf`, `.ttf`, `.ttc`, `.otc`, any case) are also placed in the
working directory, as `profile/user/fonts/<n>-<file name>`. `<n>` counts the font assets
from 0 and the file name is the last segment of the asset name: `fonts/Brand.otf` as the
first font becomes `0-Brand.otf`. So no two fonts share a file name. This is where LibreOffice is
expected to find user fonts of a profile. It is untested: no test checks that LibreOffice
uses a font placed there.

### Errors

| Error id | Cause |
|---|---|
| `worker.bad_task`, `worker.bad_input` | As above |
| `docx.…` | The template could not be filled; see the errors of the DOCX engine. ODT templates give the same ids |
| `office.timeout` | LibreOffice did not finish within 120 seconds |
| `office.convert_failed` | LibreOffice ended with an exit code other than 0, wrote no `out/document.pdf`, or wrote something that is not a PDF. The description carries the last five lines of its error output |
| `office.tool_error` | The host could not run the tool or fetch the file |
| `worker.needs_tools` | The host offers no tools, as in a preview |

### Build and pack

```sh
cd worker-office
cargo build --release --target wasm32-wasip2
# result: target/wasm32-wasip2/release/i3cm_worker_templates_office.wasm
cargo test
```

The crate uses the library without its default features: no bundled Typst fonts and no
`office2pdf`.

The script `tools/typecat/pack.mjs` of the i3cm base repository packs a worker from its
directory (with `worker.json`) and the component. The same call with `worker` packs the
worker `templates`.

```sh
node <base repository>/tools/typecat/pack.mjs worker worker-office \
  --wasm worker-office/target/wasm32-wasip2/release/i3cm_worker_templates_office.wasm \
  --out <dir>
```

### Measured

One one-page document took about 1.8 s end to end through a drone, from the open job to
the stored PDF. No other figure was measured for this worker.

## The worker `templates-latex`

`worker-latex/` builds a third component for the same world
(`worker-latex/wit/worker.wit`). Its name is `templates-latex`. It makes PDF from LaTeX
templates:

1. It fills the template with `latex::fill`. A template error ends the job before TeX is
   called.
2. It asks the host to run pdfLaTeX on the source, through the tool `pdflatex`, twice.
   Page references such as "page 1 of 2" need the second pass.
3. It fetches `main.pdf`, checks it and hands it over.

The component does not contain TeX. The drone maps the tool name `pdflatex` to a runner in
a container with TeX Live; the command `pdflatex` is found on that container's `PATH`.
Because the worker needs a tool, it runs only in a drone. It cannot run as a preview.

### Task, inputs, outputs

The task has the fields of the worker `templates` (see [Task](#task)): `engine` must be
`"latex"` and `output` `"pdf"` (both are the defaults), `pdfStandard` may be `"a-2b"`,
`"a-3b"` (any case) or absent, and `eInvoice` may not be set. Anything else is
`worker.bad_task`. `today` is required and must be a calendar date.

Inputs are `template` (the `.tex` file) and the assets by name. Only picture assets
(`.png`, `.jpg`, `.jpeg`, `.pdf`) are handed to pdfLaTeX; other assets are not placed.

The output is one file, `<name>.pdf`, with the same rule for `name` as in the worker
`templates`. The only metric is `bytes`. `tool-version` is `templates-latex <version>,
pdfLaTeX`; it does not name the version of TeX Live.

The worker sets its own limits: 4 MiB for the template, 16 MiB for the filled source,
64 MiB for the PDF.

### The tool call

The worker places the source as `main.tex` and the pictures under their asset names in the
working directory of the tool run. Each pass runs

```
pdflatex -no-shell-escape -interaction=nonstopmode -halt-on-error -file-line-error
  -no-parse-first-line
  -cnf-line=parse_first_line=f -cnf-line=shell_escape=f
  -cnf-line=openin_any=p -cnf-line=openout_any=p
  main.tex
```

with a time limit of 60 seconds per pass and this environment:

| Variable | Value | Purpose |
|---|---|---|
| `shell_escape` | `f` | no shell escape, also for kpathsea's own lookups |
| `openout_any` | `p` | writing only below the working directory: no absolute paths, no `..`, no hidden files |
| `openin_any` | `p` | set, but it does not limit reading; see [SECURITY.md](SECURITY.md) |
| `MKTEXPK`, `MKTEXTFM`, `MKTEXMF`, `MKTEXTEX`, `MKTEXFMT` | `0` | no helper programs that would make missing fonts or formats |
| `HOME` | `{cwd}` | the run's own directory as home |
| `TEXMFVAR` | `{cwd}/texmf-var` | the run's own directory as cache |
| `SOURCE_DATE_EPOCH` | midnight UTC of `today`, in seconds | the date TeX writes into the PDF |
| `FORCE_SOURCE_DATE` | `1` | makes TeX use that date |

- `{cwd}` is a placeholder. The drone replaces it with the absolute working directory of
  the tool run.
- `-no-parse-first-line` and `parse_first_line=f`: the first line of the template cannot
  choose another format (`%&…`).
- After the first pass the worker fetches `main.aux`, `main.toc`, `main.lof`, `main.lot`
  and `main.out`, as far as they exist, and places them for the second pass. Together they
  may weigh at most 16 MiB (`latex.too_large`).
- The log is not fetched. An error message comes from TeX's output: the first line that
  starts with `! ` or has the form `file.tex:line: message`, without the context lines
  after it. Those lines show the text being typeset, which may come from the data.
- The result must start with `%PDF-`. With a PDF standard it must carry the PDF/A mark
  (`pdfaid:part` 2 or 3, conformance B) in its metadata, else `latex.pdf_standard`.

pdfLaTeX has no Lua, so a template cannot reach the operating system that way.

### The TeX Live image

Which TeX Live the runner offers is a choice of the deployment. A template can use the
packages that image holds, and no others: nothing is installed at run time. The worker was
tested with the official TeX Live 2026 image in the scheme `small`. Packages outside that
scheme are not there; `lastpage` is one, which is why the invoice example does without it.
A template that needs more needs a larger image.

### Build and pack

```sh
cd worker-latex
cargo build --release --target wasm32-wasip2
# result: target/wasm32-wasip2/release/i3cm_worker_templates_latex.wasm
cargo test
```

```sh
node <base repository>/tools/typecat/pack.mjs worker worker-latex \
  --wasm worker-latex/target/wasm32-wasip2/release/i3cm_worker_templates_latex.wasm \
  --out <dir>
```

## Performance

Measured on 2026-11-29 on one x86_64 machine, with version 0.1.0 of this crate and
typst 0.15.1. WebAssembly figures are with wasmtime 51, a fresh store per run and a
precompiled component. Ranges span the runs measured.

| Job | Native | WebAssembly |
|---|---|---|
| Typst invoice to PDF | about 12 ms | 17.5–26 ms (PDF/A-3b); a first run took 23 ms |
| DOCX fill | about 1.2 ms | 1.5–2.0 ms; a first run took 5.6 ms |
| DOCX to PDF | about 40 ms | 27 ms |

- Peak memory in WebAssembly: 20–21 MiB, probably mostly the component's own linear
  memory, so it is similar for both engines.
- Component size: 37.4 MB.

The two DOCX to PDF figures are not directly comparable. The native figure is a fresh
process and includes one-time font loading. The WebAssembly figure is a warm instance after
the first run.

Loading the component:

| Step | Time |
|---|---|
| First compilation of the component | 3–12 s; it varied between measurements, the cause was not measured |
| Loading the precompiled component | 23–28 ms |

Compile once and cache the precompiled component.

### worker-bench

`tools/worker-bench` runs a worker component under wasmtime 51 with the same world, a
memory limit of 256 MiB and a fresh store per run. It prints the compile time, the time to
serialize and to load the precompiled component, and for each run the instantiation time,
the total time, the peak memory and the metrics. Output files are written to the output
directory. The tool sets no time limit (its epoch deadline is effectively unlimited); it
demonstrates the memory cap only.

```sh
cd tools/worker-bench
echo '{"engine":"typst","today":"2026-11-29","pdfStandard":"a-3b","data":'"$(cat ../../examples/data/invoice.json)"'}' > /tmp/task.json
cargo run --release -- \
  ../../worker/target/wasm32-wasip2/release/i3cm_worker_templates.wasm \
  /tmp/task.json 5 /tmp \
  template=../../examples/typst/invoice.typ logo.png=../../examples/assets/logo.png
```

Arguments: `<worker.wasm> <task.json> <runs> <out-dir> name=path…`. Each `name=path` is
one input; `template=…` is the template.

## Known limitations

- Typst packages (`@preview/…`) are not available (refused by design).
- Tags inside DOCX text boxes are handled in code (nested paragraphs count separately)
  but have no test.
- Block `set` and macros are not supported for output in DOCX templates (double
  escaping).
- Word comments, tracked changes and content controls get no special handling. A tag that
  sits inside tracked changes or a content control may not be found or may break the
  structure. Accept all changes before using a document as a template.
- `image()` in DOCX supports PNG, JPEG and GIF only. No SVG.
- The locale table has four entries: German, Swiss German, French and English (US
  patterns). Every unknown locale is formatted as English.
- DOCX to PDF through `office2pdf` is less faithful than a conversion by LibreOffice or
  Word. Check the result for each template.
- The worker `templates-office` cannot run as a preview, and its placement of font assets
  for LibreOffice is untested.
- A DOCX or ODT template may hold only text, pictures and fonts and may refer to nothing
  outside itself. SVG pictures, macros, OLE objects and other binary embeddings are refused
  (`docx.bad_archive`), and so are linked pictures and fields that include files
  (`docx.external_link`). Hyperlinks are allowed.
- E-invoices: profiles EN16931 and BASIC only, VAT category `K` not yet, no allowances,
  charges or prepaid amounts (see [Limits](#limits)), no XRechnung syntax, no sending.
  PDF/A conformance was checked on sample outputs only; see
  [Validating the PDF](#validating-the-pdf).
- No `{%tc %}` (table columns) or `{%r %}` (runs) tags as in docxtpl, and no Jinja
  comments (`{# … #}`).
- Tags work only in document text. A tag in an attribute, for example a hyperlink target
  or an image's alternative text, is not evaluated.
