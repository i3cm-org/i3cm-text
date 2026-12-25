# 0021 — Rights through rooms instead of conditions

- Status: accepted (`tpl` 0.2.0, kernel 0.12.4); point 7 superseded by [0022](0022-the-stock-moves-by-an-operation.md); points 2 and 3 superseded by [0033](0033-a-template-is-a-series-with-frozen-editions.md)
- Date: 2026-12-07

## Context

Up to 0.1.9 the profile `tpl:user` carried five conditions (`when`): read a template while it is
active, read an asset while its template is active, read own jobs and runs (`requestedBy = %me`),
and delete own finished jobs. The kernel's next major version drops conditions on rights: a
tenant cannot be upgraded while an active module still uses them. The module must stay fully
usable, with the same operations, filters, aspects, workers and error ids, and behave as 0.1.9
did as far as rights without conditions allow.

## Decision

1. Every right names a fixed room, except those of `tpl:requester` (point 4). No right carries a
   condition, and no row denies.
2. The module has three rooms: `tpl`, `tpl/active` below it and `tpl/requests` below it.
3. Active templates: a placement rule places a template in `tpl/active` as well while its
   `status` is `active`. `tpl:user` reads templates and assets there; assets follow their
   template as parts.
4. Own jobs and runs: each requesting account gets a request room below `tpl/requests`, named by
   its id, holding its jobs and runs. `request` and `startRun` find or create it as the
   module's carrier and assign the new profile `tpl:requester` to the account at that room. The
   profile's rights name no room, so they act only where it is assigned, and an assignment with
   the profile's rooms gives nothing.
5. Deleting only finished jobs: `tpl:requester` may delete jobs in its room; a `before` hook on
   deleting a job refuses every job that is not `done` or `failed`, for everyone.
6. The drone and the carrier keep their rights at `tpl`; rights at a room act in every room below.
7. A lifecycle hook moves the jobs and runs of earlier versions from `tpl` into request rooms
   (superseded by [0022](0022-the-stock-moves-by-an-operation.md): an operation does it). It
   assigns nothing: an account gets `tpl:requester` at its next request, when it has shown that
   it still uses templates.
8. The document's room is chosen in three steps: check that the caller reads the object, read the
   object's rooms as the carrier and keep those the caller may file in, and if there are several
   take the one the caller reads; otherwise refuse with `tpl.target_ambiguous`.

## Alternatives considered

- **One room per run, as for batch jobs:** a single `request` is not a run, and the old
  condition was per account.
- **`tpl:requester` with fixed room `tpl/requests`:** anyone assigned it the usual way would read
  every account's jobs, including their data.
- **Assign `tpl:requester` in the migration from `requestedBy`:** an account whose `tpl:user` was
  withdrawn would get its jobs back; whether an account still uses templates shows only at its
  next request.
- **Check for the assignment itself instead of its effect:** the effect is what matters to the
  caller; an account that reads its room through another profile needs no second assignment.
- **A hook instead of the placement rule:** two ways to the same placement would both need
  testing; the kernel's placement rules do it.

## Consequences

- The module can be upgraded to a kernel without conditions, and its rights can be read off the
  profiles alone.
- `tpl:requester` assigned by hand at `tpl/requests`, `tpl` or `root` exposes every job; the
  documentation warns, and a kernel feature to reserve a profile to its module is asked for.
- Behaviour changes against 0.1.9 are listed in MODULE.md, "Upgrading from 0.1.x": earlier jobs
  are visible again only after the next request, `user` and `author` may need to be assigned
  again, an open job cannot be deleted by anyone, `tpl.target_ambiguous` is new.
- Two of these changes give more than 0.1.9 did. Whoever loses `tpl:user` keeps
  `tpl:requester` at their request room and still reads their own jobs until an administrator
  ends that assignment. A template an author creates directly in `tpl/active` is readable by
  users in every status (`request` and `startRun` still reject it with
  `tpl.template_inactive`).
- Creating a request room takes the kernel's room-tree lock; concurrent first requests may end
  with `order.retry`, which is safe to repeat.
- The unit tests run against a model of the kernel (`World`) with the catalog the kernel's
  `typecat` writes; the model does not replace a test against the kernel.

Since 0.3: request rooms hold only runs. Documents waiting for their rendering lie in their
target rooms, the drone reads `tpl:Rendering` in every room, and the hook `guardJobDelete` and the
right of `tpl:requester` to delete jobs are gone. See
[0023](0023-part-type-on-the-document-instead-of-a-job-queue.md).

## Since 0.5

The room `tpl/active` and its placement rule are gone
([0033](0033-a-template-is-a-series-with-frozen-editions.md)). `tpl:user` acts where the tenant
assigns it, at `tpl` or a room below it; its right names `tpl`, so an assignment at the root
without a room (as those of 0.4 were) acts at `tpl` and below.
