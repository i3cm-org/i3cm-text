# 0011 — Data are read at the request, with the requester's rights, and stored with the job

- Status: accepted (recorded from the implementation); points 2 and 3 changed with 0.3, see the note at the end
- Recorded: 2026-12-05

## Context

A document is asked for by a person and made later by a drone. The drone has its own account and
rights. If the drone read the objects, the document would show what the drone may see, at render
time, not what the person may see when asking.

## Decision

1. The data are read in the caller's identity, at the request. What the caller cannot read is not
   in the data.
2. The data are stored with the job as canonical JSON (sorted keys), at most 4 MiB, with a SHA-256
   `dataHash`. The drone renders from this text and does not read the objects.
3. The text is cleared when the job ends; the hash stays on the job and on `tpl:Generated`.

## Alternatives considered

- **The drone reads the objects:** wrong rights and wrong moment.

## Consequences

Documents are reproducible from their recorded data while the job is open and checkable by hash
afterwards. Omitted objects are left out without notice today. Earlier versions of a job object
may still hold its data, as every version in i3cm does.

Since 0.3: there is no job. The data are stored on the document itself, as the text
`tpl:renderingData` of the part type `tpl:Rendering`
([0023](0023-part-type-on-the-document-instead-of-a-job-queue.md)), excluded from `grep` and from
the full-text search. `store` ends the text; the hash stays in `tpl:Generated`. On a failed
document the data stay, so that the document can be made again without reading anew
([0024](0024-tasks-only-for-final-failures.md)). Data over 4 MiB no longer refuse the request:
the document is created in the failed state, without data.
