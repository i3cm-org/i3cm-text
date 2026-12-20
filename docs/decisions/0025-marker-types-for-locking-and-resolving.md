# 0025 — Marker types for locking and resolving

- Status: accepted for now (implemented on `main`, `tpl` 0.3.0-alpha.1; open to revision when the kernel offers a right of its own for locking)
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
   the document.
3. Neither type is ever attached by the module, and no object of either exists.
4. Every order that takes `tpl:Rendering` off first takes off a marker type that someone attached
   all the same. `retry` and `request` with `document` do the same.

## Alternatives considered

- **Give the drone `write` on `tpl:Rendering`:** it could then write data, attempts and state
  past `store` and `fail`.
- **Check the profile by name:** module code cannot ask for it.
- **One marker type for both roles:** a drone could end failed documents, and a steward could
  report results.
- **Require `tpl:Resolve` for `request` with `document` too:** the call rewrites title, date,
  objects and data of an existing document. It is bound to the rights it uses instead: creating
  documents in the room and writing this document. So the person who works in the room can ask
  again for a failed letter a colleague requested.

## Consequences

- Because both types require `tpl:Rendering`, the answer to "may create" is no once the part is
  taken off. After `store` a drone can no longer identify itself on the document; a repeated call
  is answered by the kernel's `Idempotency-Key`, and without it by `tpl.not_found`.
- Whoever may create a marker type can also really attach it. An attached `tpl:Attempt` blocks
  the document for every drone (`tpl.not_a_renderer`). On a failed document `retry` or `request`
  with `document` takes it off; on an open one only `discard` helps. An attached `tpl:Resolve`
  makes `retry` and `discard` answer `tpl.not_found` for stewards; `request` with `document`
  takes it off.
- The types show in the catalog although no object carries them.
