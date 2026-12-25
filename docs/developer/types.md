# Types of the module `tpl`

The types are declared in `i3cm/types/templates.ts`, the profiles, filters and hooks in
`i3cm/module.ts`, the aspects in `i3cm/aspects/templates.ts`. This page gives the overview; every
attribute, every right and every rule is in [MODULE.md](../../MODULE.md#types).

## Series, editions, assets

| Type | What it is | Key attributes |
|---|---|---|
| `tpl:Template` | A series: what a template is for, and which edition is in force. Never frozen | `name`, `kind`, `purpose` (unique per room among series in use), `forType`, `current` |
| `tpl:Edition` | One state of a series: the template file (content), its technique and its parts | `template`, `number` (published), `engine`, `output`, `pdfRoute`, `pdfStandard`, `eInvoice`, `locale`, `dataRule`, `titlePattern`, `proof`, `legacyHash`; texts `description`, `sample` |
| `tpl:Asset` | A file an edition uses, by the name the template uses; part of its edition | `edition`, `name`, `role` |
| `tpl:Retired` | Part type of a series no longer offered | `retiredSince`, `reason`, `retiredBy` |

A draft is an edition that is not frozen (at most one per series). A published edition is frozen
and numbered; the edition in force is the target of `current`; a proof is frozen and carries
`proof`. Only the module's carrier freezes an edition (`publish`, `proof`). The other attributes of
`tpl:Template` (`engine` … `titlePattern`, `status`) and its content are kept for the stock of 0.4.

## Documents

| Type | On | What it is |
|---|---|---|
| `tpl:Rendering` | `dms:Document` | A document still to be made: series, **edition**, requester, worker, `requestedAt`, `dataHash`, `proof`, `run`, `rejectedWith`; texts `renderingData`, `rejectedDetail`. Processing type of the renderers (`@retries(3)`, failure context `tpl:render`), `@noFreeze`, `@movesWithHost` |
| `tpl:Generated` | `dms:Document` | What made a document: `edition`, `dataHash`, `engine`, `toolVersion`, `run`, `generatedAt`. `template` and `templateHash` only on documents of 0.4 |
| `tpl:RenderingFailure` | `dms:Document` | Declared and attached by the kernel at the limit of `tpl:Rendering`: `message` (`<errorId>: <description>`), `attempts`, `failedAt` |
| `tpl:Attempt`, `tpl:Resolve` | — | Never attached; whoever may create them may lock a rendering (`tpl:Attempt`, drones) or end a failed document or run (`tpl:Resolve`, stewards) |

Fields of 0.4 on `tpl:Rendering` (`state`, `templateHash`, `attempts`, `errorId`, text
`renderingError`) are kept for the stock.

## Runs

| Type | What it is |
|---|---|
| `tpl:Run` | A batch run in its target room: series, edition, requester, `total`, `targetRoom`, `documentDate`, `selectedUntil`, `created`; texts `selected`, `selection`, `mark`. Runs of 0.4 keep `filter`, `cursor`, `renderedDocuments` |
| `tpl:RunPending` | Work for the operations drone: `phase` (`check`, `create`), `done`, `tx`. Processing type (`@retries(3)`, failure context `tpl:run`) |
| `tpl:RunPendingFailure` | Declared and attached by the kernel at the limit of `tpl:RunPending` |
| `tpl:RunMissing` | What phase `check` found missing: `count`, text `missing` (at most 1 000 entries) |
| `tpl:RunReport` | Stays after the end: `created`, `outcome` (`created`, `cancelled`, `closed`), `endedAt` |
| `tpl:RunCancel` | Whoever asked for the run, or a steward there, wants it stopped |

Documents point to their run: `tpl:Rendering.run` while they wait, `tpl:Generated.run` once made.

## Configuration and the stock

| Type | What it is |
|---|---|
| `tpl:Config` | The module's configuration in a tenant (room `tpl`): `dataOperations` |
| `tpl:UpgradeFailure` | Mark of an object `upgradeStock` passed over: `objectId`, `step`, `cause`; carries a task for `tpl:admin` |
| `tpl:UpgradeTicket` | A pickup ticket for the file of a template of 0.4, taken by `upgradeStock` in one call for the transaction of a later one (`template`, `ticket`, `version`, `tries`); written by the carrier only, read by no profile of the module (an account with `read` on every type in `tpl` or `history` there can see the ticket, valid for at most 24 hours) |
| `tpl:UpgradeState` | The state of `upgradeStock` at the server: the open transaction of the series it brings over (`tx`, `template`, `startedAt`); one object in `tpl`, and one with `dry: true` for dry runs |
| `tpl:Job`, `tpl:Settings` | Types of 0.2, kept so that `upgradeStock` can take them apart; no code creates them |

## Tasks

The module attaches a `tasks:Task` (role, no person) in three cases: when the kernel attaches
`tpl:RenderingFailure` (role `tpl:steward`, subject `<series name>: <errorId>`); when it attaches
`tpl:RunPendingFailure` (for the requester, `tpl:admin` or `tpl:steward`, by the cause); and with a
mark of `upgradeStock` (role `tpl:admin`). The hook `onResolve` takes the first two off when the
failure is resolved. See [MODULE.md, Failures](../../MODULE.md#failures).

## Profiles

| Profile | For |
|---|---|
| `tpl:user` | Using series: reads series, editions, assets, `tpl:Retired` in `tpl`; acts at the room it is assigned at (`tpl` or below), or at `tpl` when assigned at the root without a room |
| `tpl:issuer` | Asking for documents: creates `tpl:Rendering`; assigned at the target rooms |
| `tpl:generatedReader` | A module's drone that finds its finished documents: reads `tpl:Generated` |
| `tpl:runner` | Starting and stopping batch runs in the target rooms |
| `tpl:producer` | The operations drone `templates-run` |
| `tpl:requester` | Runs of 0.4 in their request rooms; assigned by the module no more |
| `tpl:author` | Writing series, drafts, assets; retiring; no `freeze` |
| `tpl:admin` | Configuration, `upgradeStock`, the kernel's failure list |
| `tpl:steward` | Failed documents and runs in its rooms |
| `tpl:renderer` | The rendering drones |
| `tpl:keeper` | Only the carrier `tpl:system` |

The rights row by row: [MODULE.md, Profiles and the carrier](../../MODULE.md#profiles-and-the-carrier).

## Filters and aspects

Filters: `@tpl:toRender`, `@tpl:toRenderOffice`, `@tpl:toRenderLatex` (without documents the
module rejected), `@tpl:rejected` (rejected and not reported yet), `@tpl:failedRenderings`, `@tpl:runPending`, `@tpl:activeTemplates`. Aspects: `templates`
(series with their editions and assets), `runs`, `renderings`. See
[MODULE.md, Filters and aspects](../../MODULE.md#filters-and-aspects).
