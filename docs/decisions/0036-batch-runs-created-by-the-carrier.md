# 0036 — Batch runs are created by the carrier for the operations drone

- Status: accepted (`tpl` 0.5.0-alpha.1); supersedes [0027](0027-a-run-holds-its-documents.md) for
  runs of this version
- Date: 2026-12-24

## Context

Up to 0.4 `startRun` created up to 50 documents per call, and the caller continued the run with a
cursor. A caller that stopped left a half run; every page ran in the caller's request; the run lay
in a request room of the caller and needed the profile `tpl:requester`, which only the module could
assign. The drones offer an operations drone that works off a processing type in steps, with the
kernel counting failed steps.

## Decision

1. `startRun` checks the caller's rights once, selects the objects in the caller's identity (at
   most 20 000, over several calls if the time runs out) and has the **carrier** write the run in
   the target room, with the edition in force, the selection and the mark. No document is created
   in the call.
2. The run carries `tpl:RunPending`, the processing type of the operations drone `templates-run`
   (profile `tpl:producer`). `stepRun` first checks every object (phase `check`, 200 per call), then
   creates the documents (phase `create`, 50 per call), each call writing its work and the state in
   one order.
3. Documents point to the run (`tpl:Rendering.run`, then `tpl:Generated.run`); the run counts
   `created`. `tpl:RunReport` stays at the end.
4. `tpl:runner` starts runs; whoever started a run, or a steward there, cancels it (`tpl:RunCancel`,
   attached in the caller's order) or retries it.
5. What phase `check` finds missing stops the run with a final error; the kernel attaches
   `tpl:RunPendingFailure` and the module's hook writes the task.

## Alternatives considered

- **Keep the paging in the caller:** the run depends on the caller staying.
- **One long transaction per run:** not offered to module code in this version.
- **The run holds its documents** (as in 0.4): documents are made by the drones after the run's
  step, and the link on the document is written while it is not frozen.

## Consequences

- A run that is cancelled or fails while creating keeps the documents made so far.
- `startRun` without an `Idempotency-Key` creates a second run when the answer is lost.
- Runs of 0.4 cannot be continued; `upgradeStock` gives them a report.
- No new request rooms; `tpl:requester` remains only for runs of 0.4.
