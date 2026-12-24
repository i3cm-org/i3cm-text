# Tenant administration

A tenant administrator activates the module `tpl`, decides who may use, write and administer
templates, names who looks after failed documents, keeps the list of data operations templates
may call, and creates the drone accounts that render documents. Everything goes through the
kernel's API; three pages of the module in the browser frame help with templates ("Maintain
templates"), failed documents ("Handle failed documents") and the configuration ("Template
settings"). The kernel's own tenant administrator guide explains profiles, assignments and drone
accounts in general.

| Page | Content |
|---|---|
| this page | activation, profiles, the steward, configuration, drone accounts |
| [templates.md](templates.md) | templates and assets, base templates of other modules, everyday tasks |

## Activate the module

```sh
curl -X POST -H "Authorization: Bearer $TOKEN" $SERVER/v1/modules/tpl/activate
```

The module requires `base`, `dms` and `tasks`; all three must be active in the tenant. Activation
creates the rooms `tpl`, `tpl/active` and `tpl/requests`, the profiles and the carrier
`tpl:system`. The module brings rights that reach the root room (its carrier creates documents in
every room and reads every type to link them; the drone's profile reads the part `tpl:Rendering`
in every room), so activation reports them as `red`; that is expected
([0002](../decisions/0002-carrier-reads-every-type.md)).

This page describes version 0.4.0-alpha.1, for kernel 0.12.7 or later. Since 0.3 there is no job
queue: a request creates the `dms:Document` at once, without content, and a drone sets the
content later ([0023](../decisions/0023-part-type-on-the-document-instead-of-a-job-queue.md)).
Since 0.4 the caller creates that document with its own rights and needs `tpl:issuer` for it
([0031](../decisions/0031-documents-created-with-the-callers-rights.md)).

**After an upgrade from 0.3.x**, nobody can ask for a document until you have assigned
`tpl:issuer` (see [Who may ask for documents](#who-may-ask-for-documents)). Call `upgradeStock`
as below until an answer has no `more`, then read the last answer:

- `renderingRooms.rooms` lists the rooms where documents wait or have failed, with counts (at
  most 50 rooms, from at most 1000 documents; `more` if there are others). Assign `tpl:issuer`
  there to whoever asks, and check `tpl:steward` there.
- `requestRooms` counts empty request rooms deleted (`removed`) and those kept with runs (`kept`).
- `jobType` is `"free"` when no job of 0.2 is left. If it is `"held"`, `jobs.left`,
  `jobs.frozen` and `jobs.marked` say why: run again, unfreeze the frozen jobs, clear the marked
  ones with `{"retryFailed": true}`. Tell the operator; a later version removes the type
  `tpl:Job`.
- Assign `tpl:generatedReader` to the drone account of a module that looks for its finished
  documents.

**After an upgrade from 0.2.x**, bring the stock over once: as `tpl:admin`, assigned as usual
with the profile's rooms (or as tenant administrator), call `upgradeStock` until an answer has no `more`:

```sh
curl -X POST -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
     -d '{}' $SERVER/v1/modules/tpl/ops/upgradeStock
# then again with {"next": <next of the answer>} while the answer has "more": true
```

The operator's part comes first: stopping the drones and installing the kernel and the modules
(see [../operator/README.md](../operator/README.md#from-02x-to-03x)). From 0.2.x the operation turns the
open jobs of 0.2 into documents waiting for their rendering, deletes done and failed jobs (the
documents of done jobs stay), links runs to their documents and moves the `dataOperations` of
`tpl:Settings` into `tpl:Config`. Then:

- **Report the numbers to the operator**, added up over all answers: `jobs.dropped.failed` and
  `jobs.dropped.incomplete` (jobs deleted without a document; whoever needs such a document asks
  for it again) and `jobs.rehomed` with `rehomedIds` (the target room of these jobs was gone;
  their documents lie in the room `tpl`).
- If the last answer has `failed` above 0, the objects in `failedIds` could not be brought over
  and are marked (`tpl:UpgradeFailure` in the room `tpl`). Each mark carries a task for the role
  `tpl:admin`, with the step and the cause in its subject. Clear the cause and run again with
  `{"retryFailed": true}`; that deletes the marks and their tasks and tries the objects again.
- **Assign `tpl:steward`** (see [The steward](#the-steward)).
- Check that each drone account holds `tpl:renderer` with the profile's rooms (see
  [Drone accounts](#drone-accounts)).

Details: [MODULE.md, Upgrading from 0.2.x](../../MODULE.md#upgrading-from-02x) and
[`upgradeStock`](../../MODULE.md#upgradestock).

## Profiles

Assign the profiles to groups (or accounts) with `POST /v1/assignments`:

| Profile | Give to | Allows |
|---|---|---|
| `tpl:user` | everyone who asks for documents | read active templates and their assets. Own runs come with `tpl:requester`, which the module assigns by itself |
| `tpl:issuer` | everyone who asks for documents, **at the rooms where the documents go** | create the part `tpl:Rendering`, that is: ask for documents there. Reads nothing |
| `tpl:generatedReader` | the drone account of a module that looks for its finished documents, at the rooms where they lie | read the part `tpl:Generated` |
| `tpl:requester` | **nobody by hand** (see below) | read own runs in the own request room |
| `tpl:author` | people who write templates | everything of `user`; create, change, activate, retire and delete templates and assets |
| `tpl:admin` | people who decide which data operations templates may call | keep `tpl:Config`; call `upgradeStock` and read its failure marks with their tasks |
| `tpl:steward` | people responsible for the making of documents, **per room** (see [The steward](#the-steward)) | see failed documents with their data and error and their tasks; end them with `retry` or `discard` |
| `tpl:renderer` | drone accounts only | read the part `tpl:Rendering` of documents in every room, templates and assets; lock documents waiting for their rendering and report results |
| `tpl:keeper` | nobody: only the module's carrier holds it | — |

```sh
curl -X POST -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
     -d '{"profile": "tpl:user", "carrier": "<group id>"}' $SERVER/v1/assignments
```

Two things a user needs from elsewhere:

- **The right to create a `dms:Document`** in the room where the document goes (the room of the
  first object the document is about). `tpl:user` does not include it; without it, or without
  `tpl:issuer` there, the request fails with `tpl.no_target_rights`.
- **Read access to the objects** the document is about. What the user cannot read is not in the
  data.

`tpl:admin` does not include `user` or `author`; it only decides about data operations and
brings the stock over after an upgrade.

A user does not read the part `tpl:Rendering`, not even of a document they asked for: it holds
the data. They see the document without a file and ask `tpl:state {"document"}` how far it is
(`open`, `failed`, `done`), and `tpl:runState {"run"}` for a run.

**Agents a person invited** cannot be given `tpl:requester` by the module; their `startRun`
answers `tpl.requester_reserved` (a single `request` needs no request room and works). Create the room below `tpl/requests` named by the agent's
account id and assign `tpl:requester` to the agent there; that is the one other case for an
assignment by hand.

**Never assign `tpl:requester` by hand.** The module assigns it to each account at the account's
own request room (a room below `tpl/requests` named by the account's id) at its first run.
Assigned at `tpl/requests`, at `tpl` or at `root` with `profileRooms: false`, it lets its holder
read every account's runs. Assigned the usual way, with the profile's rooms, it gives nothing.
The one exception: an account that already reads its request room for another reason (for
example a right on `base:Room`) is not assigned `tpl:requester` by the module and does not see
its runs; assign `tpl:requester` to that account at its own request room only.

**Taking `tpl:user` away does not end access to one's own runs.** The account keeps
`tpl:requester` at its request room. When you take `tpl:user` from an account, also end its
`tpl:requester` assignment at `tpl/requests/<account id>` (find it with `GET /v1/assignments`).

### Who may ask for documents

Asking needs three rights in the room where the document goes: `create` on `dms:Document`
(from `dms`), `tpl:issuer`, and `tpl:user` to read the template. Reading finished documents'
`tpl:Generated` is a separate right, `tpl:generatedReader`; `tpl:issuer` gives no read right at
all ([0030](../decisions/0030-requesting-separate-from-reading-generated.md)).

`tpl:issuer` names no room: it acts where you assign it and below. Assign it at each room where
documents are made, with the room in the assignment:

```sh
curl -X POST -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
     -d '{"profile": "tpl:issuer", "carrier": "<group or account id>", "room": "<room id>"}' \
     $SERVER/v1/assignments
```

- **People** get it through their groups.
- **Agent and drone accounts** that ask get it by the same call; the profile's `assign` hint is
  for user interfaces only.
- **The carrier of another module** that calls `tpl:request` as its carrier is the caller: assign
  `tpl:issuer` and `tpl:user` to the carrier's account, unless that module declares these rights
  for its carrier itself (its documentation says so).
- **`tpl:generatedReader`** is assigned the same way, at the rooms where a module's finished
  documents lie, to that module's drone account. Without it its filter finds nothing.

Do not assign `tpl:issuer` at the root unless everyone with `create` on `dms:Document` anywhere
may ask for documents there.

**Never give anyone `delete` on `tpl:Rendering`** (in a profile of your own, or through `*`),
except the module's carrier, which has it already. With it, someone could take the part off a
document the carrier made and attach one of their own past the module's checks. For the same
reason a document with the mark of another module whose type the carrier may not delete is not
deleted by `tpl:discard` (`tpl.foreign_type`): have the mark taken off first, or give the
carrier `tpl:system` `delete` on the mark's type.

## The steward

A document that finally fails (the worker reports a lasting error, the third attempt fails, or a
limit was reached at the request) stays in its room without content, in the state `failed`, and
gets a task for the role `tpl:steward`
([0024](../decisions/0024-tasks-only-for-final-failures.md)). Someone must hold that role, or
nobody sees these tasks.

**Assign `tpl:steward` twice:**

1. **At each room where documents are made** (the rooms of the objects documents are about, and
   the room `tpl` for documents without objects), with `profileRooms: false`. The profile's
   rights on `tpl:Rendering`, `tasks:Task` and `tpl:Resolve` name no room, so they act where the
   profile is assigned and below, and nowhere else. A steward sees and ends only the failed
   documents of those rooms.
2. **Once at the root, the usual way, with the profile's rooms** (`profileRooms: true`). The
   profile's right to read templates and assets names the room `tpl`. An assignment at a room
   (step 1) makes every right of the profile act at that room instead, so it does not reach the
   templates. The assignment with the profile's rooms gives exactly that right at `tpl`; the
   rights without a room act nowhere in it.

```sh
# 1. at a room where documents are made
curl -X POST -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
     -d '{"profile": "tpl:steward", "carrier": "<group id>", "room": "<room id>"}' \
     $SERVER/v1/assignments
# 2. once, with the profile's rooms: reading templates
curl -X POST -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
     -d '{"profile": "tpl:steward", "carrier": "<group id>"}' $SERVER/v1/assignments
```

An assignment that names a `room` acts at that room (`profileRooms: false` in the assignment
object); one without acts at the rooms the profile's rights name (`profileRooms: true`). The
kernel's tenant administrator guide describes assignments in full.

`retry` and `discard` work without the second assignment: the module's carrier checks the
template. The steward needs it to look at the template that failed.

Do not assign `tpl:steward` at the root with `profileRooms: false`: its holder would read the
data of every waiting or failed document and the task part of every object in the tenant.

**The page "Handle failed documents"** is listed for every holder of `tpl:steward`, whatever
the room it is assigned at (and for guardians and tenant administrators, for whom it may be
empty). It shows only the failed documents of the rooms where the steward reads them, grouped
by template and error id, without the title of a document: when it was requested, the attempts,
the error id and the beginning of its id. A row opens its details: the error text, the data as a
download and the buttons for this document. The steward selects one, a group or all loaded
documents and calls "Retry" or "Discard"; the page sends them 50 at a time and lists what was
done and what was refused, with a text for each refusal. A document refused with `tpl.no_data`
failed at the request and holds no data: it cannot be retried. Discard it; whoever needs it asks
for it again. If a call fails as a whole (say, a drone holds a lock), the page stops, keeps the
rest selected and marks the document the error names: leave it out and try again.

What a steward does:

| Step | How |
|---|---|
| Find failed documents | the page "Handle failed documents", the filter `@tpl:failedRenderings` (type `tpl:Rendering`), or the tasks with the role `tpl:steward` in the task list of the module `tasks`. The subject of a task is the template's name and the error id; it never names the document's title |
| Read the cause | the text `tpl:renderingError` of the document (in the aspect `renderings`: `error.txt`, next to `data.json`) |
| Try again with the same data | `tpl:retry {"document"}` or `{"documents": […]}`, at most 50. The document goes back to `open` with the template as it is now; the usual occasion is a corrected template. Documents that failed at the request hold no data (`tpl.no_data`): discard them; whoever needs them asks for new ones |
| Give up | `tpl:discard {"document"}` or `{"documents": […]}`: deletes the document. Whoever asked for a document may also discard it, open or failed |

`retry` and `discard` take the task off; the module never sets a task to `done`,
and `tasks` lets nobody close a task with a role. Only a link made under `tasks` before
0.7.0-alpha.10 (the task put into a series or under a whole) can keep the module from taking its
task off. The upgrade to `tasks` 0.7.0-alpha.11 removes the series links and names a task it
cannot handle in `failed` of its sync answer, which the operator passes on to you; a link under a
whole (`parent`/`subtasks`) is unlinked by hand. A tenant administrator removes such a link with
one `unlink` per end, as the [operator guide of `tasks`][tasks-upgrade] describes. Until then a
new failure does not update such a task; find the document with the filter
`@tpl:failedRenderings`. After that an account with `tasks:worker`, or a tenant administrator,
takes the task off the document: first unlink the task's own ends `assignees`, `editor`,
`escalateTo` and `concerns` and take a `tasks:Deadline` off, then detach `tasks:Task`. A steward
may assign the task to themselves or attach a deadline, as the profiles of `tasks` allow; the
module clears that away with the task. The tasks are ordinary rows in the task list of `tasks`;
a row does not open the page "Handle failed documents" yet.

Three rules follow from how the kernel treats objects with several types:

- **Fix first, then move.** A failed document carries a task, and moving it needs rights on the
  task as well. Besides, a failed document moved to a room where no steward is assigned drops out
  of every steward's view. Retry or discard it first, or assign a steward in the target room.
- **A waiting or failed document cannot be frozen** (`tpl.rendering_pending`, 409): a frozen
  document takes no content. Freeze it once it is made.
- **A document someone put a file into** while it waited ends its rendering: when a drone
  reports it, the module takes off its parts and the document stays with its file. If it had
  failed already (it shows in `@tpl:failedRenderings`), the steward of its room, or whoever
  asked for it, calls `tpl:discard`: the document stays with its file (`released` in the
  answer). After that it can be frozen.
- **Delete a waiting or failed document with `tpl:discard`.** A direct delete needs `delete` on
  every type of the object, also on `tpl:Rendering`, which no profile for people gives. If a
  drone holds the lock on an open document, `discard` fails with the kernel's `lock.held`; call
  again when the lock has run out.

## Configuration: which data operations templates may call

A template's data rule can name an operation of another module that computes the data (for
example `sales:invoiceData`). Such an operation runs with the rights of the person who asks for
the document, and the template's author chooses it. The tenant therefore decides which operations
are fit for that ([0012](../decisions/0012-data-operations-allow-list.md)).

**The page "Template settings"** (under administration, for whoever may write `tpl:Config` in the
room `tpl`: `tpl:admin` and tenant administrators) shows the list, one operation per line, each a
data operation of another module (`ns:…Data`, for example `sales:invoiceData`). Saving creates the
configuration where there is none and otherwise changes it against the state read; if someone else
changed it meanwhile, the page shows their state and keeps the input. The page is transitional: it
goes when the kernel's shared settings page shows a module's configuration to whoever may write it
([0029](../decisions/0029-transitional-settings-page.md)).

The same through the API:

```json
{"ops": [{"op": "create", "room": "<id of room tpl>",
          "types": {"tpl:Config": {"dataOperations": ["sales:invoiceData"]}}}]}
```

- `tpl:Config` is the module's configuration: one object per tenant, in the room `tpl`, kept by
  `tpl:admin`. It is reached through the page "Template settings", through the object API
  (create it once, then update it) and through `GET /v1/modules/tpl/config`.
- Without a configuration, no data operation is allowed (`tpl.operation_not_allowed`).
- Names must have the form `ns:…Data` and belong to another module.
- Changes apply from the next request.
- Do not delete the configuration on a kernel before 0.12.9: such a kernel still counts the
  deleted object, so creating it again fails with `config.exists`, for tenant administrators too.
  To empty it, save an empty list instead.
- `tpl:Config` replaces `tpl:Settings` of 0.2. `upgradeStock` moves the lists of the settings
  objects into the configuration and deletes them; until it has run, the module reads both, so no
  permission lapses in between. Do not create `tpl:Settings` any more.

## Drone accounts

Documents are made only by drones. Create one drone account per worker you use, with the profile
`tpl:renderer`, and configure it with the filter of its worker:

```sh
curl -X POST -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
     -d '{"name": "templates-office-1", "profiles": ["tpl:renderer"]}' $SERVER/v1/drones
```

| Worker | Filter for the drone configuration |
|---|---|
| `templates` | `@tpl:openRenderings` |
| `templates-office` | `@tpl:openOfficeRenderings` |
| `templates-latex` | `@tpl:openLatexRenderings` |

The answer shows the token once; hand it to the operator who runs the drone. Which workers and
tool containers are available is the operator's decision (see
[../operator/README.md](../operator/README.md)). A template whose worker has no drone in your
tenant produces documents that stay without content, waiting.

Assign `tpl:renderer` the usual way, with the profile's rooms, as the call above does: its rights
on documents name `root`, because a waiting document lies in the room it goes to. A drone account
of 0.2 whose assignment was made at the room `tpl` with `profileRooms: false` finds no work
outside that room; end that assignment and assign the profile again. A drone account reads the
data of every waiting or failed document of the tenant; give the profile to drone accounts only.

## Rights in detail

No right carries a condition
([0021](../decisions/0021-rights-through-rooms-without-conditions.md)). Active templates lie in
`tpl/active` as well, placed there by a rule; `tpl:user` reads them there. Each account's runs
lie in its own request room below `tpl/requests`. A document lies in the room it goes to from the
request on; who reads that room sees it, first without a file. Its data are in the part
`tpl:Rendering`, which only drones and the stewards of the room read.

Create templates in the room `tpl`, not in `tpl/active`: a template created in `tpl/active` is
readable by every user whatever its status. The full list of changes against 0.2 is in
[MODULE.md, Upgrading from 0.2.x](../../MODULE.md#upgrading-from-02x); for an upgrade from
0.1.x see [Upgrading from 0.1.x](../../MODULE.md#upgrading-from-01x).

[tasks-upgrade]: https://github.com/i3cm-org/i3cm-tasks/blob/main/docs/operator/README.md#upgrading-to-070-alpha10-tasks-with-a-role-linked-into-a-series
