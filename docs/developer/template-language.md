# Template languages

Each engine has its own template language; all share the data model, the formatting rules and
the rule that data never become markup or code. This page is the overview; the full rules, with
every edge case, are in the [README](../../README.md) sections linked below.

| Engine | Language | Placeholders | Blocks | Full rules |
|---|---|---|---|---|
| Typst | plain Typst 0.15 | `#data.name` | Typst's own `#if`, `#for` | [The Typst engine](../../README.md#the-typst-engine) |
| DOCX, ODT | Jinja (MiniJinja), a subset of docxtpl | `{{ customer.name }}` | `{% … %}`, `{%p … %}`, `{%tr … %}` | [The DOCX tag language](../../README.md#the-docx-tag-language) |
| LaTeX | the same Jinja, other spelling | `\VAR{ customer.name }` | `\BLOCK{ for … }`, `\COMMENT{ … }` | [LaTeX templates](../../README.md#latex-templates) |

## Typst

The template sees a virtual project and nothing else: `/main.typ` (the template), `/data.json`
(the data), `/i3cm.typ` (the helper module) and every asset under its name.

```typst
#import "/i3cm.typ": data, money, date

Invoice #data.invoice.number of #date(data.invoice.date)

#table(columns: 2,
  ..data.items.map(it => (it.text, money(it.total))).flatten())
```

- Helpers: `data`, `locale`, `today`, `number(value, decimals: 2)`, `money(value, currency: "EUR")`,
  `date(iso, style: "short" | "long")`.
- Data values are Typst values; a string stays text even when it looks like markup.
- `datetime.today()` is the document date, never the clock.
- Refused by design: packages (`@preview/…`), plugins, files outside the project, attachments
  (`pdf.attach`). See [0007](../decisions/0007-no-typst-packages-or-plugins.md).
- Fonts are assets ending in `.otf`, `.ttf`, `.ttc`, `.otc`; `.typ` assets can be imported.
- PDF standards: `a-1b`, `a-2b`, `a-2u`, `a-2a`, `a-3b`, `a-3u`, `a-3a`, `a-4`, `ua-1`.
- E-invoices (Factur-X 1.0 / ZUGFeRD 2.x, profiles EN16931 and BASIC) only here, in PDF/A-3b. The
  engine computes the amounts and attaches `factur-x.xml` itself; the template only shows the
  invoice ([0016](../decisions/0016-e-invoice-amounts-computed-once.md)).

## DOCX and ODT

A normal Word or LibreOffice document with tags written as text. The tags are evaluated only in
document text (`w:t` in DOCX; `text:p`, `text:h`, `text:span`, `text:a` in ODT), in the body,
headers, footers, footnotes and endnotes (DOCX) or `content.xml` and `styles.xml` (ODT).

```
Dear {{ customer.name }},
Total{% if vip %} (VIP price){% endif %}: {{ total|money }}

{%p if discount %}
We grant {{ discount.percent }} % discount until {{ discount.until|date }}.
{%p endif %}
```

| Pos. | Text | Amount |
|---|---|---|
| `{%tr for i in items %}` | | |
| `{{ loop.index }}` | `{{ i.text }}` | `{{ i.sum\|money }}` |
| `{%tr endfor %}` | | |

- `{%p … %}` repeats or drops whole paragraphs, `{%tr … %}` whole table rows. A paragraph or row
  whose only text is one `{% … %}` tag is lifted automatically
  ([0003](../decisions/0003-docx-tag-language.md)).
- Word's split runs and typographic quotes inside tags are handled.
- Values are always escaped; `safe`, `escape` and `e` do not exist. Only `image("logo.png",
  width_mm=40)` writes markup (PNG, JPEG, GIF; at most 500 per document).
- Context: the top-level keys of the data, plus `data`, `today` and `locale` (these three win).
- Printing an undefined value is an error; testing it (`{% if fax %}`) is not.
- Not supported: Jinja comments `{# #}`, includes, imports, `extends`, block `set` and macros for
  output, docxtpl's `{%tc %}` and `{%r %}`.
- The package may hold only XML parts, pictures and fonts and may refer to nothing outside itself
  (no linked pictures, fetching fields, macros, OLE objects, attached templates); hyperlinks are
  allowed ([0015](../decisions/0015-package-allow-lists.md)).
- `docx::check` / `odt::check` find syntax errors and unclosed tags without data.

ODT uses exactly the same language ([0005](../decisions/0005-odt-same-tag-language.md)).

## LaTeX

A whole `.tex` document from `\documentclass` to `\end{document}`:

```latex
\BLOCK{ for it in items }
\VAR{it.pos} & \VAR{it.text} & \VAR{it.total | money(invoice.currency)} \\
\BLOCK{ endfor }
```

- A tag ends at the first `}`. The engine does not read LaTeX: a tag inside a LaTeX comment is
  still evaluated; use `\COMMENT{…}`.
- Every printed value is escaped for LaTeX and starts with `{}`, so data never become commands or
  arguments. There is no way to print a value unescaped. Only `\VAR{image("logo.png",
  width_mm=40)}` writes `\includegraphics` (PNG, JPEG, PDF).
- The template may not contain `\DocumentMetadata`; the engine sets it for PDF/A (`a-2b`, `a-3b`).
- Packages are those of the TeX Live image the deployment offers; nothing is installed at run
  time. The tested image (TeX Live 2026, scheme `small`) lacks `lastpage`, for example.
- A LaTeX template is a program that can read files in its container; see
  [0001](../decisions/0001-latex-only-with-isolating-runner.md).

## Formatting

The filters `money`, `number`, `date` (DOCX, ODT, LaTeX) and the Typst helpers follow one table
([0006](../decisions/0006-small-locale-table.md)):

| Locale | Number | Money | Short date | Long date |
|---|---|---|---|---|
| `de`, `de-*` | `1.234,50` | `1.234,50 €` | `29.11.2026` | `29. November 2026` |
| `de-CH` | `1'234.50` | `1'234.50 CHF` | `29.11.2026` | `29. November 2026` |
| `fr`, `fr-*` | `1 234,50` | `1 234,50 €` | `29/11/2026` | `29 novembre 2026` |
| everything else | `1,234.50` | `€1,234.50` | `11/29/2026` | `November 29, 2026` |

Rounding is half away from zero on the decimal a person reads. Dates must be exactly
`YYYY-MM-DD` and real calendar dates. An unknown locale is formatted as English today; the next
milestone plans to refuse it instead ([next-milestone.md](../next-milestone.md), planned).

Templates should not compute amounts. Take totals from the data.

## Formats that are not supported

Only the four engines above exist. There is no engine for IDML, spreadsheets, presentations or
HTML documents, and no conversion from ODT to PDF without LibreOffice.
