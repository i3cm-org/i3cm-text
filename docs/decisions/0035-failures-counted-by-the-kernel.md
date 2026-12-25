# 0035 — Failures are counted by the kernel; errors known at the request wait for the drone

- Status: accepted (`tpl` 0.5.0-alpha.1, kernel 0.13.0-alpha.1); open to revision when module code
  can report a failure to the kernel; item 5 changed by
  [0038](0038-drones-lock-and-report-without-write.md); errors known at the request and the
  final errors of runs are reported by the module since
  [0039](0039-the-module-reports-the-failures-it-knows.md)
- Date: 2026-12-24

## Context

Up to 0.4 the module counted failed attempts itself (`tpl:fail`, `attempts`, `state`), with its own
rules and without a waiting time. Kernel 0.13 counts attempts of a processing type
(`@retries`), keeps the object out of the drones' locks for a waiting time, attaches a failure type
at the limit, and offers a failure list in which administrators retry or discard. Module code
cannot report a failure itself, and the kernel's `fail` asks the reporting account for `write` on
the processing type.

## Decision

1. `tpl:Rendering` and `tpl:RunPending` are processing types with three attempts. Drones report to
   the kernel (`POST /v1/objects/{id}/fail`) with `<errorId>: <description>` and `final` from
   `params.final`. `tpl:fail` goes.
2. The hook `onFailure` attaches the task when the kernel attaches the failure type; `onResolve`
   takes it off when the failure is resolved; after the kernel's discard the empty document stays
   with a task (hooks of other modules in the kernel's order still read it).
3. **An error the module knows at the request** (a limit of the processing) does not refuse it:
   the document gets `rejectedWith` and a fixed text, and waits until a drone of its worker takes it;
   `renderInput` then answers `tpl.rejected` as final.
4. A failure the kernel holds is resolved only in the failure list (`tpl:admin`). The module's
   `retry` and `discard` refuse such a document with `tpl.kernel_resolves`.
5. The drone accounts hold `write` on the part they work on, only for the kernel's `fail`; the hook
   `guardRenderingWrite` refuses every other write by them (`tpl.rendering_readonly`).

## Alternatives considered

- **Keep counting in the module:** two counts of the same thing, and no waiting time.
- **Refuse requests at a limit:** the caller's rights, target and form are right; the limit is a
  matter of processing ([0023](0023-part-type-on-the-document-instead-of-a-job-queue.md)).
- **A second right for `fail` that writes nothing:** asked of the kernel; until it comes, the hook.

## Consequences

- A document rejected at the request waits for a drone of its worker before it shows as failed.
- Attempts below the limit are not shown.
- Discarding in the failure list leaves the empty document with a task; whoever may delete
  documents in its room deletes it.
- When module code can report a failure, points 3 and 5 can go.
