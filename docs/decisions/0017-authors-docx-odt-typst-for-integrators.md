# 0017 — Authors maintain templates in DOCX and ODT; Typst is for integrators

- Status: accepted, not yet built
- Date: 2026-12-05

## Context

People who maintain templates in a tenant are rarely programmers. Typst is a markup and programming language; Word and LibreOffice files can be edited by anyone who writes letters.

## Decision

1. People who maintain templates do so as DOCX or ODT files, uploaded and tried out.
2. Typst templates are written by integrators and by modules.
3. Using an active template stays open to every user, whatever its engine.

## Consequences

- The module needs a rule about who may write which engine; that rule is about roles, not a security boundary. Templates stay untrusted.
- Whether LaTeX (and plain text templates) fall under the same rule as Typst is an open question of the [next milestone](../next-milestone.md#open-questions).
