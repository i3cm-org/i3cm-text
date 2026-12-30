# Security

This document describes what the template engines protect against, where each protection
is enforced, which test covers it, and what the host must add.

## Threat model

The library is built for a multi-tenant service. Assume:

- **Templates are untrusted.** A tenant writes or uploads them. A template may be crafted
  to read data it should not see, to run code, to exhaust CPU or memory, or to produce a
  malformed file.
- **Data are untrusted.** Values may come from a tenant's own customers. A value may be
  crafted to inject markup or template code into the document.
- **Assets are untrusted.** Images, fonts and included files come from the tenant.
- **The caller is trusted.** `Options` and `Limits` are set by the host, not by the tenant.

What must hold:

1. A render sees only its own template, data and assets. It cannot read host files,
   environment, network or other tenants' inputs. For LaTeX templates this holds only for
   the filling step inside the library. TeX then runs in a tool container and reads any
   file its process can read there; the runner and the container must provide the
   isolation. See [LaTeX engine and worker `templates-latex`](#latex-engine-and-worker-templates-latex).
2. A template cannot run code outside the engine's interpreter. For LaTeX the interpreter
   that matters is TeX itself, a full programming language, which the library does not
   restrict; it runs without shell escape, in the tool container.
3. Data cannot become markup or code unless the template explicitly asks for that.
4. A render cannot take down the host. The library bounds what it can; the host bounds time
   and memory.
5. The same input yields the same output. Nothing depends on a clock or on the machine.

The library has no `unsafe` code of its own, opens no files and no sockets, and reads no
clock. All inputs are passed in memory.

## Typst engine

Enforced in `src/typst_engine.rs`. Tests are in `tests/typst.rs`.

| Protection | Where enforced | Test |
|---|---|---|
| No host files. The compiler gets files only from in-memory maps holding the template, the data, the helper module and the assets. Any other path is "not found". | `SandboxWorld::source`, `SandboxWorld::file` | `no_host_files` |
| No packages. A file id rooted in a package is refused, so `#import "@preview/…"` fails. Nothing is downloaded. | `SandboxWorld::check_access` | `no_packages` |
| No plugins. `plugin` is replaced by `none` in the standard library, also behind `std.plugin`, so a template cannot call it at all, not even with WebAssembly bytes it builds itself. A call fails at compile time (`template.compile_failed`). | `SandboxWorld::new` (library setup) | `no_plugins_from_bytes` |
| No WebAssembly assets (second layer). An asset that starts with `\0asm` is rejected with `template.bad_asset`, whatever it is called. In addition, reading a file ending in `.wasm` (any case) is denied. | `SandboxWorld::new`, `SandboxWorld::check_access` | `no_plugins` |
| Data are values, not source. Data reach the template as `/data.json` and are read with `json()`. A string that looks like Typst code stays text. | `SandboxWorld::new`, `src/i3cm.typ` | `data_is_never_markup` |
| No clock. `datetime.today()` returns `Options::today`. The PDF timestamp is that date and the document identifier is fixed. | `SandboxWorld::today`, `render` | `output_is_deterministic` |
| Page limit. A document with more than `Limits::max_pages` pages is refused with `template.too_many_pages`. | `compile` | `page_limit` |
| Template size limit. A source larger than `Limits::max_template_bytes` is refused with `template.too_large` on every entry point (`render`, `render_text`, `count_images`). | `SandboxWorld::new` | `template_size_limit_holds_for_every_entry_point` |
| Asset names are plain relative paths: no leading `/`, no empty, `.` or `..` segment, no backslash, no control characters, at most 255 bytes. Two names cannot point to the same file. Error: `template.bad_asset`. | `check_asset_name` in `src/lib.rs`, called from `SandboxWorld::new` | `asset_names_must_be_plain_relative_paths` |
| Reserved names. An asset cannot replace `/main.typ`, `/data.json` or `/i3cm.typ`, nor `/factur-x.xml` (any case). | `SandboxWorld::new` | `asset_names_must_be_plain_relative_paths`, `templates_cannot_attach_files` |
| Options are validated. A `today` that is not a calendar date is `template.bad_option`, not a panic. Only the Typst engine validates `today`; the DOCX engine passes it into the context as a string, and the worker validates it for both. | `SandboxWorld::new`, `format::parse_date` | `impossible_today_is_an_error_not_a_panic` |
| Bounded number formatting. The helper `number` accepts 0 to 10 decimals, so a template cannot ask for a string of arbitrary length. | `src/i3cm.typ` | `number_decimals_are_bounded` |
| Helpers validate their input. `date` accepts only real calendar dates written as exactly `YYYY-MM-DD` in digits; locale tags are read as in the Rust formatter. | `src/i3cm.typ` | `date_helper_checks_the_date`, `locale_tags_are_read_like_in_rust` |
| Font assets are validated. A file with a font extension that does not parse as a font is refused with `template.bad_font`. | `SandboxWorld::new` | `tenant_font_from_assets` |
| Errors name template positions only (`file:line:column` inside the virtual project). | `describe` | `compile_errors_name_the_line` |

Notes:

- The page limit is checked after layout. It bounds the PDF export and the output size,
  not the layout work itself.
- The Typst compiler has no instruction budget. A template such as `#while true {}` runs
  until the host stops it.

### Attachments and e-invoices

Enforced in `src/typst_engine.rs` and `src/einvoice.rs`. Tests are in `tests/einvoice.rs`.

| Protection | Where enforced | Test |
|---|---|---|
| Templates may not attach files. An attached file would travel with the document unseen, and a second or forged `factur-x.xml` could pass for the e-invoice. A template that calls `pdf.attach` is refused with `template.attachment`, with or without an e-invoice, on every entry point (`render`, `render_text`, `count_images`). | `check_attachments` | `templates_cannot_attach_files` |
| The engine's own attachment is checked by introspection, after layout. The document's attachment elements are queried: without an e-invoice there must be none; with one there must be exactly one, named `factur-x.xml`, whose bytes equal the XML the engine wrote. A template that suppresses or replaces the engine's attachment fails, it does not yield a PDF without the invoice. | `check_attachments` | `templates_cannot_attach_files` |
| The file name is reserved. An asset called `factur-x.xml` (any case) is refused with `template.bad_asset`, so a template cannot supply or replace the file. With an e-invoice the template can read the engine's `/factur-x.xml`; it holds only the invoice made from the template's own data. | `SandboxWorld::new` | `templates_cannot_attach_files` |
| Amounts come from one computation. The engine computes line totals, the VAT breakdown and the totals in decimal arithmetic and gives the same values to the template and to the XML. Amounts given in the data must agree (`einvoice.amount_mismatch`); the one exception is the VAT of a category and rate given in `totals.taxes`, which may lie at most 0.01 from base times rate (rounded to two decimals), keeps the sign of the base, and is 0 without VAT or base. The given VAT then goes to the template and to the XML alike. The picture and the XML cannot be made to differ through the data. A template can still print other figures than `data` holds; that is the template author's doing. | `einvoice::prepare` | `amounts_are_computed_once_and_shown_as_written`, `given_amounts_must_agree`, `given_taxes_stand_within_one_cent`, `given_taxes_are_checked`, `given_taxes_band_bounds_and_forms`, `given_taxes_follow_the_sign_of_the_base`, `given_taxes_of_categories_without_vat` |
| Bounded numbers. A number has at most 6 decimals, no exponent, and an absolute value of at most 10^12. A JSON number with more than 15 significant digits is refused, because its decimal value may already be lost; such numbers are sent as text. A line amount beyond 10^12, an invoice total beyond 10^11 and a VAT rate outside 0 to 100 are refused. The bound on totals keeps the cents exact when the template shows them as its own (binary floating point) numbers. An invoice has at most 1000 lines. Arithmetic is in 128-bit integers. | `Dec::parse`, `Reader::number`, `read`, `business_rules` | `numbers_texts_dates_and_totals_are_bounded`, `payment_seller_id_code_lists_bounds_and_identifiers`, `decimals` (unit test) |
| Bounded, clean texts. Every text is at most 1000 characters and holds no control character except line feeds and no character XML 1.0 forbids (U+FFFE, U+FFFF); exemption reasons included. Identifiers (numbers, references, registration, BIC, account name, line ids) are one line of at most 200 characters. Texts are escaped when written to the XML. Currency, country and unit codes are checked against fixed code lists (`src/einvoice_codes.rs`); VAT category, type and payment means against the short lists in the code; dates for their form. | `check_text`, `Reader::ident`, `esc`, `read` | `the_data_must_meet_the_rules`, `numbers_texts_dates_and_totals_are_bounded`, `payment_seller_id_code_lists_bounds_and_identifiers` |
| The PDF post-processing reads only structure. To add the Factur-X metadata, the engine finds the XMP stream through `startxref` in the last 64 bytes, the trailer's `/Root`, the catalog's `/Metadata` and the stream's `/Length`. It never searches the file for a marker, so no text of the document can be taken for a PDF object. | `parse_xref`, `catalog`, `metadata`, `add_xmp` | `marker_texts_in_the_data_do_not_disturb_the_pdf`, `the_xref_table_still_points_at_every_object` |
| Other layouts are refused, not guessed at. The post-processing expects what the Typst version in use writes: one classic cross-reference table (no `/Prev`, no `/XRefStm`), every object at its offset, an uncompressed metadata stream, exactly one `rdf:Description`, no Factur-X metadata yet. Anything else is `einvoice.pdf_layout`. | `parse_xref`, `object_dict`, `metadata`, `add_xmp` | n/a |
| The result is checked. After the metadata are added, the structure is checked by following the objects from the catalog: output intent, exactly one associated file, its file specification, relationship and media type, the name tree, and the XMP values. | `check_pdf` | `the_pdf_carries_the_invoice`, `marker_texts_in_the_data_do_not_disturb_the_pdf` |

## DOCX engine

Enforced in `src/docx.rs`. Tests are in `tests/docx.rs`.

`check` and `fill` apply the archive limits of `Options::limits` before they parse
anything. `body_text` always uses `Limits::default()`.

The ODT engine (`src/odt.rs`, tests in `tests/odt.rs`) is the same code with another
dialect. Everything in this section holds for ODT templates too, with the differences
listed under [ODT templates](#odt-templates).

### Reading the archive

| Protection | Where enforced | Test |
|---|---|---|
| Archive size limit (`Limits::max_template_bytes`). | `read_archive` | `archive_limits` |
| Entry count limit (`Limits::max_entries`). | `read_archive` | `archive_limits` |
| Decompression bombs. Each entry is read through a reader capped at `Limits::max_part_bytes` + 1, so the declared size is not trusted. The sum over all entries is capped by `Limits::max_total_bytes`. Error: `docx.too_large`. | `read_archive` | `zip_bomb_is_refused`, `archive_limits` |
| Not an archive, or no `word/document.xml`: `docx.bad_archive`. | `read_archive` | `not_a_docx` |
| No entry twice: `docx.bad_archive`. | `read_archive` | `duplicate_entries_are_refused` |
| Entry names are plain relative paths. An entry whose name fails the asset name rule (`..`, a leading `/`, a backslash, …) is refused with `docx.bad_archive`. The filled archive is later unpacked by other programs, so no entry may point outside it. | `read_archive`, `check_asset_name` | `unsafe_entry_names_and_outside_links_are_refused` |
| Only text, pictures and fonts, and no reference outside the package. See [What a template package may hold and refer to](#what-a-template-package-may-hold-and-refer-to). | `read_archive`, `allowed_entry`, `docx_outside` | see there |
| No file system writes. Entries are read into memory and never extracted, so entry names cannot escape a directory. | `read_archive`, `fill` | n/a |
| No DTDs. A part with a `<!DOCTYPE …>` is refused with `docx.bad_xml`. This rules out external entities (XXE) and entity expansion. Only the five predefined entities and numeric character references are resolved; any other entity is refused. | `parse_xml`, `resolve_entity` | `dtd_and_entities_are_refused` |
| Strict nesting. An end tag that does not match its start tag is refused with `docx.bad_xml`. | `parse_xml` | `mismatched_end_tags_are_refused` |
| Nesting depth. Elements nested deeper than 256 are refused with `docx.bad_xml`, which bounds the recursion of every later pass. | `parse_xml` (`MAX_DEPTH`) | `deep_nesting_is_refused` |
| Only valid XML characters. A character reference to a character XML 1.0 does not allow (`&#0;`) is refused with `docx.bad_xml`. | `resolve_entity`, `is_xml_char` | `invalid_xml_characters_are_dropped_or_refused` |
| At most 64 template parts (document, headers, footers, footnotes, endnotes) per template, counted whether or not they carry tags (`docx.too_large`). Each part is rendered with its own fuel, so this bounds the total work. | `check_part_count` (`MAX_TEMPLATE_PARTS`) | `too_many_template_parts` |
| Only known parts are treated as templates: `word/document.xml`, `word/headerN.xml`, `word/footerN.xml`, `word/footnotes.xml`, `word/endnotes.xml`. Other entries are copied byte for byte. | `is_template_part` | `untouched_parts_stay_byte_equal` |

### What a template package may hold and refer to

A filled DOCX or ODT is later opened by an office program, in the worker
`templates-office` by LibreOffice. That program must not be led to read or fetch anything
outside the document. The engine therefore refuses a template that could do so, before it
fills anything. The rules are allow-lists: what is not named is refused. They apply to
`fill` and `check`, for every entry of the archive, not only for the parts with tags.

These checks are static: they read the template and do not watch what an office program
does with it. They are not a proof that a document has no further way to refer outside.
The deployment therefore has a duty of its own: the converting office program should run
without network access and with only its working directory writable. See
[What the host must add](#what-the-host-must-add).

Entries of the package (both formats), enforced in `read_archive` and `allowed_entry`:

| Rule | Error | Test |
|---|---|---|
| An entry may be XML (`.xml`, `.rels`, `.rdf`), a picture (`.png`, `.jpg`, `.jpeg`, `.gif`, `.bmp`, `.tif`, `.tiff`, `.emf`, `.wmf`) or a font (`.odttf`, `.ttf`, `.otf`), by its extension. In ODT also `mimetype`, `layout-cache` and everything under `ObjectReplacements/`. Every other entry is refused: a file without an allowed extension, SVG pictures, macros (`.xba`, `.xlb`, `vbaProject.bin`), OLE objects and other binary embeddings (`.bin`), embedded office files such as `.docx`. An embedded OpenDocument object stored as XML (`Object N/content.xml` and its other XML parts) is not refused by this rule; its parts are admitted and checked like all other XML parts. | `docx.bad_archive` | `relationships_entries_fields_and_vml_stay_inside`, `odf_prefixes_dde_meta_template_and_entries` |
| The extensions `.xml`, `.rels` and `.rdf` must be written in lower case. These parts are parsed and checked, and a part must not escape the checks by the spelling of its name. Pictures and fonts may have any case. | `docx.bad_archive` | `parsed_parts_need_lower_case_extensions` |
| No entry may occur twice. | `docx.bad_archive` | `duplicate_entries_are_refused` |
| Entry names are plain relative paths (the asset name rule: no `..`, no leading `/`, no backslash). | `docx.bad_archive` | `unsafe_entry_names_and_outside_links_are_refused` |
| ODT: the entry `mimetype` must be exactly `application/vnd.oasis.opendocument.text`. Spreadsheets, presentations and other OpenDocument types are no templates. | `docx.bad_archive` | `only_text_documents_are_odt_templates` |

DOCX, enforced in `docx_outside`, `resolve_target` and `walk_docx`. All of these give
`docx.external_link`; the description names the part.

| Rule | Test |
|---|---|
| Every relationship that is not external must stay in the package. Its target is resolved against the folder of its part; a target with a scheme (`:`), a backslash or a `%`, an empty target, or one that climbs above the root is refused. | `relationships_entries_fields_and_vml_stay_inside` |
| The main document named in `_rels/.rels` must be `word/document.xml`. | `relationships_entries_fields_and_vml_stay_inside` |
| An external relationship (`TargetMode="External"`, any case) is allowed only with the hyperlink type. Attributes are parsed, with entities decoded, not matched as text. | `unsafe_entry_names_and_outside_links_are_refused`, `relationship_check_reads_attributes_properly` |
| The id of an external hyperlink relationship may be used only by hyperlink elements (`hyperlink`, `hlinkClick`, `hlinkHover`) of the part it belongs to. If any other element carries the id, for example a picture, the template is refused. | `outside_hyperlinks_only_on_hyperlinks` |
| No part may contain the elements `altChunk`, `attachedTemplate`, `subDoc` or `mailMerge`. | `fetching_fields_split_over_runs_and_in_any_part` |
| Outside hyperlink elements, an attribute named `src`, `href`, `url` or `link` (any prefix) may not hold an address: a value with `:`, `//` or a backslash. This covers VML. | `relationships_entries_fields_and_vml_stay_inside` |
| No field of the types `INCLUDEPICTURE`, `INCLUDETEXT`, `INCLUDE`, `LINK`, `DDE`, `DDEAUTO`, `IMPORT`. The type is the first word of the field's instruction. The instruction is gathered from all text between the field's `begin` and `separate`, whatever element holds it and however it is split over runs; from the attribute `instr` of `fldSimple`; and from an instruction element that stands outside any field. Nested fields are followed. Other fields, such as `HYPERLINK`, are allowed. | `fields_that_fetch_files_are_refused`, `fetching_fields_split_over_runs_and_in_any_part`, `relationships_entries_fields_and_vml_stay_inside` |
| A relationships part or another XML part that is not UTF-8 or not well-formed is refused the same way. A template part that does not parse is reported as `docx.bad_xml`. | n/a |

The element and attribute rules hold in every `.xml` and `.rdf` entry: comments, settings,
headers and all others.

ODT, enforced in `odt_external_link`. All of these give `docx.external_link`.

| Rule | Test |
|---|---|
| In every `.xml` and `.rdf` entry, an attribute with the local name `href`, `image-data`, `target-location`, `datasource`, `data-source`, `src`, `url` or `database-name` (any prefix, entities decoded) must name an existing entry of the package under `Pictures/`, under `ObjectReplacements/` or an embedded object `Object N`. A leading `./` is allowed. The value may not contain `%`, `?`, `#`, `:`, `&` or a backslash, and must be a plain relative path. | `outside_links_are_refused_hyperlinks_allowed`, `outside_links_by_traversal_and_in_other_parts`, `odf_exemptions_follow_the_namespace_and_more_link_attributes_count` |
| Elements of dynamic data exchange are refused: `dde-source`, `dde-link`, `dde-connection-decl`, `dde-connection`. | `odf_prefixes_dde_meta_template_and_entries` |
| Hyperlinks are exempt: `a` in the text namespace and `a` in the drawing namespace (`text:a`, `draw:a`). They are told by namespace, not by prefix, so a prefix bound to another namespace gives no exemption. | `odf_exemptions_follow_the_namespace_and_more_link_attributes_count`, `odf_prefixes_dde_meta_template_and_entries` |
| `meta:template`, the note of the template a document was made from, is allowed only in a `meta.xml` (of the document or of an embedded object). In any other part the element is refused, with or without a link attribute. When filling, it is removed from every `meta.xml`: it points into someone's file system and has no place in a generated document. The element is told by namespace, not by prefix. | `the_template_note_is_removed_from_meta`, `odf_prefixes_dde_meta_template_and_entries`, `meta_template_outside_meta_xml_is_refused_even_without_a_link` |
| A part that is not UTF-8 or not well-formed is refused the same way. | n/a |

### The tag language

| Protection | Where enforced | Test |
|---|---|---|
| Tags are evaluated only in the text of `w:t` elements and where a block tag was lifted. Attributes, XML comments, processing instructions and all other text are passed through literally: every `{{`, `{%` and `{#` there is neutralised. A data value can therefore never land in an attribute. | `to_template`, `write_literal` | `tags_outside_text_are_not_evaluated` |
| `{#` is not a tag. Jinja comments are not supported; `{#` in text is neutralised and printed. | `OPENERS`, `write_literal` | `hash_brace_is_ordinary_text` |
| Values are escaped. `&`, `<`, `>`, `"` and `'` in a printed value are escaped; characters XML does not allow are dropped. Data cannot close an element or open a new one. | `write_value`, formatter in `make_env` | `value_cannot_inject_markup_or_tags`, `placeholder_and_escaping`, `invalid_xml_characters_are_dropped_or_refused` |
| No escaping bypass. The filters `safe`, `escape` and `e` are removed; using one is `docx.render_failed`. The formatter also ignores MiniJinja's "safe" marking, so the result of any other built-in (for example `\|tojson`) is escaped like any value. | `make_env` (`remove_filter`, formatter) | `escape_filters_are_gone`, `safe_filters_do_not_bypass_escaping` |
| Values are not re-evaluated. A value containing `{{ … }}` is printed as text. Rendering is a single pass. | `fill` | `value_cannot_inject_markup_or_tags` |
| Only `image()` emits markup. It returns a private object type (`ImageMarkup`) that templates cannot construct; the formatter writes only that type unescaped. Its markup is built from numbers, a generated relationship id and the asset name with `"`, `<`, `>` and `&` replaced. | `ImageMarkup`, `image_markup`, `make_env` | `image_in_body_and_header`, `safe_filters_do_not_bypass_escaping` |
| Bounded images. At most 500 `image()` calls per document. Each asset is stored once, with one relationship per part and asset, so repeated use does not multiply the output. | `make_env` (`MAX_IMAGES`), `ImageState` | `repeated_images_are_stored_once` |
| Media files never overwrite entries of the template. Generated names skip names already in the archive. | `make_env`, `fill` | `media_names_do_not_collide_with_existing_ones` |
| Image sizes are bounded. `width_mm` and `height_mm` must be finite, above 0 and at most 2000; computed sizes are scaled down to that bound. | `make_env` (`MAX_IMAGE_MM`) | `image_sizes_are_checked` |
| Relationships and content types are edited as XML, not as text. Both parts are parsed with the same strict parser; an image relationship id that is already taken is refused with `docx.bad_xml`. | `add_relationships`, `add_content_types` | `image_into_part_with_empty_self_closing_relationships`, `media_names_do_not_collide_with_existing_ones`, `taken_relationship_id_is_refused` |
| Bounded number formatting. The filter `number` refuses more than 10 decimals. | `make_env`, `format::MAX_DECIMALS` | `number_decimals_are_bounded` |
| No file access from templates. `image(name)` checks the name with `check_asset_name` and looks it up in the asset map; an invalid or unknown name is an error. There is no other way to name a file. | `make_env` | `unknown_image_is_an_error`, `image_names_are_checked` |
| No includes, imports or inheritance. The engine has no template loader; `{% include %}`, `{% import %}` and `{% extends %}` fail. | `make_env` (no loader), MiniJinja feature set in `Cargo.toml` | `no_includes_or_imports` |
| Fuel. Each part is rendered with a budget of `Limits::jinja_fuel` engine instructions. A runaway loop ends with `docx.render_failed` ("out of fuel"). | `make_env` (`set_fuel`) | `fuel_stops_runaway_templates` |
| Output size. The engine writes each part into a buffer capped at `Limits::max_part_bytes`; beyond it the render stops with `docx.too_large`. The filled parts together are capped at `Limits::max_total_bytes`. | `CappedWriter`, `fill` | `output_size_is_limited` (per part), `total_output_is_limited` (total) |
| Structure-safe lifting. The only paragraph of a table cell is never lifted, and a cell left without a paragraph after lifting gets an empty one, so a cell always keeps a paragraph. Row lifting ignores text in nested tables. | `lift`, `block_tag`, `all_text` | `only_paragraph_of_a_cell_is_not_lifted`, `cell_never_left_without_paragraph`, `tr_lifting_ignores_nested_tables`, `trimmed_block_tags` |
| `check` reports only parts with tags in their text. Braces in attributes or comments do not make a part a template. | `has_tags`, `check` | `check_ignores_literal_braces_outside_text` |
| Strict dates. The filter `date` accepts only exactly `YYYY-MM-DD` in digits and real calendar dates. | `format::parse_date` | `dates_need_digits` |
| The context cannot be spoofed by data. `today`, `locale` and `data` always come from the options and the whole data; a data key of the same name does not replace them. | `context` | `options_win_over_data_for_today_and_locale` |
| Recursion limit of 64 in the tag engine. | `make_env` (`set_recursion_limit`) | `recursion_limit` |
| Undefined values do not print silently. Printing a missing value is an error, so a typo cannot produce a document with a silent gap. | `make_env` (`UndefinedBehavior::SemiStrict`) | `missing_values_are_errors_but_tests_are_not` |
| Unclosed tags are reported, not guessed at (`docx.unclosed_tag`). | `normalize_paragraph` | `check_reports_syntax_and_unclosed_tags` |
| The output is checked. Every filled part is parsed again. A part that is not well-formed is refused with `docx.broken_structure`. | `fill` | `loop_across_paragraph_boundary_is_reported` |
| Deterministic output. Entries carry a fixed timestamp; the same input gives the same archive. | `fill` | `untouched_parts_stay_byte_equal` |

The expression language is MiniJinja's. It has no access to the host: no file, process,
network or environment functions exist in it. The context holds only the data, `today`
and `locale`.

### ODT templates

| Protection | Where enforced | Test |
|---|---|---|
| Only `content.xml` and `styles.xml` are treated as templates. Other entries are copied unchanged. An archive without `content.xml` is `docx.bad_archive`. | `is_template_part`, `read_archive` | `not_an_odt`, `header_in_styles_and_conditions` |
| Tags are evaluated only in the text of `text:p`, `text:h`, `text:span` and `text:a`. Attributes pass through literally, and values are escaped as in DOCX. | `to_template`, `write_value` | `values_and_tags_outside_text_stay_literal`, `placeholders_split_spans_escaping_and_spaces` |
| Only text, pictures and fonts, the `mimetype` of a text document, and no reference outside the package. See [What a template package may hold and refer to](#what-a-template-package-may-hold-and-refer-to). | `read_archive`, `allowed_entry`, `odt_external_link`, `strip_meta_template` | see there |
| Only `image()` emits markup: an inline `draw:frame` built from numbers and a generated file name under `Pictures/`. The manifest is edited as XML. | `odt_image_markup`, `add_manifest` | `images_go_to_pictures_and_the_manifest` |
| The `mimetype` entry stays first and uncompressed. | `fill_with` | `images_go_to_pictures_and_the_manifest` |

The archive limits, the entry name rule, the XML rules, fuel, output caps and the image
bounds are shared with DOCX and have their tests in `tests/docx.rs`.

### DOCX to PDF (feature `docx-pdf`)

`docx::to_pdf` passes the filled DOCX to `office2pdf`, which parses it and lays it out with
Typst. Fonts come only from the bytes the caller passes and from Typst's bundled fonts; no
system fonts are read by this crate. The only test is a smoke test (`docx_to_pdf`). The
conversion has no limits of its own beyond those applied by `fill` before it.

## Worker component

`worker/src/lib.rs` adds little to the above. Tests: `worker/tests/task.rs`.

- The component imports only the `host` interface of `worker/wit/worker.wit` (plus WASI as
  required by the Rust standard library). It calls `read-input`, `write-output` and `log`.
  It never calls `run-tool` or `fetch-tool-file`.
- The output file name is derived from the task's `name` (`run_job`): every character
  other than letters, digits, `-`, `_` and `.` becomes `_`, the name is cut to 100
  characters, leading dots are removed, and an empty result becomes `document`. The name
  therefore contains no path separator and is never `.` or `..`. Test:
  `output_names_are_plain`.
- `today` is required in the task and must be a real calendar date (`parse_task`), for
  both engines. The worker never falls back to a default date. Tests: `task_needs_today`,
  `today_must_be_a_date`.
- Engine and output must fit; an unknown engine or a combination that does not fit is
  `worker.bad_task`. Test: `engine_and_output_must_fit` (a combination that does not fit;
  an unknown engine is untested). Typst and DOCX run end to end in
  `typst_and_docx_jobs_run`. The worker also fills ODT to ODT; test: `odt_jobs_run`.
- For DOCX to PDF the task may only ask for the standard `a-2b` or none; anything else is
  `worker.bad_task` instead of a silently different standard.
- Fonts for DOCX to PDF are selected with the same rule as in the Typst engine
  (`is_font_name`).
- Inputs are read completely into memory. The component sets no limit on the number or
  size of inputs.
- The worker uses smaller archive limits than the library's defaults: 16 MiB for the
  template, 32 MiB for one part, 64 MiB in total (`parse_task`). The other limits are the
  defaults. The task cannot change the limits.

## Worker `templates-office`

`worker-office/src/lib.rs`. Tests: `worker-office/tests/office.rs`. They run natively
against a fake tool host; no test in this repository runs LibreOffice.

- LibreOffice does not run inside the component. The component calls `run-tool` and
  `fetch-tool-file` of the host with the tool name `soffice`. The host maps that name to a
  runner, and LibreOffice runs in its own container (the command is written for the
  official `collabora/code` image). The component itself still has no file system and no
  network.
- The template, DOCX or ODT, is filled first, with the same engine and the same archive
  limits as in the worker `templates`. Everything in the section on the DOCX engine
  applies before LibreOffice sees a byte. A template error ends the job without a tool call. Test:
  `failures_are_reported`.
- The template has passed the package rules (see
  [What a template package may hold and refer to](#what-a-template-package-may-hold-and-refer-to)):
  it holds only text, pictures and fonts and refers to nothing outside itself, as far as
  the static checks can tell. Hyperlinks remain; they are link targets in the text, not
  content to load.
- The command line is fixed. It is built from constants and from the PDF version number
  (0 to 3). No value from the template or the data becomes an argument. The file names in
  the working directory are fixed too: `document.docx` or `document.odt`, and
  `out/document.pdf`. Tests: `fills_then_converts_with_libreoffice`,
  `plain_pdf_without_standard`.
- Font assets are placed as `profile/user/fonts/<n>-<last segment of the asset name>`,
  where `<n>` counts the font assets from 0. The file name therefore contains no `/`, and
  no two fonts share a file name. The worker does not check the name beyond that.
- LibreOffice gets its own profile inside the working directory of the tool run
  (`-env:UserInstallation=file://{cwd}/profile`), and runs with `--headless --norestore`.
- One conversion has a time limit of 120 seconds (`TIMEOUT_S`), passed to the host with
  the tool call. A run that hits it is `office.timeout`. Test: `failures_are_reported`.
- The result is checked: exit code 0, the file `out/document.pdf` among the produced
  files, and content that starts with `%PDF-`. Anything else is `office.convert_failed`.
  Test: `failures_are_reported`.
- Task checks are as in the worker `templates`: `today` is required and must be a date,
  only `docx` or `odt` to `pdf` is accepted, `pdfStandard` only `a-1b`, `a-2b`, `a-3b` or none, and
  the output name is made plain. Test: `tasks_are_checked`.

## LaTeX engine and worker `templates-latex`

Enforced in `src/latex.rs` and `worker-latex/src/lib.rs`. Tests are in `tests/latex.rs`
and `worker-latex/tests/latex.rs`; the worker tests run natively against a fake tool host.

A LaTeX template is a program. TeX is a full programming language, and the engine does
not read or restrict the LaTeX of a template. What is protected is listed here; what is
not follows below.

| Protection | Where enforced | Test |
|---|---|---|
| Values are escaped. Every printed value is written through `latex::escape`: each character with a meaning in LaTeX becomes a command that prints it, the value starts with `{}` so that it cannot become an argument of the command before it, and invisible and control characters are dropped. Data cannot become LaTeX commands. | `escape`, formatter in `make_env` | `values_never_become_commands`, `escape_edge_cases` |
| No escaping bypass. The filters `safe`, `escape` and `e` are removed. Only `image()` writes unescaped, and its output is built from a checked name and numbers. | `make_env` | `values_never_become_commands`, `templates_are_checked` |
| `image()` names only assets: plain relative names of letters, digits, `.`, `_`, `-`, `/`, no segment starting with a dot, not `main.…`, type PNG, JPEG or PDF, sizes above 0 and at most 2000 mm. | `make_env` | `templates_are_checked` |
| Fuel, recursion limit and output cap as in the DOCX engine; template size limit. Errors: `latex.render_failed`, `latex.too_large`. | `make_env`, `fill` | `templates_are_checked` |
| No shell escape. pdfLaTeX runs with `-no-shell-escape` and `shell_escape=f`, in the arguments and in the environment. pdfLaTeX has no Lua. | `pdflatex_args`, `pdflatex_env` | `two_passes_in_the_sandbox` |
| Writing is limited. `openout_any=p` lets TeX write only below its working directory: no absolute paths, no `..`, no hidden files. | `pdflatex_args`, `pdflatex_env` | `two_passes_in_the_sandbox` |
| No other format. `-no-parse-first-line` and `parse_first_line=f`: the first line of a template cannot select another format. | `pdflatex_args` | `error_text_pdf_mark_asset_names_and_first_line` |
| No helper programs. `MKTEXPK`, `MKTEXTFM`, `MKTEXMF`, `MKTEXTEX` and `MKTEXFMT` are 0, so TeX starts no program to make missing fonts or formats. | `pdflatex_env` | `two_passes_in_the_sandbox` |
| Bounded run. Each of the two passes has 60 seconds (`latex.timeout`); the files carried to the second pass may weigh 16 MiB, the PDF 64 MiB (`latex.too_large`). | `run_job` | `errors` |
| Asset names. Only picture assets are placed in the working directory. One named like TeX's own files (`main.…`) or with a segment starting with a dot is refused (`latex.bad_asset`), so an asset cannot replace the source or the files of the first pass. | `run_job` | `error_text_pdf_mark_asset_names_and_first_line` |
| Error texts carry only TeX's message. The description of `latex.compile_failed` is the first error line of TeX's output, at most 200 characters, without the context lines after it. Those lines show the text being typeset, which may come from the data or from a file the template read. The log is not fetched. | `tex_error` | `error_text_pdf_mark_asset_names_and_first_line` |
| The PDF standard asked for is the one written. The engine sets `\DocumentMetadata` itself and refuses a template, or a filled source, that contains the word. That check is a convenience: it gives an early, clear error, but a template can build the command while TeX runs. The guard is the check of the result: with a PDF standard, a PDF without the matching PDF/A mark is refused with `latex.pdf_standard`. | `fill`; `marked_pdfa`, `run_job` | `the_pdf_standard_comes_from_the_options`, `escape_edge_cases`, `error_text_pdf_mark_asset_names_and_first_line` |
| Reproducible date. `SOURCE_DATE_EPOCH` is the document date and `FORCE_SOURCE_DATE` is 1; the run does not take the date from the clock. | `pdflatex_env` | `two_passes_in_the_sandbox` |

### Reading is not limited by TeX

A run with a real TeX Live (the official TeX Live 2026 image, scheme `small`) confirmed
that the limits on writing, on shell escape and on time hold. It also showed that reading
is not restricted.

The worker also sets `openin_any=p`. In current TeX Live this setting has no effect:
**TeX does not limit reading.** A template can read every file that its process can read
in the tool container, by absolute path, with `\input`, `\openin` and the like, and it can
print what it read into the PDF.

What limits reading is therefore not TeX but the runner and the container:

- **A runner that isolates each task is required for production use of the LaTeX worker.**
  Such a runner gives each task its own user id and its own directory with mode 700, so
  that the directories of other tasks and the runner's spool are unreadable for it. For
  this the runner runs as root inside the container. The worker cannot check which runner
  it gets; providing an isolating one is the deployment's duty.
- **A retest with an isolating runner showed:** reading the runner's environment
  (`/proc/1/environ`) and the spool from a template is refused; public files of the image
  stay readable; the error text of a failed job no longer shows file content.
- **With a runner that does not isolate tasks, an operating rule applies instead:** one
  LaTeX runner container per drone; the drone works on one job at a time; the drone serves
  one tenant; and there are no secrets in the container. The worker cannot enforce any of
  this either.
- **Public files of the image stay readable either way**, for example `/etc/passwd` and
  the TeX Live tree. Treat everything in the image as readable by every template.

## What the host must add

The library bounds single dimensions of a document. It does not bound time or memory. The
host must:

1. **Limit time.** Run the component with wasmtime epoch interruption or fuel and a
   deadline per job. This is the only defence against a Typst template that loops forever
   or lays out a very expensive document. It also backs up the Jinja fuel limit.
2. **Limit memory.** Set a memory cap through a store limiter (`ResourceLimiter`).
   `tools/worker-bench` shows the pattern with a cap of 256 MiB. A Typst invoice peaks
   at about 21 MiB.
3. **Use a fresh instance per job.** Do not reuse a store between tenants. The library
   keeps one process-wide cache (the parsed bundled fonts), which holds no tenant data, but
   a fresh store removes the question.
4. **Limit input sizes.** Cap the size and number of assets and the size of the data before
   they reach the component. The library limits only the template itself.
5. **Grant nothing.** Give the WASI context no preopened directories, no environment
   variables, no network. The component needs none of them.
6. **Set `today` and `locale` itself.** Do not take limits from tenant input.
7. **Treat the output as untrusted.** A PDF or DOCX produced from a tenant template is
   tenant content. Serve it as a download with the right media type; do not render it in a
   privileged context.

For the worker `templates-office` the host also provides the runner and the container in
which LibreOffice runs. This repository does not configure them. The deployment must:

8. **Run the office program without network access.** The checks on templates are static.
   A container that cannot reach anything makes a missed reference harmless.
9. **Make only the working directory of the run writable**, and give each run a fresh one.
10. **Limit its memory and time** beyond the worker's 120 seconds.

For the worker `templates-latex` the host provides the runner and the container in which
pdfLaTeX runs. A LaTeX template is a program that can read every file its process can
read; see [Reading is not limited by TeX](#reading-is-not-limited-by-tex). The deployment
must:

11. **Run the pdfLaTeX container without network access.**
12. **Use a runner that isolates each task:** its own user id and its own directory with
    mode 700, with the runner running as root inside the container. Without it, the
    operating rule of the LaTeX section applies.
13. **Limit memory, CPU and disk for the container.** Give it a bounded scratch space, for
    example a tmpfs of fixed size; the worker bounds only the time of each pass.
14. **Make only the run's own directory writable.**
15. **Keep secrets out of the image and the container.** Public files of the image are
    readable by every template.

When the library is used natively, without WebAssembly, items 1 and 2 need a separate
process with operating-system limits. Do not run untrusted Typst templates in a
long-lived native process without them.

## Rights in the module (0.5)

This section describes version 0.5.0-beta.5 (kernel 0.13.0-beta.5 or later, with the modules
`dms` and `tasks`).

The module `tpl` grants rights through rooms; no right carries a condition
([decision 0021](docs/decisions/0021-rights-through-rooms-without-conditions.md)). A template is a
series of editions; only the carrier `tpl:system` freezes an edition
([decision 0033](docs/decisions/0033-a-template-is-a-series-with-frozen-editions.md)). A document
is created at the request, without content, with the part type `tpl:Rendering` that holds its data
and names the edition in force
([decision 0034](docs/decisions/0034-the-requester-names-the-edition.md)). `request` creates that
document in the caller's own order, with the caller's rights: `create` on `dms:Document` (from
`dms`) and on `tpl:Rendering` (`tpl:issuer`, which reads nothing)
([decision 0031](docs/decisions/0031-documents-created-with-the-callers-rights.md)). The documents
of a batch run are created by the carrier, within the rights checked at `startRun`
([decision 0036](docs/decisions/0036-batch-runs-created-by-the-carrier.md)). Failed attempts are
counted by the kernel ([decision 0035](docs/decisions/0035-failures-counted-by-the-kernel.md)).
Every other write of `tpl:Rendering`, `tpl:Generated`, `tpl:Run` or `tpl:RunPending` happens only
inside the module's operations, as its carrier.

The transaction hooks (`checkRendering`, `checkEdition`, `checkTemplate`, `checkRun`) run at the
end of every order that changed such an object and leave out what only the carrier wrote. **Never
give any profile `delete` on `tpl:Rendering`**, and never `write` on `tpl:Rendering` or
`tpl:RunPending` to people. What protects whom:

| Protection | Where | Test |
|---|---|---|
| Users read the series of the rooms where they hold `tpl:user`, with drafts and retired series; `request` and `startRun` use only the edition in force | `i3cm/module.ts` (profile `user`), `ops/logic/src/request.rs` | `what_the_profiles_read`, `a_request_creates_the_document_from_the_edition_in_force`, `retired_series_and_series_without_an_edition_in_force_are_refused` |
| Only the carrier freezes an edition; a published edition and its assets never change; a series names as `current` only one of its published editions | `ops/logic/src/hooks.rs` (`checkEdition`, `checkTemplate`) | `hooks_hold_editions_and_series_to_the_rules`, `assets_are_parts_of_their_edition` |
| A published edition or a proof, and a series that has one, are deleted by nobody but the carrier, also inside an explicit transaction; the kernel lets a frozen object be deleted as a whole, and a frozen edition no longer holds its series (`guardEditionDelete`, `guardTemplateDelete`). A published edition or a proof is not hidden by name past the carrier either: a hidden object is in no list module code reads, so the series guard would not see it (hidden with a foreign whole it is a part of, it is; see the residual risks) | `ops/logic/src/hooks.rs`, `i3cm/module.ts` (hook on `hide`) | `a_published_edition_is_deleted_by_nobody_but_the_carrier`, `a_series_with_a_published_edition_is_deleted_by_nobody_but_the_carrier`, `a_published_edition_is_not_hidden_so_its_series_is_kept` |
| A series, an edition, a run, a document waiting for or made from a template (`tpl:Rendering`, `tpl:Generated`) or the module's configuration is never an asset past the carrier: an asset is a part of its edition, and the kernel deletes the parts of a whole with it over the module's own part references (`tpl:Asset.edition`, `tpl:Asset.template`) without their hooks, so such an object made an asset of an author's draft would go with that draft past the guards above, also when attaching, linking and deleting happen in one order (`guardAsset` before the write; `checkAsset`, `checkEdition`, `checkTemplate` and `checkRendering` for an object created with both types). Types are compared by exact name. An object made an asset before this version and already linked keeps its whole from being deleted, by anyone including the carrier (`guardEditionDelete`, `guardTemplateDelete`, `discardDraft`); a part hidden by the kernel is in no list module code reads and is not seen | `ops/logic/src/hooks.rs`, `ops/logic/src/edition.rs`, `i3cm/module.ts` (hooks on `tpl:Asset`) | `a_series_with_a_published_edition_is_never_made_an_asset`, `a_run_is_never_made_an_asset`, `an_asset_never_becomes_a_series_or_an_edition`, `an_object_that_is_both_already_is_linked_to_no_edition`, `a_draft_with_a_run_among_its_assets_is_deleted_by_nobody`, `a_draft_with_a_series_among_its_assets_is_deleted_by_nobody`, `a_series_with_a_run_among_its_assets_of_0_4_is_deleted_by_nobody`, `a_document_waiting_for_its_rendering_is_not_created_as_an_asset`, `the_configuration_of_the_module_is_never_an_asset` |
| The data of a waiting document are read only by drones (`tpl:renderer`) and by `tpl:steward` in the rooms it is assigned at; whoever asked does not read the part `tpl:Rendering` | `i3cm/module.ts` (profiles `renderer`, `steward`) | `what_the_profiles_read`, `a_user_and_a_steward_together` |
| `state` answers only to a caller who reads the part `dms:Document`, `runState` only to one who reads the run; neither answers data or a message | `ops/logic/src/manage.rs`, `ops/logic/src/run.rs` | `state`, `run_state_counts_the_documents_of_a_run` |
| The document goes only to a room the caller may file in; an error never names a room the caller cannot read | `ops/logic/src/request.rs` | `r04_target_room_in_three_steps`, `a_named_room_takes_the_document_where_the_caller_may_create_it`, `without_issuer_or_the_right_to_create_documents_nothing_is_written` |
| `request` writes in the caller's order, so the kernel checks every link and the mark against the caller; the module checks only the mark's form and its bans | `ops/logic/src/request.rs` | `a_request_is_written_with_the_callers_rights`, `a_mark_is_checked_for_its_form_and_its_bans` |
| `tpl:Rendering` attached past `request` needs the write right on an empty document (`guardRendering`) and must name the edition in force, its worker, the caller as requester and data within 4 MiB (`checkRendering`) | `ops/logic/src/hooks.rs` | `attaching_a_rendering_asks_for_an_empty_document_the_caller_writes`, `a_document_made_past_the_module_is_held_to_the_same_rules`, `documents_made_past_the_module_are_held_to_the_same_rules`, `the_carriers_own_orders_are_not_checked` |
| A drone account holds no write right: it locks by filter through a marker type and reports failures to the kernel under that lock, one counted attempt per lock | `i3cm/module.ts` (profiles `renderer`, `producer`) | `the_producer_writes_nothing_at_a_run`, `spec` (case `drone locks`), `fail_from_module_code_stays_counted_and_one_lock_counts_once` |
| A run starts only with `create` on `tpl:Run` and on `dms:Document` with `tpl:Rendering` in the target room, and selects only what the caller reads; the carrier creates its documents and must be able to create the mark | `ops/logic/src/run.rs` | `without_the_rights_in_the_target_room_no_run_starts`, `a_condition_selects_only_what_the_caller_reads`, `an_unreadable_object_in_a_fixed_list_starts_no_run` |
| Runs and their parts are changed and deleted only by the carrier (`guardRunWrite`, `checkRun`, `guardRunDelete`); no document goes to a run past it, and a document keeps its `proof`, `rejectedWith` and requester (`guardRenderingFields`); a task at a run is free; only the requester or a steward cancels one (`guardRunCancel`). An account with `create` on `tpl:RunAttempt` may let a run with findings fail for good through the carrier, by hand as a drone does. Moving or hiding a run the module does not check: the kernel's rights apply | `ops/logic/src/hooks.rs` | `runs_and_their_parts_are_written_only_by_the_module`, `the_ends_of_a_run_are_the_modules`, `only_the_requester_or_a_steward_cancels_a_run` |
| `discard` deletes with the carrier, or else with the caller's own rights; it never lends the carrier's rights to delete a type of another module | `ops/logic/src/manage.rs` | `the_requester_deletes_a_document_the_carrier_may_not`, `who_ends_what` |
| `retry` is for `tpl:steward` only; `discard` for `tpl:steward` and the account that asked, if it still reads the document; anything else answers `tpl.not_found`. A document with the kernel's failure is resolved only in the kernel's failure list | `ops/logic/src/manage.rs` | `who_ends_what`, `retry`, `the_kernels_failure_list_resolves_failed_documents` |
| `renderInput` and `store` accept only a caller that reads the part `tpl:Rendering` and may create `tpl:Attempt` on the document | `drone_view` in `ops/logic/src/drone.rs` | `render_input`, `what_store_refuses_and_a_new_edition_never_breaks_a_waiting_document` |
| The failure type is read only in one place; the task's subject is the series' name and the error id | `ops/logic/src/parts.rs`, `ops/logic/src/hooks.rs` (`onFailure`) | `the_failure_is_read_from_the_failure_type`, `the_error_id_stands_at_the_front_of_the_message`, `failed_attempts_and_the_task` |
| The module never overwrites a content | `ops/logic/src/drone.rs`, `ops/logic/src/manage.rs` | `what_store_refuses_and_a_new_edition_never_breaks_a_waiting_document`, `a_file_from_elsewhere_ends_the_rendering` |
| A waiting document cannot be frozen (`@noFreeze`, enforced by the kernel) | `i3cm/module.ts` | `waiting_documents_cannot_be_frozen` |
| `tpl:Attempt` and `tpl:Resolve` are refused in every order that names the type, for anyone | `ops/logic/src/hooks.rs` (`guardMarker`) | `marker_types` |
| The pickup tickets `upgradeStock` keeps for template files of 0.4 (`tpl:UpgradeTicket`) are written by the carrier only and read by no profile of the module; an account with `read` on every type in `tpl` (a tenant administrator) or `history` there can still see a ticket, valid for at most 24 hours | `i3cm/module.ts` (profile `keeper`), `ops/logic/src/upgrade.rs` | `what_the_profiles_read` |
| Only module administrators bring the stock over; the operation writes as the carrier only after that check | `ops/logic/src/upgrade.rs` | `u11_only_module_administrators_call_it` |
| The carrier holds every right it grants, and each of its rows is needed | `i3cm/module.ts` (profile `keeper`) | `every_keeper_row_is_needed` |

These tests run against `World`, a model of the kernel, not against the kernel itself.

### The data of a document that is not made yet

`request` reads the data with the rights of the person asking, a run with the rights of the
operations drone, and stores them on the document as the text `tpl:renderingData` of the part
`tpl:Rendering`.

- **Who reads them.** `tpl:renderer` reads `tpl:Rendering` in `root`, so a drone account reads
  the data of every waiting document in the tenant, wherever it lies; it does not read the part
  `dms:Document`. `tpl:steward` reads `tpl:Rendering` in the rooms it is assigned at, and only
  there. Nobody else reads the part through a profile of this module. People ask `tpl:state` and
  `tpl:runState`, which never answer data or a message.
- **Not searched.** The text is excluded from `grep` and from the full-text index.
- **How long they stay.** The data end with `store` (only `dataHash` stays, in `tpl:Generated`)
  and with `discard` or the kernel's discard (the document is deleted). They stay on a failed
  document until it is resolved. Earlier versions of the object may still hold them, as every
  version in i3cm does.
- **A rejected document** (data over 4 MiB, a followed reference end with more than 100 objects)
  holds no data, only the reason.
- **Data the caller gives** are the caller's; the data rule does not apply to them. They are as
  trusted as data read through the rule: not at all.
- **The file is never read by the module.** `store` passes the drone's ticket on unchanged.

### Failures and their tasks

The kernel counts failed attempts and attaches the failure type (`tpl:RenderingFailure`,
`tpl:RunPendingFailure`) with the drone's message. Its failure list shows the message to whoever
may resolve it: `tpl:admin`, which holds `delete` on the failure types at the root. The message
never holds the document's content by the drone contract, but a worker's description can quote a
value of the data. The hook `onFailure` attaches a `tasks:Task`. Whoever reads `tasks:Task`
somewhere reads the task part of every object there, so the subject is the series' name and the
error id, **never the document's title or the worker's description**. A task of someone else on
the same document is left alone.

### Marker types

`tpl:Attempt` and `tpl:Resolve` exist only for a right: the right to create one on a document with
`tpl:Rendering` marks the drone (`tpl:Attempt`, which also lets it lock the document) or the
steward (`tpl:Resolve`)
([decision 0025](docs/decisions/0025-marker-types-for-locking-and-resolving.md)). Attached, one
would block the document, so `guardMarker` refuses them for everyone with `tpl.marker_type`.

### The pages

- **The page templates and the browser code are public.** They come with the package and are
  served without a token; a page is visibility, not a right. Every call a page makes is checked by
  the server with the caller's rights.
- **The page "Handle failed documents" shows only what the caller reads,** through the named
  filter, and never the title of a document.
- **Actions on many documents are checked per document.** The page sends `retry` and `discard` in
  pieces of 50.
- **Output only as text:** the components build their elements with `el()` and text, never with
  `innerHTML`; names of series come from users.

### Residual risks of the rights

- **Parts deleted with their whole.** The kernel deletes the parts of a whole with it; over the
  module's own part references (`tpl:Asset.edition`, `tpl:Asset.template`) it runs none of this
  module's hooks for them. `guardAsset` keeps the module's own objects from becoming parts through
  those references. It cannot see a part the kernel hides from module code. A series, an edition or
  a run that hangs at a whole over a part reference that is not the module's own (another module's,
  or the kernel's folder references `base:Folder.of` and `base:Folder.parent`; an object merely
  filed in a folder is no part) runs the module's delete guards when that whole is deleted (kernel
  0.13.0-beta.5 or later, the version's minimum), as for a delete by name. Only these three types
  have delete guards: a document waiting for or made from a template (`tpl:Rendering`,
  `tpl:Generated`) or the module's configuration that is linked as a part over such a foreign
  reference is deleted with that whole on the whole's delete right alone. `NEVER_ASSET` lists the
  types that are never assets; the module's internal state types (upgrade state, settings, jobs) are
  not on it.
- **Parts hidden with their whole.** The kernel hides the parts of a whole with it and runs `hide`
  hooks only for the object the operation names. A published edition or a proof that is a part of
  another module's whole is hidden with that whole past `guardEditionDelete`, and the module no
  longer sees it; its series could then be deleted past it. Deleting the hidden edition with its
  whole still fails closed.
- **A drone account reads the data of every waiting document of the tenant.** Keep its token in
  the drone's environment only, and give `tpl:renderer` to drone accounts only.
- **The operations drone reads the selected objects of every run** with the read rights the tenant
  gives it, and creates documents as the carrier. Give its account read rights only where runs
  select objects.
- **`tpl:steward` reads data in its rooms.** Assign it at the rooms where its holder may see the
  documents anyway.
- **`tpl:admin` reads every failure of the module** in the kernel's failure list, with the
  drone's message.
- **The data of a failed document stay until someone resolves it.** Nothing ends it by itself.
- **A document without content is visible** to everyone who reads its room, with its title, from
  the request on.
- **`tpl:issuer` lets its holder put documents into a room.** Assign it at the rooms where
  documents are made, not at the root.
- **A module that attaches `tpl:Rendering` itself** is checked for the write right, an empty
  document, the edition in force, worker, requester and the size of the data, not for the data
  themselves, the title or the date.
- **`tpl:generatedReader` reads `tpl:Generated`** of every document where it is assigned, not only
  of the module's own.
- **The marker rights allow locking.** A steward can lock the waiting documents in its rooms, and
  drones then get `lock.held`; the lock runs out.
- **A file put into a waiting document ends its rendering.** The module then takes off only its
  own parts when the drone reports the document, and the file stays.
- **`tpl:requester`** of 0.4 assigned by hand at `tpl/requests`, `tpl` or `root` lets its holder
  read every account's runs of 0.4. Only the module assigned this profile, and it assigns it no
  more; end such assignments.
- **Data operations run with the requester's rights** (for a run, the operations drone's). The
  tenant's allow-list decides which ones templates may call.
- **A waiting document cannot be deleted by hand** by someone who holds `delete` on
  `dms:Document` only; the way is `discard`.
- **The carrier grants and ends assignments in the whole tree `tpl`.** `tpl:keeper` holds `grant`
  on `base:Assignment` at `tpl` (K6), so module code acting as the carrier may end any assignment of
  a `tpl:*` profile in `tpl` and every room below it (the kernel lets a module's carrier end its own
  module's assignments with `grant` alone), and create or end assignments of any profile that is
  not reserved (no `place`, `remove` or `grant`) and whose rights the carrier holds there. That is
  more than reading profiles: the carrier reads `*` at the root and holds the writing rights of
  `tpl:keeper` (K2 to K12: on `dms:Document`, `tasks:Task` and types of this module), so module
  code acting as the carrier could hand out, within `tpl`, a profile of another module that writes
  those types there, as long as the profile is not reserved. Only `upgradeStock` uses the right (`humanOnly`, called
  by `tpl:admin` or a tenant administrator): it creates only `tpl:user`, and its steps over
  `tpl/active` take the ids they end from their own query of that room, never from `next` or
  another parameter of the caller.
- **Moving `tpl:user` widens what its holders read.** `upgradeStock` moves `tpl:user` from
  `tpl/active` to `tpl` without the tenant administrator doing anything: the holder (and, for a
  group, every member) then reads every series in `tpl` and every room below it, drafts and
  retired series included, also in rooms the tenant created below `tpl` to keep series apart; in
  0.4 it read only the active ones. Someone who holds `grant` only at `tpl/active` (not at `tpl`)
  gets the assignment lifted to `tpl` when `tpl:admin` runs `upgradeStock`. Check the
  `tpl:user` assignments at `tpl` after the run and narrow them where the old room meant a limit.
- **Copies of invited agents at `tpl/active` keep the room and act nowhere.** The carrier may
  neither end nor move an assignment whose holder is an agent a person invited; such assignments
  stay, keep the room, and are reported (`delegated`). Once the series are out of the room, the
  copy of `tpl:user` there gives the agent nothing to read, and the moved assignment at `tpl` is
  not copied to it (see below). The person, or a tenant administrator, assigns `tpl:user` to the
  agent at `tpl` and ends the copy at `tpl/active`.
- **Moved assignments are no longer copied to invited agents.** The new assignment at `tpl`
  carries the origin `module:tpl` (the kernel sets it for an assignment made in module code); the
  kernel copies only assignments a person made to agents that person invites later. An agent
  invited before the move keeps its copy at `tpl/active`.

## Residual risks

- **PDF/A conformance is checked on samples only.** An e-invoice PDF is written as
  PDF/A-3b by Typst and then changed by this crate (XMP metadata, cross-reference
  offsets). The built-in `check_pdf` checks the structure only. Sample outputs were
  validated with Mustang-CLI 2.26.0 (veraPDF for PDF/A, Schematron for the XML): the
  e-invoice example in both profiles and a minimal invoice with VAT category `O` were
  PDF/A-3b compliant with valid XML; a Typst letter as PDF/A-3b and PDF/A-2b, a DOCX to
  PDF/A-2b through LibreOffice, and a LaTeX letter as PDF/A-2b and a LaTeX invoice as
  PDF/A-3b through pdfLaTeX were PDF/A compliant. That is one validator version on
  a few samples, not a guarantee for every template: content a template brings, such as
  fonts or images, can still make a PDF non-conforming. No validator runs in the normal
  tests or at render time. Validate the PDFs of your own templates; the README says how.
  The XML alone can be validated with `tools/einvoice-check/check.py`, which is not part
  of the normal tests either.
- **E-invoice rules.** The engine checks the form of the data and a list of EN 16931
  rules, not all of them. Currency, country and unit codes are checked against the code
  lists of the validation artefacts, release 1.3.17; the lists are fixed in the source and
  do not follow later releases by themselves.
- **Typst version.** The PDF post-processing depends on the layout Typst writes. `typst`,
  `typst-layout` and `typst-pdf` are pinned to exactly 0.15.1. A change of that pin needs
  the e-invoice tests and a look at the post-processing.
- **Typst CPU and memory.** Loops, recursion and large layouts in Typst are bounded only by
  the host's time and memory limits. `max_pages` is checked after layout.
- **Memory of the tag engine.** Fuel bounds instructions and the output of each part is
  capped, but intermediate values inside an expression are bounded only by the host's
  memory limit.
- **Asset parsers.** Images and fonts from tenants are parsed by the libraries behind Typst
  (image decoders, font parsers) and by `imagesize`. A bug there is contained by the
  WebAssembly sandbox, not by this crate.
- **Template-chosen evaluation.** A Typst template may call `eval` on a data value. The
  result still runs inside the same sandbox, but the data then act as code within it.
- **Content of the output.** The engines guarantee well-formed output, not harmless
  content. A template can produce a document with misleading text or links. In DOCX, the
  engine copies every part it does not treat as a template unchanged, whatever it
  contains. Scan or restrict templates on upload if recipients must be protected.
- **LaTeX templates read files.** TeX does not limit reading (`openin_any` has no effect
  in current TeX Live). A template of the worker `templates-latex` can read every file its
  process can read in the tool container and put it into the PDF. What keeps one tenant's
  files from another tenant's template is the runner's per-task isolation, which is
  required for production use; with a runner that does not isolate, only the operating
  rule (a runner container per drone, one job at a time, one tenant, no secrets in the
  container) does. The worker cannot enforce either. Public files of the image are
  readable in any case.
- **LaTeX templates are programs.** The engine escapes data but does not restrict the
  LaTeX of a template. A template can loop until the time limit, fill the working
  directory, or produce any content. The checks on `\DocumentMetadata` in the source can
  be circumvented at TeX time; the PDF/A mark check on the result is what holds. That
  check reads the mark only; it does not validate PDF/A. Two LaTeX samples were found
  PDF/A compliant by a validator (see the README); that holds for those samples.
- **TeX Live.** The image the runner offers is the deployment's choice. Its packages run
  with the template; a bug in TeX or in a package is contained by the container, not by
  this crate.
- **LibreOffice.** The worker `templates-office` hands a tenant's filled DOCX to
  LibreOffice. The engine copies every part it does not treat as a template unchanged, so
  LibreOffice parses tenant content: XML parts, pictures, fonts. A bug there is contained
  by the container the host runs it in, not by this crate or by the WebAssembly sandbox.
- **Static checks on references.** The package rules are allow-lists, checked on the
  template before filling. They cannot prove that an office program has no further way to
  reach outside a document. Embedded OpenDocument objects stored as XML are admitted and
  checked like other parts, so LibreOffice parses them too. Entries are admitted by
  their extension, not by their content. Run the office program without network and with
  only its working directory writable.
- **Fonts for LibreOffice.** That LibreOffice finds fonts under `profile/user/fonts/` is
  expected, not tested.
- **`office2pdf`.** The DOCX-to-PDF path is a third-party converter with no limits of its
  own here and a single smoke test. Run it only under host limits.
- **Macros and block `set` in DOCX templates.** Their result is already-escaped text that
  is escaped again when printed. This is safe but garbles `&`, `<`, `>` and quotes; they are
  not supported for output.
- **Text boxes.** Tags in DOCX text boxes are handled in code (nested paragraphs count
  separately) but have no test.
- **Untested rules.** The `a-2b` rule for DOCX to PDF needs the `docx-pdf` build and has no
  test. The check for a missing `template` input lives in code that is compiled only for
  WebAssembly and has no test.
- **Dependencies.** The component embeds Typst, MiniJinja, `quick-xml`, `zip` and
  optionally `office2pdf`. Track their advisories; versions are pinned in `Cargo.lock`.

## Reporting

Report a suspected vulnerability privately to the maintainers of the repository, not in a
public issue. Include the template, data and assets that reproduce it.
