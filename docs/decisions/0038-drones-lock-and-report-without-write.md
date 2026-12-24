# 0038 — Drones lock and report without write

- Status: accepted (`tpl` 0.5.0-alpha.2); changes item 5 of
  [0035](0035-failures-counted-by-the-kernel.md)
- Date: 2026-12-24

## Context

In 0.5.0-alpha.1 both drone accounts held `write` on the part they work on (`tpl:Rendering`,
`tpl:RunPending`), only because the kernel's `fail` asked for it. A hook (`guardRenderingWrite`)
refused every other write by such an account. The kernel runs `before` hooks for every type of
an object, so the hook had to decide from the operation which part was written, and an account
the tenant gave `write` on `tpl:Rendering` could not attach the part by hand to a document that
already existed.

The kernel's `fail` now also accepts a report under a valid lock of the caller by a filter on the
processing type, without `write`; one lock covers one counted attempt, a repeat under it answers
`"counted": false`. A lock by filter needs read and the right to create a type that could be
attached to the object and is not.

## Decision

1. `tpl:renderer` and `tpl:producer` hold no write right. The renderer locks documents through the
   right to create `tpl:Attempt`, the operations drone runs through the right to create the new
   marker type `tpl:RunAttempt`; both report to the kernel's `fail` under that lock.
2. `stepRun` and `failRun` accept a caller that may create `tpl:RunAttempt` on the run.
3. `guardRenderingWrite` goes. Accounts with `write` on `tpl:Rendering` are the carrier and accounts
   the tenant gives it; `checkRendering` holds their changes to the rules of the part.
4. A new `before` hook `guardRunWrite` at `tpl:Run` refuses, past the carrier, every write to the
   parts of a run (`tpl:Run`, `tpl:RunPending`, `tpl:RunMissing`, `tpl:RunReport`: creating,
   attaching, taking off, updating, their texts, the run's own links). Writes to other parts of a
   run pass: a person may work on the task at a run. Taking off `tpl:RunPending` is how the
   kernel's failure list discards a run; `checkRun` lets it through only together with the
   kernel's failure type.

## Alternatives considered

- **One marker type for both drones:** a renderer account could then lock runs and the operations
  drone documents.
- **Keep `write` and the hook:** the hook would have to keep telling the parts apart from the
  operation, and a tenant administrator could still not attach a rendering by hand.

## Consequences

- A drone reports a failed attempt only for objects it holds locked, once per lock.
- The task at a run can be edited by people.
- The known limitation "an account that may write `tpl:Rendering` cannot attach it by hand" goes.
