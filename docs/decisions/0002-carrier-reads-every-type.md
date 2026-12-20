# 0002 — The module's carrier reads every type

- Status: accepted (applies to `tpl`; kept for `text` unless the next milestone changes it)
- Date: 2026-12-02

## Context

A job is linked to the objects it concerns (`subjects`), and the generated document is linked to
the same objects (`dms:Document.concerns`). The module's carrier `tpl:system` writes these links
inside the operations, and writing a link needs read access to the linked object. A template can
be made for objects of any module, so the module does not know their types in advance.

## Decision

1. The profile `tpl:keeper`, held only by the carrier `tpl:system`, has `read` on every type (`*`)
   in the root room.
2. The carrier writes only inside the module's operations.
3. The right is not passed on to callers: `request` and `startRun` first check, in the caller's
   identity, that the caller can read each object, and read the data in that identity. `store`
   links only the objects the job recorded at the request.

## Alternatives considered

- **A narrower right with fixed type names:** impossible, the types are not known in advance.
- **A condition such as `templateJobs.exists()`:** the carrier must read the object before the
  link exists, so the condition never holds when it is needed.

## Consequences

Activating the module reports rights that reach the root room. The carrier can read more than
any caller; the safety of this rests on the operations checking the caller first, which their
tests cover.

Since 0.3: there are no jobs; the carrier links the document to the objects at the request
(`dms:Document.concerns`) and reads the documents it writes. The decision stands. See
[0023](0023-part-type-on-the-document-instead-of-a-job-queue.md).
