# 0025 — Marker types for locking and resolving

- Status: accepted (`tpl` 0.3.0-alpha.1; points 2 and 4 changed in 0.4.0-alpha.1; point 2 widened in 0.5.0-alpha.1, see the note at the end; open to revision when the kernel offers a right of its own for locking)
- Date: 2026-12-20

## Context

A drone must lock a document that waits for its rendering, and the operations of the drone
(`renderInput`, `store`, `fail`) must know that their caller is a drone. `retry` and `discard`
must know that their caller is responsible for failed documents. The kernel gives a lock to
whoever reads a part of the object and may write it, or may create a type that can be attached to
it and is not attached yet. Module code can ask whether the caller may do something on an object;
it cannot ask which profiles the caller holds.

In 0.2 the type `tpl:Attempt` served the drone this way, on jobs.

## Decision

1. `tpl:Attempt` stays, now requiring `tpl:Rendering`. The profile `tpl:renderer` may create it.
   That gives the drone the lock on a document with `tpl:Rendering`, and the three drone
   operations accept only a caller who may create it on the document.
2. `tpl:Resolve` is new, also requiring `tpl:Rendering`. The profile `tpl:steward` may create it;
   `retry` and `discard` accept such a caller. `discard` also accepts the account that asked for
   the document. Since 0.4.0 `discard` deletes with the module's carrier where the carrier may
   delete every type of the document, and otherwise with the caller's own rights (a mark of
   another module the carrier may not delete); if neither may, it refuses with
   `tpl.foreign_type`. It first ends the link of a run to the document, as the carrier
   ([0031](0031-documents-created-with-the-callers-rights.md)).
3. Neither type is ever attached, and no object of either exists: a `before` hook on `create`
   (`guardMarker`), which the kernel runs on attach as well, refuses both for everyone. Hooks do
   not change what `may` answers, so the right still marks its holder.
4. Every order that takes `tpl:Rendering` off first takes off a marker type that someone attached
   all the same. `retry` does the same (and did `request` with `document`, until 0.4.0).

## Alternatives considered

- **Give the drone `write` on `tpl:Rendering`:** it could then write data, attempts and state
  past `store` and `fail`.
- **Check the profile by name:** module code cannot ask for it.
- **One marker type for both roles:** a drone could end failed documents, and a steward could
  report results.
- **Require `tpl:Resolve` for `request` with `document` too:** the call rewrote title, date,
  objects and data of an existing document. It was bound to the rights it used instead: creating
  documents in the room and writing this document. The call is gone since 0.4.0.
- **Let `discard` always delete as the carrier:** the carrier would then need `delete` on every
  mark of every module that asks, or would lend its rights to delete a type of another module.

## Consequences

- Because both types require `tpl:Rendering`, the answer to "may create" is no once the part is
  taken off. After `store` a drone can no longer identify itself on the document; a repeated call
  is answered by the kernel's `Idempotency-Key`, and without it by `tpl.not_found`.
- Attached, a marker type would block the document: a `tpl:Attempt` for every drone, a
  `tpl:Resolve` for every steward. The hook keeps them off; one attached all the same by a path
  of the kernel that runs no hooks is taken off with `tpl:Rendering`.
- The right to create a marker type also lets its holder lock the document: a steward can hold
  up drones in its rooms, a drone can hold up `retry` and `discard`, until the lock runs out.
- The types show in the catalog although no object carries them.

## Since 0.5

`tpl:Resolve` requires `tpl:Rendering` or `tpl:Run`: the right to create it at a run lets a
steward retry or cancel that run (`retryRun`, `cancelRun`, the hook `guardRunCancel`). A failure the
kernel holds is resolved in its failure list, which needs `delete` on the failure type, not
`tpl:Resolve` ([0035](0035-failures-counted-by-the-kernel.md)). `tpl:Attempt` is unchanged; the
drone's lock now also leaves out documents in the kernel's waiting time.
