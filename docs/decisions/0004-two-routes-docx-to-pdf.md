# 0004 — Two routes from DOCX to PDF; LibreOffice is the default

- Status: accepted
- Recorded: 2026-12-05

## Context

A DOCX or ODT template often has to end as a PDF. The PDF should look as in the office program.
A converter inside the WebAssembly component (`office2pdf`, layout by Typst) is fast and needs no
tool, but its layout is close to Word's, not identical, and it has one main author and a fast
release pace. LibreOffice is faithful but needs a tool container.

## Decision

1. There are two routes, chosen per template by `pdfRoute`: `office` converts with LibreOffice in
   the worker `templates-office`; `worker` uses the built-in converter of the worker `templates`.
2. The default is `office`.
3. The built-in converter is an optional build feature (`docx-pdf`), off in the default build.
4. ODT goes to PDF only through LibreOffice.

## Alternatives considered

- **ONLYOFFICE as converter:** AGPL, usable only as an external tool.
- **Gotenberg:** recent reports of server-side request forgery.
- **Other native converters:** not buildable for WebAssembly.

## Consequences

Faithful PDFs need a drone with LibreOffice. A template with `pdfRoute` `worker` fails at a drone
with the default build. The planned next milestone intends to keep only the LibreOffice route for
final documents and the built-in converter for previews; see
[next-milestone.md](../next-milestone.md) (planned, not built).
