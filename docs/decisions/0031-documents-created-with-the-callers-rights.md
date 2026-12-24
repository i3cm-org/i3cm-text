# 0031 — Documents are created with the caller's rights and may carry another module's mark

- Status: accepted (`tpl` 0.4.0-alpha.1); the task at a limit changed by [0035](0035-failures-counted-by-the-kernel.md)
- Date: 2026-12-24

## Context

Up to 0.3 the module's carrier created every document after checking the caller. The caller's
check and the carrier's write could differ: the carrier reads every type and may create documents
everywhere, so each link and each attribute of the document had to be checked by the module
itself. A module that asks for documents wants them to carry a part type of its own (a mark, for
example "not sent yet") from the start, and wants several documents of one operation to hold
together or not at all. The carrier would need rights on every such mark.

The kernel runs a `commit` hook once per object at the end of the operation, in the identity of
the operation's caller.

## Decision

1. `request` writes the document in the caller's own order: one `create` with `dms:Document`,
   `tpl:Rendering`, its texts and links, and the mark if given. The kernel checks every right
   and link against the caller. The target check is
   `may(room, "create@dms:Document+tpl:Rendering")`.
2. `request` takes `mark: {type, values?, links?}`. The module checks its form and refuses a type
   of `tpl`, `dms:Document`, `tasks:Task`, a link with a reference of `tpl` and more than 20
   links; the kernel checks the rest. The
   module never writes the mark afterwards; `store` sets `tpl:Generated.generatedAt`, so the
   module that asked finds its finished documents by a filter of its own.
3. `request` also takes `data` (given data, without the template's data rule) and `room` (the
   target room, checked like any other).
4. At a limit of the processing the caller's order creates the failed document, and the carrier
   attaches the task in a second order of the same operation.
5. `startRun`, `store`, `fail`, `retry`, the upgrade and the run's links stay writes of the
   carrier. `discard` deletes with the carrier where it may, else with the caller's rights.
6. A module may also attach `tpl:Rendering` in an order of its own. The hooks hold it to the rules
   of `request`: `guardRendering` (before attach: the order's identity reads and writes the
   document, which has no content and no `tpl:Generated`) and `checkRendering` (at commit:
   template, its state, worker, requester, data present and within 4 MiB). `checkRendering`
   leaves out documents the carrier created, or when the carrier is the caller, because commit
   hooks run in the identity of the operation's caller. `renderInput` checks worker and size once
   more.
7. `request` with `document` (asking again for a failed document) is gone: `retry`, or `discard`
   and a new request.

## Alternatives considered

- **Keep the carrier's write and add the mark as the carrier:** the carrier would need rights on
  every mark of every module, and a caller could set links through the carrier it may not set
  itself.
- **Let the requesting module attach its mark after `request`:** two orders; a document could
  exist without the mark, and the module could not find it.
- **Forbid attaching `tpl:Rendering` past `request`:** the kernel offers no way to reserve a part
  type to a module's operations; hooks are the means it has.

## Consequences

- Callers need `tpl:issuer` (see [0030](0030-requesting-separate-from-reading-generated.md));
  the update to 0.4 breaks asking until it is assigned.
- The carrier of a module that asks as its carrier needs `tpl:issuer` and `tpl:user`, or its
  module declares the rows itself.
- With `data`, or a document a module creates itself, the template's data rule does not apply;
  the hooks check form, not content.
- Deleting a marked document needs `delete` on every type of it. The requester's `discard` of a
  document whose mark the carrier may not delete would need `delete` on `tpl:Rendering`, which
  must not be given to anyone but the carrier (with it the part could be taken off a document the
  carrier made and attached anew past `checkRendering`). Such a document is refused until the
  mark is taken off, or the carrier gets `delete` on the mark's type. A later version may change
  this.
- `checkRendering` runs in the identity of the operation's caller. It accepts as requester that
  caller or the identity that created the document, so a module may call `tpl:request` with its
  carrier inside a person's operation; it leaves out documents the carrier created.
- The task at a limit is a second order; an answer of the kernel at the limit could replace it
  later.

## Since 0.5

A request at a limit no longer attaches a task in a second order: the document carries
`rejectedWith`, a drone reports it as final, and the task follows the kernel's failure
([0035](0035-failures-counted-by-the-kernel.md)). The caller's order also names the edition in
force ([0034](0034-the-requester-names-the-edition.md)).
