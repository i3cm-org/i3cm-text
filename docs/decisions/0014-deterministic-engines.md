# 0014 — Engines are deterministic and touch no file system, network or clock

- Status: accepted (recorded from the implementation)
- Recorded: 2026-12-05

## Context

Templates are untrusted and run for many tenants. Generated documents must be checkable: the same
template and data should give the same file, today and later.

## Decision

1. The engines take all inputs in memory and never open files or sockets or read a clock.
2. The document date is an option set by the host (from the job's document date); workers refuse a
   task without a valid date instead of falling back to a default.
3. PDF timestamps and identifiers are derived from the inputs; archives carry fixed timestamps.

## Alternatives considered

- **Use the current date as default:** silent, and the output would change from day to day.

## Consequences

The same input gives the same bytes, which tests check. Hashes of template and data identify a
document's origin. Callers must always give a date.
