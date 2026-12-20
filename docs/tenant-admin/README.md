# Tenant administration

A tenant administrator activates the module `tpl`, decides who may use, write and administer
templates, keeps the list of data operations templates may call, and creates the drone accounts
that render documents. Everything goes through the kernel's API; the kernel's own tenant
administrator guide explains profiles, assignments and drone accounts in general.

| Page | Content |
|---|---|
| this page | activation, profiles, settings, drone accounts |
| [templates.md](templates.md) | templates and assets, base templates of other modules, everyday tasks |

## Activate the module

```sh
curl -X POST -H "Authorization: Bearer $TOKEN" $SERVER/v1/modules/tpl/activate
```

The module requires `base` and `dms` (both always active). Activation creates the rooms `tpl`,
`tpl/active` and `tpl/requests`, the profiles and the carrier `tpl:system`. The module brings
rights that reach the root room (its carrier files documents in every room and reads every
type to link them), so activation reports them as `red`; that is expected
([0002](../decisions/0002-carrier-reads-every-type.md)).

This page describes version 0.2.x, for kernel 0.12.4 or later. In 0.1.9, profiles carried
conditions and there were no request rooms.

**After an upgrade from 0.1.x**, bring the stock over once: as `tpl:admin` (or as tenant
administrator) call `upgradeStock` until an answer has no `more`:

```sh
curl -X POST -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
     -d '{}' $SERVER/v1/modules/tpl/ops/upgradeStock
# then again with {"next": <next of the answer>} while the answer has "more": true
```

The operator's part comes first: the kernel upgrade and, on kernel 0.12.5 or later, accepting the
profile `tpl:user` that the kernel's `upgrade-012` lists as `dropped` (see
[../operator/README.md](../operator/README.md#upgrades)). `upgradeStock` does not wait for that
acceptance. Until the kernel has run the module's rules over the tenant's stock after the upgrade,
the call answers `module.upgrade_pending` (409); try again later. It moves earlier jobs and runs
into the requesters' request rooms; a requester sees them again after their next request. If the
last answer has `failed` above 0, the objects in `failedIds` could not be moved and are marked
(`tpl:UpgradeFailure` in the room `tpl`); clear the cause and run again with `{"retryFailed":
true}`. Details: [MODULE.md, `upgradeStock`](../../MODULE.md#upgradestock).

## Profiles

Assign the profiles to groups (or accounts) with `POST /v1/assignments`:

| Profile | Give to | Allows |
|---|---|---|
| `tpl:user` | everyone who asks for documents | read active templates and their assets; ask for documents. Own jobs and runs come with `tpl:requester`, which the module assigns by itself |
| `tpl:requester` | **nobody by hand** (see below) | read own jobs and runs in the own request room; delete own finished jobs |
| `tpl:author` | people who write templates | everything of `user`; create, change, activate, retire and delete templates and assets |
| `tpl:admin` | people who decide which data operations templates may call | keep `tpl:Settings`; call `upgradeStock` and read its failure marks |
| `tpl:renderer` | drone accounts only | read jobs, templates, assets; lock and report jobs |
| `tpl:keeper` | nobody: only the module's carrier holds it | — |

```sh
curl -X POST -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
     -d '{"profile": "tpl:user", "carrier": "<group id>"}' $SERVER/v1/assignments
```

Two things a user needs from elsewhere:

- **The right to create a `dms:Document`** in the room where the document goes (the room of the
  first object the document is about). `tpl:user` does not include it; without it the request
  fails with `tpl.no_target_rights`.
- **Read access to the objects** the document is about. What the user cannot read is not in the
  data.

`tpl:admin` does not include `user` or `author`; it only decides about data operations and
brings the stock over after an upgrade.

**Agents a person invited** cannot be given `tpl:requester` by the module; their `request`
answers `tpl.requester_reserved`. Create the room below `tpl/requests` named by the agent's
account id and assign `tpl:requester` to the agent there; that is the one other case for an
assignment by hand.

**Never assign `tpl:requester` by hand.** The module assigns it to each account at the account's
own request room (a room below `tpl/requests` named by the account's id) at its first request.
Assigned at `tpl/requests`, at `tpl` or at `root` with `profileRooms: false`, it lets its holder
read every account's jobs, including the data of open jobs. Assigned the usual way, with the
profile's rooms, it gives nothing. The one exception: an account that already reads its request
room for another reason (for example a right on `base:Room`) is not assigned `tpl:requester`
by the module and does not see its jobs; assign `tpl:requester` to that account at its own
request room only.

**Taking `tpl:user` away does not end access to one's own jobs.** The account keeps
`tpl:requester` at its request room. When you take `tpl:user` from an account, also end its
`tpl:requester` assignment at `tpl/requests/<account id>` (find it with `GET /v1/assignments`).

A job that is not `done` or `failed` cannot be deleted, not even by an administrator. To end a
job no drone will finish, assign yourself `tpl:renderer` and call
`tpl:fail {"id", "status": "failed", "errorId", "description"}`; then delete it.

## Settings: which data operations templates may call

A template's data rule can name an operation of another module that computes the data (for
example `sales:invoiceData`). Such an operation runs with the rights of the person who asks for
the document, and the template's author chooses it. The tenant therefore decides which operations
are fit for that ([0012](../decisions/0012-data-operations-allow-list.md)):

```json
{"ops": [{"op": "create", "room": "<id of room tpl>",
          "types": {"tpl:Settings": {"dataOperations": ["sales:invoiceData"]}}}]}
```

- Without settings, no data operation is allowed (`tpl.operation_not_allowed`).
- Names must have the form `ns:…Data` and belong to another module.
- The module reads at most 10 settings objects and joins their lists. Keep one.
- Changes apply from the next request.

## Drone accounts

Documents are made only by drones. Create one drone account per worker you use, with the profile
`tpl:renderer`, and configure it with the filter of its worker:

```sh
curl -X POST -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
     -d '{"name": "templates-office-1", "profiles": ["tpl:renderer"]}' $SERVER/v1/drones
```

| Worker | Filter for the drone configuration |
|---|---|
| `templates` | `@tpl:openJobs` |
| `templates-office` | `@tpl:openOfficeJobs` |
| `templates-latex` | `@tpl:openLatexJobs` |

The answer shows the token once; hand it to the operator who runs the drone. Which workers and
tool containers are available is the operator's decision (see
[../operator/README.md](../operator/README.md)). A template whose worker has no drone in your
tenant produces jobs that stay `open`.

## Rights in detail

Since 0.2.0 no right carries a condition
([0021](../decisions/0021-rights-through-rooms-without-conditions.md)). Active templates lie in
`tpl/active` as well, placed there by a rule; `tpl:user` reads them there. Each account's jobs and
runs lie in its own request room below `tpl/requests`. Version 0.2.x needs kernel 0.12.4 or
later.

After an upgrade from 0.1.x: call `upgradeStock` until it has no `more` (see the top of this
page); assign `tpl:user` and `tpl:author` again if the kernel's upgrade did not keep them; users
see their earlier jobs again after their next request. Create
templates in the room `tpl`, not in `tpl/active`: a template created in `tpl/active` is readable
by every user whatever its status. The full list of changes is in
[MODULE.md, Upgrading from 0.1.x](../../MODULE.md#upgrading-from-01x).
