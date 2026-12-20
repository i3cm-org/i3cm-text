# Changelog of the module `tpl`

## Unreleased

- Docs: the upgrade from 0.1.x names the operator's step on kernel 0.12.5 or later: accept
  `tpl:user`, which the kernel's `upgrade-012` lists as `dropped`, and install 0.2.3 before
  `--apply`. Version references now say 0.2.3 or 0.2.x.

## 0.2.3 (2026-12-09)

- **Fixed: `upgradeStock` failed with `order.duplicate_ref`** as soon as one call created the
  request rooms of two or more accounts. The kernel keeps local references for the whole module
  order, across its orders; every request room created now has a reference of its own. The test
  host checks local references the same way.

## 0.2.2 (2026-12-09)

- First published release of 0.2: the same module code as 0.2.0, released with a signed module
  package `tpl`. Operators install 0.2.3, which fixes the `order.duplicate_ref` defect of 0.2.2;
  everything said under 0.2.0 applies.
- The tags `v0.2.0` and `v0.2.1` have no package: the release workflow did not yet allow this
  repository to publish the module `tpl`, and the checks of 0.2.1 failed on a test that compared
  the module version with a fixed string. That test now compares it with the crate version.

## 0.2.0 (2026-12-09)

For kernel 0.12.4 or later (`minKernel`, module interface `i3cm:module@0.11.0`); requires `dms`
0.5.1 or later. A kernel from 0.12 on no longer loads 0.1.9, whose profiles carry conditions.
After the upgrade, call `tpl:upgradeStock` in each tenant until an answer has no `more`
([MODULE.md, Upgrading from 0.1.x](MODULE.md#upgrading-from-01x)).

- Rights through rooms instead of conditions
  ([decision 0021](docs/decisions/0021-rights-through-rooms-without-conditions.md)). New rooms
  `tpl/active` and `tpl/requests` (created by the kernel); placement rule `activeTemplate`; new
  profile `tpl:requester`, whose rights name no room; `tpl:user` reads templates in
  `tpl/active`; `tpl:keeper` gains the rows for the rule, request rooms, assignments and
  bringing the stock over. Profiles say whom they are for (`assign`).
- `request` and `startRun` create jobs and runs in the caller's request room and assign
  `tpl:requester` there on first use (an assignment object naming its profile).
- The document's room is chosen in three steps; new error `tpl.target_ambiguous` (422). A
  request without objects no longer needs read access to the room object `tpl`.
- Hook `guardJobDelete`: only `done` or `failed` jobs can be deleted, by anyone
  (`tpl.job_open`, 409).
- New operation `upgradeStock {next?, retryFailed?, limit?}` for module administrators: moves
  the jobs and runs of earlier versions into request rooms, in budgeted calls that can be
  repeated (50 objects by default, request rooms for 20 accounts, 5 seconds); an object that
  cannot be moved is marked with the new type `tpl:UpgradeFailure` after a real failed attempt
  and passed over until a run with `retryFailed`. Errors that are not about one object are
  passed on and never mark; three failures with the same error id (other than `lock.held`)
  stop the run. New errors
  `tpl.upgrade_object_failed`, `tpl.upgrade_mark_failed` and `tpl.upgrade_systemic` (409). No lifecycle hook: nothing
  holds the new version back in a tenant
  ([decision 0022](docs/decisions/0022-the-stock-moves-by-an-operation.md)).
- An agent a person invited cannot be given `tpl:requester` by module code: `request` and
  `startRun` answer `tpl.requester_reserved` (409); a tenant administrator assigns it.
- `tpl.no_module_room` now covers all three rooms and names the missing one in `params.room`.
- Module interface `i3cm:module@0.11.0`: files travel as tickets (`tk_…`); `store` takes the
  drone's ticket and attaches the document's content with a ticket of its own.
- Behaviour changes against 0.1.9: [MODULE.md, Upgrading from 0.1.x](MODULE.md#upgrading-from-01x).
- Tests: a stateful model of the kernel (`World`) with the catalog the kernel's `typecat` writes.
- CI against kernel `v0.12.4`, with `typecat check`; a tag `v<x.y.z>` packs the module, and the
  release job signs and publishes the package.

Open:

- Measure the cost of one page of `startRun` against the kernel's time budget for an operation.
- A test against a running kernel 0.12.4 (the unit tests run against a model of the kernel).
- A mutation run over the room and right rows: each change must make a unit test fail.
