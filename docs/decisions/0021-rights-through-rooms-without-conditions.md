# 0021 — Rights through rooms instead of conditions

- Status: accepted, pre-build pending kernel support (built on a working branch against a model of the kernel; merged and tagged as `tpl` 0.2.0 only against a kernel with rooms by path, assignments as objects, placement rules and lifecycle hooks in sections)
- Date: 2026-12-07

## Context

Up to 0.1.9 the profile `tpl:user` carried five conditions (`when`): read a template while it is
active, read an asset while its template is active, read own jobs and runs (`requestedBy = %me`),
and delete own finished jobs. The kernel's next major version drops conditions on rights: a
tenant cannot be upgraded while an active module still uses them. The module must stay fully
usable, with the same operations, filters, aspects, workers and error ids, and behave as 0.1.9
did as far as rights without conditions allow.

## Decision

1. Every right names a fixed room. No right carries a condition, and no row denies.
2. The module has three rooms: `tpl`, `tpl/active` below it and `tpl/requests` below it.
3. Active templates: a placement rule places a template in `tpl/active` as well while its
   `status` is `active`. `tpl:user` reads templates and assets there; assets follow their
   template as parts.
4. Own jobs and runs: each requesting account gets a request room below `tpl/requests`, named by
   its id, holding its jobs and runs. `request` and `startRun` find or create it as the
   module's carrier and assign the new profile `tpl:requester` to the account at that room. The
   profile's fixed room is `tpl/active`, which holds no jobs, so an assignment made the usual way
   gives nothing.
5. Deleting only finished jobs: `tpl:requester` may delete jobs in its room; a `before` hook on
   deleting a job refuses every job that is not `done` or `failed`, for everyone.
6. The drone and the carrier keep their rights at `tpl`; rights at a room act in every room below.
7. A lifecycle hook moves the jobs and runs of earlier versions from `tpl` into request rooms. It
   assigns nothing: an account gets `tpl:requester` at its next request, when it has shown that
   it still uses templates.
8. The document's room is chosen in three steps: check the caller's right on the object, read the
   object's rooms as the carrier, and if there are several take the one the caller reads and may
   file in; otherwise refuse with `tpl.target_ambiguous`.

## Alternatives considered

- **One room per run, as for batch jobs:** a single `request` is not a run, and the old
  condition was per account.
- **`tpl:requester` with fixed room `tpl/requests`:** anyone assigned it the usual way would read
  every account's jobs, including their data.
- **Assign `tpl:requester` in the migration from `requestedBy`:** an account whose `tpl:user` was
  withdrawn would get its jobs back. The migration cannot read earlier assignments.
- **Check for the assignment itself instead of its effect:** the carrier cannot read which profile
  an assignment carries.
- **A hook instead of the placement rule:** two ways to the same placement would both need
  testing; the package waits for a kernel with placement rules instead.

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
- Until the kernel parts exist, the package is tested against a model of the kernel only and is
  not tagged.
