# 0039 — The module reports the failures it knows

- Status: accepted (`tpl` 0.5.0-alpha.2); changes [0035](0035-failures-counted-by-the-kernel.md)
  (errors known at the request no longer wait for a drone)
- Date: 2026-12-24

## Context

Until 0.5.0-alpha.1 module code could not report a failed attempt to the kernel. Two kinds of
failure the module itself knows therefore went through a drone: a document rejected at a limit of
the processing (`rejectedWith`) waited until a drone of its worker took it and reported the
answer `tpl.rejected`; a batch run that could not go on answered the operations drone with an
error marked `params.final`, and the drone reported it. A rejected document whose worker had no
drone running never failed, and a rejected document, once failed, could not be retried: the
kernel's retry put it back with the same `rejectedWith`.

The kernel now offers `fail` to module code: it counts at once, beside the open order, and stays
counted when the operation fails later. It needs read on the object and `write` on the processing
type, or a valid lock of the handle's account by a filter on that type. It cannot report an
object the open order is creating.

## Decision

1. **`stepRun` reports an error that ends the run for good itself**: `fail` with `final` on
   `tpl:RunPending`, with the drone's handle (the drone holds the lock; a report of the carrier
   would meet it), and with the carrier's when the caller holds no lock. It answers
   `{"more": false}`; the drone reports nothing. Only when that report fails does the error go to
   the drone, as before. A call that reports writes nothing of the run in its own order.
2. **A schedule `failRejected` reports rejected documents**, every minute, as the carrier: up to
   50 of the first 200 of the filter `@tpl:rejected`, with the message `<rejectedWith>: <fixed
   text>`. `request` cannot report them, since the document exists only after the caller's order.
   `rejectedDetail` never goes into the message, as it may name data of the document.
3. **The drones' filters leave rejected documents out.** `renderInput` still answers
   `tpl.rejected` for one version, for drones that locked such a document before the update.
4. **The kernel's retry makes a rejected document from the edition in force** where the reason
   can be mended (not at a limit of the data) and the series has an edition in force; the hook
   `onResolve` does it after the kernel took the failure off.

## Consequences

- A rejected document fails within a minute, whether or not a drone of its worker runs.
- Documents the kernel will not take a report for (locked, a refused message) are passed over;
  200 or more of them hold the schedule back, and its answer says so.
- The operations drone needs nothing new for this: an answer `{"more": false}` ends the run's
  work for it, as before.
