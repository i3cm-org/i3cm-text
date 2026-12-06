# 0015 — Template packages are checked against allow-lists before filling

- Status: accepted (recorded from the implementation)
- Recorded: 2026-12-05

## Context

A filled DOCX or ODT is later opened by an office program, in the worker `templates-office` by
LibreOffice. A template could lead that program to fetch or read something outside the document:
linked pictures, fields that include files, attached templates, OLE objects, macros.

## Decision

1. Before filling, the engine checks the whole package against allow-lists: entries may only be
   XML parts, pictures and fonts; references must stay inside the package; listed field types and
   elements that fetch content are refused. Hyperlinks are allowed.
2. XML is parsed strictly: no DTDs, no unknown entities, bounded nesting.

## Alternatives considered

- **Deny-lists of known dangers:** miss what is not yet known.
- **Rely on the office program's sandbox only:** the check catches problems before any tool runs.

## Consequences

Some legitimate templates must be cleaned (embed pictures, remove include fields). The checks are
static and not a proof; the deployment still runs the office program without network and with
only its working directory writable.
