# 0009 — A generated document is filed in the room of the source object

- Status: accepted (implemented on `main`)
- Recorded: 2026-12-05

## Context

A generated document holds data of the objects it is about. Who sees the document should follow
who sees those objects, without a configuration per template.

## Decision

1. The new `dms:Document` is filed in the room of the first object of the job; a request without
   objects targets the module room.
2. The caller must be allowed to create a `dms:Document` there; otherwise the request is refused
   before anything is written.

## Alternatives considered

- **An output room per template:** kept as an option for later.

## Consequences

Whoever sees the object sees the document. Data taken from other rooms (followed references, data
operations, several objects) land in the target room; template authors scope their data rules so
that a document holds only what belongs there. The planned next milestone intends an explicit
target room parameter ([next-milestone.md](../next-milestone.md), planned).

Since 0.3: the document is created in that room at the request, without content, not at `store`.
The rule for the room is unchanged. See
[0023](0023-part-type-on-the-document-instead-of-a-job-queue.md).
