# 0024 — Tasks only for final failures

- Status: accepted (`tpl` 0.3.0-alpha.1; points 2 and 4 changed in 0.4.0-alpha.1; points 1, 2, 3 and 4 changed in 0.5.0-alpha.1, see the note at the end)
- Date: 2026-12-20

## Context

A document whose rendering failed for good needs a person: someone corrects the template or the
data and has it made again, or decides it is not wanted. In 0.2 a failed job lay in the
requester's room and nobody was told. The module `tasks` is mandatory in every tenant and lets a
module attach a `tasks:Task` to an object and name a profile as the responsible role.

Whoever reads tasks in a room reads the task part of every object there, also on documents they
may not read otherwise.

## Decision

1. A task is attached only when the state of a document becomes `failed`: at a final `fail` (the
   status `failed`, or the third attempt), or at a request that reaches a limit of the
   processing. A failure that will be tried again is no task.
2. The task is attached in the same order that changes the state: `subject`
   `<template name>: <errorId>`, `status` `open`, `role` `tpl:steward`; no assignees, no due date.
   Since 0.4.0 one exception: when `request` reaches a limit, the caller's order creates the
   failed document and the module's carrier attaches the task in a second order of the same
   operation; both hold together or not at all
   ([0031](0031-documents-created-with-the-callers-rights.md)). The task is still written by the
   carrier, the document by the caller.
3. The subject holds neither the document's title nor the worker's description. The details are
   in the text `tpl:renderingError`, which only the role reads.
4. The task ends by being taken off: `retry` takes it off (until 0.4.0 also `request` with
   `document`, which is gone), `discard`
   deletes the document (or takes the task off, where someone put a file into it). Before taking
   it off, the module unlinks the ends a person may have set and the task holds (`assignees`,
   `editor`, `parent`, `series`, `current`, `escalateTo`, `concerns`) and takes off a deadline.
   `tasks` refuses to link a task with a role into a series or under a whole, and its upgrade to
   0.7.0-alpha.11 removes the series links made earlier, a link under a whole is unlinked by hand;
   a task still linked so is left as it is, since `tasks` refuses every change of it.
5. The data of a failed document stay, so that `retry` can make it again from the same data.
6. The state of the module depends on `tpl:Rendering` alone. If someone else took the task off,
   every operation still works, and the failed document is still in the filter
   `@tpl:failedRenderings`. If the document carries a task of someone else already, the module
   attaches none and later takes none off; it knows its own by the role.
7. The profile `tpl:steward` names no fixed room for `tpl:Rendering`, `tasks:Task` and
   `tpl:Resolve`. The tenant assigns it at each room where documents are made; its holder sees
   and ends the failed documents of those rooms only.
8. The marks of `upgradeStock` carry a task for the role `tpl:admin`
   (`upgradeStock: <step> – <cause>`); it ends when a run with `retryFailed` deletes the mark.

## Alternatives considered

- **A task for every reported failure:** most pass on the next attempt; the inbox would fill with
  noise.
- **The title and the error description in the subject:** readers of tasks would learn the titles
  of documents they may not read ("Dismissal …") and fragments of the data.
- **Read rights of the role at the root:** one assignment instead of one per room, but the holder
  would read the data of every waiting document and the task part of every object of the tenant.
- **A write right on tasks for the role:** a task attached by a module ends by being taken off;
  the right would let the holder change every task where it acts. What people may do on a task
  comes from the profiles of `tasks`.
- **Clear the data at the final failure, as 0.2 did:** `retry` would have to read anew, with
  rights that are not the requester's.

## Consequences

- Nobody sees a failed document as a task until `tpl:steward` is assigned in its room. The
  assignment is a step of setting the module up and of the upgrade.
- An assignment at a room makes every right of the profile act at that room. To read the
  templates in the room `tpl`, the steward needs a second assignment, at the root with the
  profile's own rooms.
- A failed document carries a `tasks:Task`, which does not move with its document. Filing it into
  another room needs rights on the task, and in a room without a steward it drops out of every
  steward's view: fix first, then move.
- The data and the error text of failed documents stay until the document is retried or
  discarded. Stewards and the drone read them.
- The module's carrier holds create, write and delete on `tasks:Task` and delete on
  `tasks:Deadline` in every room. It uses them only inside the operations.

## Since 0.5

The kernel counts failed attempts ([0035](0035-failures-counted-by-the-kernel.md)).

- Points 1 and 2: the task is attached by the hook `onFailure` when the kernel attaches
  `tpl:RenderingFailure`, with the subject `<series name>: <errorId>`. A document rejected at the
  request gets its task only once a drone has reported it. A failed run gets a task as well: for
  its requester, for `tpl:admin` or for `tpl:steward`, by the cause.
- Point 3: the details are in the failure's message, read by the steward and `tpl:admin`.
- Point 4: the task ends when the failure is resolved in the kernel's failure list (the hook
  `onResolve` takes it off), or by the module's `retry` and `discard` for documents without the
  kernel's failure.
