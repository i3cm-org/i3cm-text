# 0018 — The final PDF from a DOCX or ODT template always comes from LibreOffice

- Status: accepted, not yet built
- Date: 2026-12-05

## Context

A Word or LibreOffice template is designed in an office program, and later also edited in an office program in the browser. The PDF must look exactly like what was saved there. The built-in converter approximates the layout.

## Decision

1. The final PDF of a DOCX or ODT template is always made by LibreOffice in the office worker.
2. The built-in converter serves previews only, marked as approximate.
3. The attribute that chooses the route today (`pdfRoute`) is meant to go.

## Consequences

- Supersedes the default-route part of [0004](0004-two-routes-docx-to-pdf.md) once built.
- Every tenant that turns DOCX or ODT into PDF needs a drone with the office worker.
- How the filled office file and the PDF relate (one or two stored objects) is an open question of the [next milestone](../next-milestone.md#open-questions).
