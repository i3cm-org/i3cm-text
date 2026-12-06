# 0005 — ODT uses the same tag language as DOCX

- Status: accepted (implemented on `main`)
- Recorded: 2026-12-05

## Context

Authors who use LibreOffice save OpenDocument text. Two tag languages for two office formats
would double what authors learn and what the code must protect.

## Decision

1. ODT templates use exactly the tag language of DOCX templates: `{{ }}`, `{% %}`, `{%p %}`,
   `{%tr %}`, the filters and `image()`.
2. ODT is implemented as a second dialect of the same engine, sharing limits, checks and error ids
   (`docx.…`).
3. PDF from ODT is made only by LibreOffice, not inside the component.

## Alternatives considered

- **A separate engine or syntax for ODT:** more code, more to learn, no benefit.

## Consequences

A template can move between Word and LibreOffice without changing its tags. Error ids say
`docx.` also for ODT files.
