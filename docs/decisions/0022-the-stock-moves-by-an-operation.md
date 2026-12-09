# 0022 — The stock of earlier versions moves by a repeatable operation, not a lifecycle hook

- Status: accepted
- Date: 2026-12-09

## Context

Up to 0.1.9 jobs and runs lay in the room `tpl`. From 0.2.0 on they lie in the request room of
their requester ([0021](0021-rights-through-rooms-without-conditions.md)), so the stock of a
tenant has to move once. The kernel offers lifecycle hooks (`activate`, `upgrade`) that run in
sections, but while such a hook has not finished the new version is held back in the tenant
(`module.upgrade_pending`), and a hook that fails on one object holds it back for good. A failing
write also aborts the whole order of a call: the kernel has no savepoints, so a call cannot skip
one object and keep the rest of its work.

## Decision

1. The module declares no lifecycle hook. The operation `upgradeStock {next?, retryFailed?, limit?}` moves
   the stock; a module administrator (whoever may create `tpl:Settings` in the room `tpl`) calls
   it until an answer has no `more`. It works as the carrier `tpl:system`.
2. Each call does a bounded part (by default 50 jobs and runs, at most 100; 20 pages of the room
   `tpl`; request rooms for 20 accounts; no new object after 5 seconds) and answers counters,
   `more` and `next`.
3. The work is found by listing what still lies in the room `tpl`. A run from the beginning over a
   stock that was brought over writes nothing.
4. A failing write answers `tpl.upgrade_object_failed` with a `next` that starts where the call
   began and names the object in `skip`. The call with that `next` passes the object over and
   writes a mark `tpl:UpgradeFailure`; later runs pass marked objects over. A mark is written only
   after a real failed attempt. `retryFailed` deletes the marks and tries again.
5. Errors that say nothing about the one object (`order.retry`, `module.…`, `rights.denied`,
   `placement.denied`, `placement.no_target`, `room.…`, `grant.…`) are passed on unchanged and
   never mark; the caller repeats the call. Three failures with the same error id in one run stop
   it (`tpl.upgrade_systemic`; `lock.held` does not count, it is a matter of one object): a cause
   that hits many objects is fixed once, not marked object by object. After that, the caller
   fixes the cause and runs again without `next` and without `retryFailed`; marked objects are
   passed over, the rest is tried. `retryFailed` only retries the marked objects.
6. Frozen objects move: placing and removing do not change an object. They are counted.
7. The rooms need no hook: the kernel creates the module's rooms when it loads the module, and its
   rules run places the active templates of the old stock.

## Alternatives considered

- **A lifecycle hook in sections:** holds the new version back in every tenant until it is done,
  and an object that cannot be moved blocks it.
- **Mark an object when it is first seen as possibly difficult:** marks would not mean that a
  write really failed.
- **Find the work by a query on the room:** a query cannot select by room; the room listing can.

## Consequences

- The new version is active in a tenant at once; earlier jobs and runs become visible to their
  requesters only after `upgradeStock` and their next request.
- Operators have one more step after an upgrade, documented in MODULE.md and the operator
  guide.
- Marks lie in the room `tpl` and are read by `tpl:admin`; they stay until a run with
  `retryFailed` clears them.
