# Changelog of the module `tpl`

## 0.2.0 (pre-build, not released)

Needs kernel support that is not released yet: rooms with paths below their parent, assignments
as objects created by module code, placement rules and lifecycle hooks that answer in sections.
Not tagged until it passes against such a kernel.

- Rights through rooms instead of conditions
  ([decision 0021](docs/decisions/0021-rights-through-rooms-without-conditions.md)). New rooms
  `tpl/active` and `tpl/requests`; placement rule `activeTemplate`; new profile `tpl:requester`;
  `tpl:user` reads templates in `tpl/active`; `tpl:keeper` gains the rows for the rule, request
  rooms, assignments and the migration.
- `request` and `startRun` create jobs and runs in the caller's request room and assign
  `tpl:requester` there on first use.
- The document's room is chosen in three steps; new error `tpl.target_ambiguous` (422).
- Hook `guardJobDelete`: only `done` or `failed` jobs can be deleted, by anyone
  (`tpl.job_open`, 409).
- Hook `migrate012` on `activate` and `upgrade`: moves jobs and runs of earlier versions into
  request rooms; `tpl.migration_too_large` (409) on kernels without answers in sections.
- `tpl.no_module_room` now covers all three rooms and names the missing one in `params.room`.
- Behaviour changes against 0.1.9: [MODULE.md, Upgrading from 0.1.x](MODULE.md#upgrading-from-01x).
- Tests: a stateful model of the kernel (`World`) with the module's catalog; the catalog comes
  from `tools/prebuild-catalog.mjs` until the kernel's `typecat` knows placement rules.

Open before the release:

- Measure the cost of one page of `startRun` and of `migrate012` against the kernel's time
  budget for an operation.
- A mutation run over the room and right rows: each change must make a unit test fail.
