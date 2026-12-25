# 0040 — One transaction per series in the upgrade

- Status: accepted (`tpl` 0.5.0-alpha.2)
- Date: 2026-12-24

## Context

`upgradeStock` brought a template of 0.4 over in one order of its own (edition 1, assets, in
force), and its waiting documents later, in the step `documents`, each in the order of its call. A
call that stopped in between left a series in force whose documents still named the template hash
of 0.4, and a failure of one write rolled back the whole call and needed a second call to mark the
object.

The kernel now offers explicit transactions to module code: requests that stay pending across
calls and one end that applies all of them or none, with a count of the objects a transaction
touched. Module code cannot read the pending state.

## Decision

1. **Each template of 0.4 goes over in one transaction with its waiting documents**: the first
   request makes edition 1 (in every room of the template but `tpl/active`), the next ones bring
   the waiting documents over, 100 per request, then the transaction ends. A refusal at a request
   or at the end marks the series in the same call; the step goes on with the next series.
2. **The id of the open transaction lies at the server**, in one `tpl:UpgradeState` in the room
   `tpl`, written as the last step of the call that opens it; `next` (form 4) carries it too. A new
   run rolls back the transaction the state names and begins its series again; at most one
   transaction of `upgradeStock` is open per tenant.
3. **A request applied whose note was lost is found by the count of objects**: every document a
   request brings over is one object the transaction did not know; the growth over the noted count
   is walked off page by page from the noted position, so a call that sent several pages before
   its answer was lost sends none of them again. An end the kernel still runs (`ending`) is waited
   for.
4. **Held locks wait, lost transactions begin again**: a temporary conflict stops the call
   (`waiting`), three calls without progress mark the series; a transaction lost three times marks
   it with `tpl.upgrade_tx_lost`.
5. **A series with more than 2 000 waiting documents** keeps them outside its transaction
   (`largeSeries`); they go over in the step `documents` as before.
6. **`dryRun`** runs the step `templates` with ends `dry_run` and rollbacks, writes nothing of the
   stock and names the series that would fail. It notes its open transaction in a second
   `tpl:UpgradeState` (`dry: true`), so the rule below does not take it for left behind.
7. **Transactions of the carrier that nobody names** (not `tpl:UpgradeState`, not a run) and older
   than a minute are rolled back, by `upgradeStock` and by the schedule `failRejected`.

## Consequences

- A series and its waiting documents change together; nothing of a series is in force before its
  end.
- A call that fails after a request but before its answer leaves the transaction open; the same
  `next` goes on with it. A call that fails after its begin rolls the transaction back where its
  code still runs; one that crashed leaves it to the rollback after a minute, and until then the
  series waits without a mark.
- The state object needs create, write and delete on `tpl:UpgradeState` for the carrier, and
  `place` on `tpl:Edition` for edition 1 in several rooms.
