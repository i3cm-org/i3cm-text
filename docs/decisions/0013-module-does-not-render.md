# 0013 — The module does not render; every document goes through a drone

- Status: accepted for now (a known limitation; instant rendering is an open question of the next milestone)
- Recorded: 2026-12-05

## Context

Rendering can take from milliseconds (Typst) to minutes (LibreOffice, pdfLaTeX), needs tools for
two of three workers, and must be bounded in time and memory. Module code runs inside the
kernel's order, under its deadline.

## Decision

1. The module's operations open jobs; they never render.
2. Drones render every document with the job's worker and report through `store` and `fail`.
3. Failures that may pass are retried up to three attempts.

## Alternatives considered

- **Render in the operation:** blocks the order, impossible for the tool workers.

## Consequences

Every document, also a single letter, waits for a drone; an instance without the drone of a
worker keeps those jobs open. There is no synchronous rendering and no preview through the
module today. Whether previews or documents may be rendered instantly is an open question of the
next milestone ([next-milestone.md](../next-milestone.md)).

Since 0.3: the operations create the document without content instead of opening a job; a drone
still renders every document. See
[0023](0023-part-type-on-the-document-instead-of-a-job-queue.md).
