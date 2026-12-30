# Tenant administration

A tenant administrator activates the module `tpl`, decides who may use, write and administer
templates, who starts batch runs and who looks after failed documents, keeps the list of data
operations templates may call, and creates the drone accounts that render documents. Everything
goes through the kernel's API; three pages of the module in the browser frame help with templates
("Maintain templates"), failed documents ("Handle failed documents") and the configuration
("Template settings"). The kernel's own tenant administrator guide explains profiles, assignments
and drone accounts in general.

This page describes version 0.5.0-beta.5, for kernel 0.13.0-beta.5 or later.

| Page | Content |
|---|---|
| this page | activation, the update from 0.4, profiles, the steward and failures, configuration, drone accounts |
| [templates.md](templates.md) | series, editions and assets, base templates of other modules, everyday tasks |

## Activate the module

```sh
curl -X POST -H "Authorization: Bearer $TOKEN" $SERVER/v1/modules/tpl/activate
```

The module requires `base`, `dms` and `tasks`; all three must be active in the tenant. Activation
creates the rooms `tpl` and `tpl/requests`, the profiles and the carrier `tpl:system`. The module
brings rights that reach the root room (its carrier creates documents in every room and reads every
type to link them; the drone profiles reach the part they work on in every room), so activation
reports them as `red`; that is expected ([0002](../decisions/0002-carrier-reads-every-type.md)).

## After the update from 0.4

**Nobody can ask for a document until `upgradeStock` has run** (`tpl.not_converted`). Call it at
once, as an account with `tpl:admin` (or as tenant administrator). It must be a person's account:
an agent account gets `operation.human_only` (409).

```sh
curl -X POST -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
     -d '{}' $SERVER/v1/modules/tpl/ops/upgradeStock
# then again with {"next": <next of the answer>} while the answer has "more": true
```

Then read the last answer and act on it:

- **`failed`, `failedIds`**: objects passed over, each with a task for `tpl:admin` (a template whose
  assets share a name, or whose `purpose` another series of the room has). Fix them and run with
  `{"retryFailed": true}`.
- **`activeRoom`**: `upgradeStock` moves `tpl:user` from the room `tpl/active` of 0.4 to `tpl`
  (same holder, same mask), before the series leave that room, ends the assignments of other
  modules' profiles there where it may (only profiles whose rights its carrier holds there; the
  others are marked and stay) and deletes the room once it is empty. What it did is named in the
  answers of the calls that did it (`moved`, `ended`, `left`, `refused`); the last answer names
  what is left at the room: `{"removed": true}`, or `kept` with `assignments` and their `profiles`.
  A holder of `tpl:user` at `tpl` reads every series in `tpl` and below, drafts and retired ones
  included: where the old room meant a limit, end the assignment at `tpl` and assign `tpl:user` at
  the rooms meant. The room stays while it holds what the module leaves: `tpl:author` and other
  `tpl` profiles (assign them again at `tpl` or below and end the old ones by hand, a later version
  moves them), other modules' profiles the module may not end, and copies of agents a person
  invited (end them by hand; such a copy acts nowhere once the series are out, so assign
  `tpl:user` to the agent at `tpl` first). Then run `upgradeStock` again. A room named `active`
  that your administrators made below `tpl` is left alone (`unconfirmed`). `tpl:issuer`, `tpl:runner` and
  `tpl:generatedReader` name no room, as in 0.4: assigned at the root with the profile's rooms they
  act nowhere; assign them at the rooms where documents are made (or lie).
- **`documents.rejected`**: documents that waited for a template that changed after the request, or
  that was a draft. Retry them with the edition in force before the schedule reports them as
  failed: `tpl:retry {"documents": [...], "edition": "current"}` (publish a draft first); after
  that, `tpl:admin` retries them in the kernel's failure list.
- **`runs.closed`**: batch runs of 0.4 that were not through; have them started again.
- **`stock`**: `"converted"` once everything is brought over. The report counts the whole stock,
  in sections over as many calls as it needs.

What changes for the people in the tenant:

- **Changing a template** now means: make a draft, change it, try it with a proof, publish it (see
  [templates.md](templates.md)). A change counts only after publication; a waiting document is made
  from the edition in force when it was asked for. Asking for a document from a draft is no longer
  possible; use a proof.
- **Holders of `tpl:user`** see drafts and retired series of their room as well; they can use only
  the edition in force.
- **Failed documents** are counted by the kernel, with a waiting time between attempts. Documents
  that had failed in 0.4 show as failed again once a drone has taken them once.
- **Batch runs** need `tpl:runner` and a drone for batch runs (below).

The order of the whole update, with the operator's steps, is in
[../operator/README.md](../operator/README.md#from-04x-to-050-beta5).

## Profiles

| Profile | Assign to | Allows |
|---|---|---|
| `tpl:user` | everyone who uses templates, **at `tpl` or at a room below it** (an assignment at the root without a room acts at `tpl` and below) | read the series of that room, their editions and assets; `request` and `startRun` use the edition in force |
| `tpl:issuer` | persons and accounts who ask for documents, **at the rooms where documents are made** | create `tpl:Rendering`, the part a requested document carries |
| `tpl:runner` | people who start batch runs, at the target rooms | start runs, read them, cancel their own |
| `tpl:generatedReader` | the drone account of a module that looks for its finished documents, at the rooms where they lie | read `tpl:Generated` |
| `tpl:author` | people who write templates, at `tpl` or a room below | everything of `user`; create series, write drafts and assets, publish, retire, make proofs. No `freeze`: the module publishes |
| `tpl:admin` | module administrators (persons), **at the root without a room**: each of its rights acts at the room it names, `tpl` for the configuration and the root for the failure list; assigned at `tpl`, all its rights act at `tpl` only and the failure list stays empty | the configuration, `upgradeStock`, the marks of `upgradeStock`; **the kernel's failure list** for documents and runs of this module |
| `tpl:steward` | people responsible for the making of documents, **per room** (see [The steward](#the-steward)) | see failed documents and runs with their data, failure and tasks; `retry`, `discard`, `retryRun`, `cancelRun` |
| `tpl:renderer` | drone accounts that render | see [Drone accounts](#drone-accounts) |
| `tpl:producer` | the drone account for batch runs | see [Drone accounts](#drone-accounts) |
| `tpl:requester` | nobody | runs of 0.4 in their request rooms; the module assigned it, and assigns it no more. Never assign it by hand |
| `tpl:keeper` | nobody | only the carrier `tpl:system` |

Whoever asks for a document follows it with `tpl:state {"document"}` (`open`, `rejected`,
`failed`, `done`), and a run with `tpl:runState {"run"}`. People without `tpl:steward` do not read
the part `tpl:Rendering`, not even of their own documents.

### Who may ask for documents

In the room where the document goes, whoever asks needs `create` on `dms:Document` (from `dms`, for
example `dms:clerk`), `tpl:issuer`, and `tpl:user` at the room of the series. For a batch run also
`tpl:runner` in the target room, and **the carrier `tpl:system` needs `create` on the mark's type**
of each module that starts runs with a mark, in the target rooms (assign it a profile of that module
that gives it).

The carrier of a module that asks with its carrier needs the same rights: either its module
declares them, or you assign `tpl:issuer` and `tpl:user` to the carrier's account.

**Never give any profile `delete` on `tpl:Rendering`, and never `write` on `tpl:Rendering` or
`tpl:RunPending` to people.** The first would let the part be taken off a document and attached anew
past the checks; the drones hold the second only to report failures, and a hook refuses every other
write.

### Rooms below `tpl`

You may create rooms below `tpl` and keep series there, for example per department. Assign
`tpl:user` and `tpl:author` at such a room for the people who use or write its series. Editions and
assets lie in the room of their series. A `purpose` is unique per room. Moving a series to another
room does not take its editions along: create series where they belong.

## The steward

A document whose rendering fails three times (or once for good) gets the kernel's failure and a
task for the role `tpl:steward`; a batch run that stops gets a task as well. Assign the profile
twice:

```sh
# 1. at a room where documents are made
curl -X POST ... -d '{"profile": "tpl:steward", "holder": "<person>", "room": "<target room>", "profileRooms": false}' $SERVER/v1/assignments
# 2. once, with the profile's rooms: reading series and editions
curl -X POST ... -d '{"profile": "tpl:steward", "holder": "<person>", "room": "<root room>", "profileRooms": true}' $SERVER/v1/assignments
```

The first makes the rights without a room act at that room and below: the steward sees the failed
documents and runs there with their data and failure and the tasks, and may end them. The second
lets the steward read the series and editions in `tpl`.

**Two ways to resolve a failure:**

| Where | Who | What |
|---|---|---|
| The kernel's failure list (contexts `tpl:render`, `tpl:run`) | `tpl:admin` (it holds `delete` on the failure types at the root), assigned to a person: the kernel shows its failure list to no drone and refuses a drone retry and discard (`rights.denied`) | **Retry**: the document waits again and a drone takes it; a run goes on. **Discard**: the empty document stays with a task "empty document after a discard: whoever may delete documents in its room deletes it" (the module deletes nothing inside the kernel's order); a run is closed |
| The module's operations and the page "Handle failed documents" | `tpl:steward` in its rooms | `tpl:retry` for documents the kernel does not hold (rejected from the stock), with `edition` `same`, `current` or a published edition; `tpl:discard` for documents still waiting; `tpl:retryRun`, `tpl:cancelRun` for runs. A document with the kernel's failure is refused with `tpl.kernel_resolves` |

A document rejected at the request (data too large, a reference end too long) is reported to the
kernel as failed by the schedule `failRejected` within a minute; it holds no data and cannot be
retried: discard it, and whoever needs it asks again with less data.

**The page "Handle failed documents"** is listed for every holder of `tpl:steward` and shows the
failed documents of the rooms where the steward reads them.

Everyday rules:

- **Fix first, then move.** A failed document carries a task, which does not move with it; in a
  room without a steward it drops out of every steward's view.
- **A waiting document cannot be frozen** (the kernel's `object.no_freeze`).
- **Delete a waiting document with `tpl:discard`.** A direct delete needs `delete` on
  `tpl:Rendering`, which no profile for people gives.

## Configuration: which data operations templates may call

A data rule can name an operation of another module that computes the data (for example
`sales:invoiceData`). Such an operation runs with the rights of the person who asks for the
document, and the template's author chooses it. The tenant therefore decides which operations are
fit for that ([0012](../decisions/0012-data-operations-allow-list.md)).

**The page "Template settings"** (under administration, for whoever may write `tpl:Config` in the
room `tpl`) shows the list, one operation per line, each a data operation of another module
(`ns:…Data`). The page is transitional
([0029](../decisions/0029-transitional-settings-page.md)). The same through the API:

```json
{"ops": [{"op": "create", "room": "<id of room tpl>",
          "types": {"tpl:Config": {"dataOperations": ["sales:invoiceData"]}}}]}
```

- `tpl:Config` is one object per tenant, in the room `tpl`, kept by `tpl:admin`.
- Without a configuration, no data operation is allowed (`tpl.operation_not_allowed`).
- Changes apply from the next request.
- Do not delete the configuration on a kernel before 0.12.9; save an empty list instead.

## Drone accounts

Documents are made only by drones. Create one drone account per worker you use, with the profile
`tpl:renderer`, and one for batch runs with `tpl:producer`:

```sh
curl -X POST -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
     -d '{"name": "templates-office-1", "profiles": ["tpl:renderer"]}' $SERVER/v1/drones
curl -X POST -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
     -d '{"name": "templates-run-1", "profiles": ["tpl:producer"]}' $SERVER/v1/drones
```

| Drone | Filter for the drone configuration |
|---|---|
| worker `templates` | `@tpl:toRender` |
| worker `templates-office` | `@tpl:toRenderOffice` |
| worker `templates-latex` | `@tpl:toRenderLatex` |
| batch runs `templates-run` | `@tpl:runPending` |

The answer shows the token once; hand it to the operator who runs the drone (configuration in
[../operator/workers-and-drones.md](../operator/workers-and-drones.md#drones)). A series whose
worker has no drone in your tenant produces documents that stay without content, waiting.

- Assign `tpl:renderer` with the profile's rooms: its rights name `root`, because a waiting
  document lies in the room it goes to. The assignment of 0.4 stays; the profile brings its new
  rights along. A renderer account reads the data of every waiting document of the tenant; give
  the profile to drone accounts only.
- **The drone for batch runs reads the selected objects with its own rights.** Give its account,
  besides `tpl:producer`, read rights in the rooms where runs select objects (through the profiles
  of the modules those objects belong to). Objects it cannot read stop the run with
  `tpl.not_readable` and a task for `tpl:admin`.

## Rights in detail

The module grants every right through rooms, without conditions
([0021](../decisions/0021-rights-through-rooms-without-conditions.md)). Series, editions, assets
and the configuration lie in `tpl` (or rooms below it); documents and batch runs lie in their
target rooms. The full table of rights, row by row, is in
[MODULE.md, Profiles and the carrier](../../MODULE.md#profiles-and-the-carrier).
