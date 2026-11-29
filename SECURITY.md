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
   environment, network or other tenants' inputs.
2. A template cannot run code outside the engine's interpreter.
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
| Reserved names. An asset cannot replace `/main.typ`, `/data.json` or `/i3cm.typ`. | `SandboxWorld::new` | `asset_names_must_be_plain_relative_paths` |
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

## DOCX engine

Enforced in `src/docx.rs`. Tests are in `tests/docx.rs`.

`check` and `fill` apply the archive limits of `Options::limits` before they parse
anything. `body_text` always uses `Limits::default()`.

### Reading the archive

| Protection | Where enforced | Test |
|---|---|---|
| Archive size limit (`Limits::max_template_bytes`). | `read_archive` | `archive_limits` |
| Entry count limit (`Limits::max_entries`). | `read_archive` | `archive_limits` |
| Decompression bombs. Each entry is read through a reader capped at `Limits::max_part_bytes` + 1, so the declared size is not trusted. The sum over all entries is capped by `Limits::max_total_bytes`. Error: `docx.too_large`. | `read_archive` | `zip_bomb_is_refused`, `archive_limits` |
| Not an archive, or no `word/document.xml`: `docx.bad_archive`. | `read_archive` | `not_a_docx` |
| No file system writes. Entries are read into memory and never extracted, so entry names cannot escape a directory. | `read_archive`, `fill` | n/a |
| No DTDs. A part with a `<!DOCTYPE …>` is refused with `docx.bad_xml`. This rules out external entities (XXE) and entity expansion. Only the five predefined entities and numeric character references are resolved; any other entity is refused. | `parse_xml`, `resolve_entity` | `dtd_and_entities_are_refused` |
| Strict nesting. An end tag that does not match its start tag is refused with `docx.bad_xml`. | `parse_xml` | `mismatched_end_tags_are_refused` |
| Nesting depth. Elements nested deeper than 256 are refused with `docx.bad_xml`, which bounds the recursion of every later pass. | `parse_xml` (`MAX_DEPTH`) | `deep_nesting_is_refused` |
| Only valid XML characters. A character reference to a character XML 1.0 does not allow (`&#0;`) is refused with `docx.bad_xml`. | `resolve_entity`, `is_xml_char` | `invalid_xml_characters_are_dropped_or_refused` |
| At most 64 template parts (document, headers, footers, footnotes, endnotes) per template, counted whether or not they carry tags (`docx.too_large`). Each part is rendered with its own fuel, so this bounds the total work. | `check_part_count` (`MAX_TEMPLATE_PARTS`) | `too_many_template_parts` |
| Only known parts are treated as templates: `word/document.xml`, `word/headerN.xml`, `word/footerN.xml`, `word/footnotes.xml`, `word/endnotes.xml`. Other entries are copied byte for byte. | `is_template_part` | `untouched_parts_stay_byte_equal` |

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
  an unknown engine is untested). Both engines run end to end in
  `typst_and_docx_jobs_run`.
- For DOCX to PDF the task may only ask for the standard `a-2b` or none; anything else is
  `worker.bad_task` instead of a silently different standard.
- Fonts for DOCX to PDF are selected with the same rule as in the Typst engine
  (`is_font_name`).
- Inputs are read completely into memory. The component sets no limit on the number or
  size of inputs.
- The worker uses `Limits::default()`. The task cannot change the limits.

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

When the library is used natively, without WebAssembly, items 1 and 2 need a separate
process with operating-system limits. Do not run untrusted Typst templates in a
long-lived native process without them.

## Residual risks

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
