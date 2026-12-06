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

The module requires `base` and `dms` (both always active). Activation creates the room `tpl`,
the profiles and the carrier `tpl:system`. The module brings rights that reach the root room (its
carrier files documents in every room and reads every type to link them), so activation reports
them as `red`; that is expected ([0002](../decisions/0002-carrier-reads-every-type.md)).

## Profiles

Assign the profiles to groups (or accounts) with `POST /v1/assignments`:

| Profile | Give to | Allows |
|---|---|---|
| `tpl:user` | everyone who asks for documents | read active templates and their assets; ask for documents; read own jobs and runs; delete own finished jobs |
| `tpl:author` | people who write templates | everything of `user`; create, change, activate, retire and delete templates and assets |
| `tpl:admin` | people who decide which data operations templates may call | keep `tpl:Settings` |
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

`tpl:admin` does not include `user` or `author`; it only decides about data operations.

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

## Rights in detail and what changes next

Today some rights of the module carry conditions: `tpl:user` reads a template only while it is
`active` and sees only the jobs it requested. The next milestone plans to replace conditions by
rooms (active templates in their own room, requests in their own rooms). That is **planned, not
built**; see [../next-milestone.md](../next-milestone.md).
