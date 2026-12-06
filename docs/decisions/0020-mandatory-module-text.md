# 0020 — Templates, runs and results move into the mandatory module `text`

- Status: accepted, not yet built
- Date: 2026-12-05

## Context

Making texts and documents from data through templates is needed by every installation. Kernel 0.12 also refuses rights with conditions, which `tpl` uses.

## Decision

1. The types for template, run and result go into a mandatory module named `text`, which takes over `tpl`.
2. Its product repository is `i3cm-org/i3cm-text`.
3. Filling text formats with escaping is done by the kernel crate `i3cm-text`; the module calls it.

## Consequences

- `tpl` is not developed further once `text` is built; how tenants with `tpl` move over is an open question of the [next milestone](../next-milestone.md#open-questions).
- The module's own crates keep names other than `i3cm-text`.
