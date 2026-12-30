import type { CarrierDef, FilterDef, HookDef, OperationDef, PageDef, ProfileDef, ScheduleDef } from "@i3cm/lib";

export const module = { name: "tpl", requires: ["base", "dms", "tasks"], version: "0.5.0-beta.5",
  // explicit transactions and fail of module code, the kernel's failure list, `blockers`
  // (asked before every delete) and `clone` (the copy of an edition), all in 0.13.0-beta.1;
  // `query-room` (a query of the objects in one room: upgradeStock reads the assignments of
  // tpl/active and of tpl with it); 0.13.0-beta.5 runs the delete hooks of a part deleted with
  // another module's whole (or a kernel folder), so the module's delete guards hold there too;
  // kernels before 0.13.0-alpha.2 ignore kernelFeatures
  minKernel: "0.13.0-beta.5",
  kernelFeatures: ["failures", "module-transactions", "blockers", "clone", "query-room"] };

/**
 * `tpl` holds the template series, their editions with their assets, `tpl:Config` and the marks of
 * `upgradeStock`; a tenant may add rooms below it, and a series is used by whoever holds `tpl:user`
 * at its room. `tpl/requests` holds the request rooms of runs of 0.4 (no new ones). Documents lie
 * where they go, from the request on: in the room the caller names, else in the room of the first
 * object they concern. A batch run lies in its target room.
 *
 * Who writes: the caller creates a document it asks for with its own rights (`dms:Document` and
 * `tpl:Rendering`, and the mark of a module that asks); an author writes drafts of editions with
 * its own rights. The module's carrier `system` publishes (only it freezes an edition), makes
 * proofs, creates batch runs and their documents, sets the content (`store`), ends failed
 * documents (`retry`, `discard`), writes the task of a failure and brings the stock over
 * (`upgradeStock`). The kernel counts failed attempts and attaches the failure types.
 */
export const rooms: string[] = ["tpl", "tpl/requests"];

export const profiles: ProfileDef[] = [
  /** Uses the series of the room it is assigned at (`tpl` or a room below it): reads series,
   *  editions, assets and the mark of a retired series. Only the edition in force is used. The
   *  right names `tpl`, so an assignment at the root without a room (as assignments of 0.4 were)
   *  acts at `tpl` and below; an assignment at a room acts at that room. */
  { name: "user", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Template", "tpl:Edition", "tpl:Asset", "tpl:Retired"], room: "tpl" } ] },

  /**
   * Asks for documents: attaches `tpl:Rendering` to a document it creates. Its right names no room:
   * the tenant assigns it at the rooms where documents are made, to persons and to accounts that
   * ask (also to the carrier of a module that asks with its carrier). Whoever asks also needs to
   * create `dms:Document` there and `tpl:user` for the series. It reads neither the rendering's
   * data nor `tpl:Generated`; `tpl:state` tells how far a document is.
   */
  { name: "issuer", assign: "person", rights: [
    { sign: "+", art: ["create"], types: ["tpl:Rendering"] } ] },

  /**
   * Finds documents made from templates: reads `tpl:Generated`, so that the drone of a module that
   * asked for documents finds its finished ones by its mark and `generatedAt.exists()`. Its right
   * names no room: the tenant assigns it at the rooms where that module's documents lie.
   */
  { name: "generatedReader", assign: "account", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Generated"] } ] },

  /**
   * Starts batch runs (`startRun`) in the rooms it is assigned at, and stops its own (`cancelRun`,
   * `tpl:RunCancel`). `create` on `tpl:Run` is only the right `startRun` asks for: a run is created
   * by the module's carrier. Whoever starts a run also needs what asking for a document needs
   * there (`tpl:issuer`, `dms:Document`).
   */
  { name: "runner", assign: "person", rights: [
    { sign: "+", art: ["create"], types: ["tpl:Run"] },
    { sign: "+", art: ["read"], types: ["tpl:Run", "tpl:RunPending", "tpl:RunReport", "tpl:RunMissing"] },
    { sign: "+", art: ["create"], types: ["tpl:RunCancel"] } ] },

  /**
   * For the operations drone that creates the documents of batch runs (`stepRun`). It locks runs
   * by filter through the right to create `tpl:RunAttempt`, and reports failed attempts to the
   * kernel under that lock; it writes nothing itself. It reads no data of other modules: the
   * tenant gives the drone account the rights to read the selected objects through other
   * profiles.
   */
  { name: "producer", assign: "account", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Run", "tpl:RunPending"], room: "root" },
    { sign: "+", art: ["create"], types: ["tpl:RunAttempt"], room: "root" } ] },

  /**
   * Runs of 0.4 (and the jobs of 0.2 until they are brought over). Only the module's carrier
   * assigned it, at the holder's own request room; it assigns it no more.
   */
  { name: "requester", assign: "data", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Run", "tpl:Job"] } ] },

  /** Writes series, drafts of editions and their assets, and retires series. No `freeze`: only the
   *  module's carrier publishes. */
  { name: "author", includes: ["tpl:user"], rights: [
    { sign: "+", art: ["read", "write", "create", "delete"], types: ["tpl:Template", "tpl:Edition", "tpl:Asset", "tpl:Retired"], room: "tpl" } ] },

  /**
   * Keeps the module's configuration and brings the stock of earlier versions over
   * (`upgradeStock`); reads the marks of `upgradeStock` with their tasks; sees and resolves the
   * failures of renderings and runs in the kernel's failure list.
   */
  { name: "admin", rights: [
    { sign: "+", art: ["read", "write", "create", "delete"], types: ["tpl:Config", "base:ModuleConfig"], room: "tpl" },
    { sign: "+", art: ["read"], types: ["tpl:Settings", "tpl:UpgradeFailure", "tpl:UpgradeState", "tasks:Task"], room: "tpl" },
    { sign: "+", art: ["read", "delete"], types: ["tpl:RenderingFailure", "tpl:RunPendingFailure"], room: "root" } ] },

  /**
   * Responsible for the process of making documents: sees failed documents and runs with their
   * data, error and tasks, and ends them with `retry`, `discard`, `retryRun` or `cancelRun`. Its
   * rights on renderings, runs and tasks name no room: the tenant assigns it per room, in the rooms
   * where documents are made, and it acts there only.
   */
  { name: "steward", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Template", "tpl:Edition", "tpl:Asset", "tpl:Retired"], room: "tpl" },
    { sign: "+", art: ["read"], types: ["tpl:Rendering", "tpl:RenderingFailure", "tasks:Task"] },
    { sign: "+", art: ["read"], types: ["tpl:Run", "tpl:RunPending", "tpl:RunPendingFailure", "tpl:RunMissing", "tpl:RunReport"] },
    { sign: "+", art: ["create"], types: ["tpl:Resolve"] },
    // stops a run in its rooms (`cancelRun`); `guardRunCancel` lets only the requester or a
    // steward there do it
    { sign: "+", art: ["create"], types: ["tpl:RunCancel"] } ] },

  /**
   * For the drone that renders. It reads only the part `tpl:Rendering` of a document, wherever the
   * document lies, and locks it through the right to create `tpl:Attempt`; it reports failed
   * attempts to the kernel under that lock and writes nothing itself.
   */
  { name: "renderer", assign: "account", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Rendering"], room: "root" },
    { sign: "+", art: ["read"], types: ["tpl:Template", "tpl:Edition", "tpl:Asset"], room: "tpl" },
    { sign: "+", art: ["create"], types: ["tpl:Attempt"], room: "root" } ] },

  /** Only for the module's carrier `system`. */
  { name: "keeper", assign: "account", rights: [
    // K1 … K13: the rows of the table of tpl:keeper's rights in MODULE.md
    // K1 reads everything: series, editions, documents, the objects a request concerns, rooms
    { sign: "+", art: ["read"], types: ["*"], room: "root" },
    // K2 creates the documents of a run and of a proof without content where the caller may file
    // them, sets their content and attaches tpl:Generated
    { sign: "+", art: ["read", "create", "write"], types: ["dms:Document", "tpl:Generated"], room: "root" },
    // K3 attaches, writes and takes off tpl:Rendering
    { sign: "+", art: ["create", "write", "delete"], types: ["tpl:Rendering"], room: "root" },
    // K3 takes off a marker type attached by mistake
    { sign: "+", art: ["delete"], types: ["tpl:Attempt", "tpl:Resolve"], room: "root" },
    // K4 upgradeStock, step activeRoom: takes series out of the room tpl/active of 0.4 and deletes
    // that room (a room below tpl)
    { sign: "+", art: ["remove"], types: ["tpl:Template", "tpl:Retired"], room: "tpl" },
    { sign: "+", art: ["delete"], types: ["base:Room"], room: "tpl" },
    // K5 deletes an empty request room of 0.4 (upgradeStock, step requestRooms)
    { sign: "+", art: ["create", "delete"], types: ["base:Room"], room: "tpl/requests" },
    // K6 upgradeStock: ends the assignments of an empty request room of 0.4 (step requestRooms);
    // moves tpl:user from the room tpl/active of 0.4 to tpl and ends the assignments of other
    // modules' profiles there (steps activeAssignments and activeRoom)
    { sign: "+", art: ["grant"], types: ["base:Assignment"], room: "tpl" },
    // K7 batch runs in their target rooms, with their parts; deletes a run whose selection never
    // ended
    { sign: "+", art: ["create", "write", "delete"], types: ["tpl:Run", "tpl:RunPending", "tpl:RunMissing", "tpl:RunReport"], room: "root" },
    { sign: "+", art: ["delete"], types: ["tpl:RunCancel"], room: "root" },
    // K8 attaches the task of a failure and takes it off: the ends a person set on it are unlinked
    // first (write), a deadline taken off before the task
    { sign: "+", art: ["create", "write", "delete"], types: ["tasks:Task"], room: "root" },
    { sign: "+", art: ["delete"], types: ["tasks:Deadline"], room: "root" },
    // K9 discard: deletes documents still waiting or failed
    { sign: "+", art: ["delete"], types: ["dms:Document"], room: "root" },
    // K10 the marks of upgradeStock
    { sign: "+", art: ["create", "delete"], types: ["tpl:UpgradeFailure"], room: "tpl" },
    // K10 the state of upgradeStock: the open transaction of the series it brings over
    { sign: "+", art: ["create", "write", "delete"], types: ["tpl:UpgradeState", "tpl:UpgradeTicket"], room: "tpl" },
    // K11 upgradeStock: the settings of 0.2 into the configuration
    { sign: "+", art: ["create", "write"], types: ["tpl:Config", "base:ModuleConfig"], room: "tpl" },
    { sign: "+", art: ["delete"], types: ["tpl:Settings"], room: "tpl" },
    // K12 upgradeStock: takes the jobs of 0.2 apart, moves the runs of 0.1 into request rooms
    { sign: "+", art: ["delete"], types: ["tpl:Job"], room: "tpl" },
    { sign: "+", art: ["place"], types: ["tpl:Run"], room: "tpl/requests" },
    { sign: "+", art: ["remove"], types: ["tpl:Run"], room: "tpl" },
    // K13 publish, proof, upgradeStock: editions and their assets (only the carrier freezes), the
    // current edition of a series, the mark of a retired series of 0.4
    { sign: "+", art: ["create", "write", "delete", "freeze"], types: ["tpl:Edition", "tpl:Asset"], room: "tpl" },
    // K13 upgradeStock: edition 1 lies in every room of its series
    { sign: "+", art: ["place"], types: ["tpl:Edition"], room: "tpl" },
    { sign: "+", art: ["write"], types: ["tpl:Template"], room: "tpl" },
    { sign: "+", art: ["create", "delete"], types: ["tpl:Retired"], room: "tpl" } ] },
];

export const carriers: CarrierDef[] = [{ name: "system", profiles: ["keeper"] }];

/**
 * Code in `ops/` (WebAssembly component); MODULE.md describes parameters, answers and errors.
 * For callers:
 * - `request {template, object?, objects?, data?, room?, title?, documentDate?, mark?}` reads the
 *   data with the caller's rights (or takes `data`) and creates the document without content, with
 *   `tpl:Rendering` naming the edition in force and the mark of the module that asks, in one order
 *   of the caller; answers `{document, title, dataHash, state}`;
 * - `startRun {template, room, type, where? | filter? | objects?, documentDate?, mark?, run?,
 *   after?}` selects the objects for a batch run in the target room; the operations drone then
 *   creates the documents (`stepRun`); `cancelRun {run}` stops it, `retryRun {run}` starts a
 *   failed one again;
 * - `state {document}` and `runState {run, after?}` tell how far a document or a run is;
 * - `retry {document? | documents?, edition?}` and `discard {document? | documents?}` end failed
 *   documents (`tpl:steward`; `discard` also whoever asked for them).
 * For authors:
 * - `draft`, `check`, `publish`, `discardDraft`, `retire`, `revive`, `proof`, `cloneAsNew`
 *   maintain series and their editions.
 * For drones:
 * - `renderInput {id}` answers the worker, its task and the input objects;
 * - `store {id, status: "done", upload, mediaType, filename?, metrics?, toolVersion?}` sets the
 *   result as the document's content and attaches `tpl:Generated`; failed attempts go to the
 *   kernel (`POST /v1/objects/{id}/fail`);
 * - `stepRun {id, tx?, portion}` and `failRun {id, tx?, kind, error}` for the operations drone.
 * Schedule:
 * - `failRejected` reports the documents the module rejected (`rejectedWith`) to the kernel as
 *   failed, every minute, as the carrier; another account gets `tpl.not_found`.
 * For module administrators:
 * - `upgradeStock {next?, limit?, retryFailed?}` brings the stock of earlier versions over, one
 *   budgeted part per call; call it again with `next` while the answer says `more`.
 * Hook only: see `hooks` below.
 */
export const operations: OperationDef[] = [
  { name: "request", impersonates: ["system"] },
  { name: "startRun", impersonates: ["system"] },
  { name: "stepRun", impersonates: ["system"] },
  { name: "failRun", impersonates: ["system"] },
  { name: "retryRun", impersonates: ["system"] },
  { name: "cancelRun", impersonates: ["system"] },
  { name: "renderInput", impersonates: ["system"] },
  { name: "store", impersonates: ["system"] },
  { name: "state", impersonates: ["system"] },
  { name: "runState", impersonates: ["system"] },
  { name: "retry", impersonates: ["system"] },
  { name: "discard", impersonates: ["system"] },
  { name: "draft", impersonates: ["system"] },
  { name: "check", impersonates: ["system"] },
  { name: "publish", impersonates: ["system"] },
  { name: "discardDraft", impersonates: ["system"] },
  { name: "retire", impersonates: ["system"] },
  { name: "revive", impersonates: ["system"] },
  { name: "proof", impersonates: ["system"] },
  { name: "cloneAsNew", impersonates: ["system"] },
  // a person's account only: an agent a person invited never gets the rights the steps hand out
  // (grant.reserved), so it is refused at once (operation.human_only) instead of midway
  { name: "upgradeStock", impersonates: ["system"], humanOnly: true },
  { name: "failRejected", impersonates: ["system"] },
  { name: "guardMarker", hookOnly: true, impersonates: ["system"] },
  { name: "guardRendering", hookOnly: true, impersonates: ["system"] },
  { name: "checkRendering", hookOnly: true, impersonates: ["system"] },
  { name: "checkEdition", hookOnly: true, impersonates: ["system"] },
  { name: "checkTemplate", hookOnly: true, impersonates: ["system"] },
  { name: "checkRun", hookOnly: true, impersonates: ["system"] },
  { name: "guardRunWrite", hookOnly: true, impersonates: ["system"] },
  { name: "guardRenderingFields", hookOnly: true, impersonates: ["system"] },
  { name: "guardRunDelete", hookOnly: true, impersonates: ["system"] },
  { name: "guardEditionDelete", hookOnly: true, impersonates: ["system"] },
  { name: "guardTemplateDelete", hookOnly: true, impersonates: ["system"] },
  { name: "guardRunCancel", hookOnly: true, impersonates: ["system"] },
  { name: "guardAsset", hookOnly: true, impersonates: ["system"] },
  { name: "checkAsset", hookOnly: true, impersonates: ["system"] },
  { name: "onFailure", hookOnly: true, impersonates: ["system"] },
  { name: "onResolve", hookOnly: true, impersonates: ["system"] },
];

/**
 * No lifecycle hook: the stock moves through `upgradeStock`. A document waiting for its rendering
 * is not frozen (`@noFreeze` of `tpl:Rendering`).
 * - `guardMarker` refuses to create or attach `tpl:Attempt`, `tpl:RunAttempt` or `tpl:Resolve`,
 *   which only mark a right that `may` asks for (and that lets a drone lock by filter);
 * - `guardRendering` refuses to attach `tpl:Rendering` to an existing document the order's
 *   identity may not write, or that has content or `tpl:Generated`;
 * - `checkRendering` (end of the transaction) checks every new rendering made past the module's
 *   carrier: series, edition in force, worker, requester, data; and the invariants of every other
 *   change of a document that names an edition;
 * - `checkEdition` and `checkTemplate` (end of the transaction) hold editions and series to their
 *   rules: technique, asset names, only the carrier freezes, `current`, one draft, numbers,
 *   `purpose` per room, never also an asset;
 * - `guardEditionDelete` keeps published editions and proofs (frozen) from being deleted or
 *   hidden past the carrier (`tpl.edition_frozen`): the kernel lets a frozen object be deleted as
 *   a whole, and a hidden edition is in no list the module reads;
 *   `guardTemplateDelete` keeps a series with such an edition (`tpl.series_published`): a frozen
 *   edition no longer holds the series it needs;
 * - `guardAsset` keeps series, editions, runs, documents and the module's configuration from
 *   being assets (`tpl.asset_protected`): it refuses past the carrier an attach after which an
 *   asset would carry `tpl:Template`, `tpl:Edition`, `tpl:Run`, `tpl:Rendering`, `tpl:Generated` or
 *   `tpl:Config`, and linking the ends `edition` and `template` of an object that carries both. An
 *   asset is a part of its edition, and the kernel deletes the parts of a whole with it over the
 *   module's own part references without this module's hooks: a series or a run that is an asset
 *   would go with a draft its author deletes, past `guardTemplateDelete` and `guardRunDelete`.
 *   `checkAsset` (with `checkEdition`, `checkTemplate` and `checkRendering`) refuses an object
 *   created with both at the end of the order; `guardEditionDelete`, `guardTemplateDelete` and
 *   `discardDraft` refuse, for the carrier as well, to delete a whole that has such an object among
 *   its assets (made so before). Types are compared by exact name;
 * - `guardRunWrite`, `checkRun`, `guardRunDelete` and `guardRunCancel` keep runs in the hands of
 *   the module's carrier: only it creates a run and writes its parts (`tpl:Run`,
 *   `tpl:RunPending`, `tpl:RunMissing`, `tpl:RunReport`); whoever asked may attach
 *   `tpl:RunCancel`, a task or a mark at a run is free, and `tpl:RunPending` comes off past the
 *   carrier only with the kernel's failure type (the failure list discards the run);
 * - `onFailure` writes the task when the kernel attaches a failure type; `onResolve` takes it off
 *   when the failure is resolved; an empty document the kernel's failure list discarded keeps a
 *   task that says who deletes it (written when the kernel notes the discard in the failure,
 *   while the rendering still hangs on it); nothing is deleted inside the kernel's order.
 */
export const hooks: HookDef[] = [
  { type: "tpl:Attempt", on: "create", phase: "before", op: "guardMarker" },
  { type: "tpl:RunAttempt", on: "create", phase: "before", op: "guardMarker" },
  { type: "tpl:Resolve", on: "create", phase: "before", op: "guardMarker" },
  { type: "tpl:Rendering", on: "create", phase: "before", op: "guardRendering" },
  { type: "tpl:Rendering", phase: "transaction", on: ["create", "attach", "update", "link", "unlink", "text"], op: "checkRendering" },
  { type: "tpl:Edition", phase: "transaction", on: ["create", "update", "attach", "detach", "link", "unlink", "content", "text", "freeze", "part"], op: "checkEdition" },
  { type: "tpl:Template", phase: "transaction", op: "checkTemplate" },
  { type: "tpl:Edition", phase: "transaction", op: "checkTemplate" },
  { type: "tpl:Run", phase: "transaction", op: "checkRun" },
  { type: "tpl:Rendering", on: "update", phase: "before", op: "guardRenderingFields" },
  { type: "tpl:Rendering", on: "link", end: "run", phase: "before", op: "guardRenderingFields" },
  { type: "tpl:Rendering", on: "unlink", end: "run", phase: "before", op: "guardRenderingFields" },
  { type: "tpl:Rendering", on: "link", end: "requestedBy", phase: "before", op: "guardRenderingFields" },
  { type: "tpl:Rendering", on: "unlink", end: "requestedBy", phase: "before", op: "guardRenderingFields" },
  { type: "tpl:Generated", on: "link", end: "run", phase: "before", op: "guardRenderingFields" },
  { type: "tpl:Generated", on: "unlink", end: "run", phase: "before", op: "guardRenderingFields" },
  { type: "tpl:Run", on: "create", phase: "before", op: "guardRunWrite" },
  { type: "tpl:Run", on: "attach", phase: "before", op: "guardRunWrite" },
  { type: "tpl:Run", on: "detach", phase: "before", op: "guardRunWrite" },
  { type: "tpl:Run", on: "update", phase: "before", op: "guardRunWrite" },
  { type: "tpl:Run", on: "text", phase: "before", op: "guardRunWrite" },
  { type: "tpl:Run", on: "link", end: "template", phase: "before", op: "guardRunWrite" },
  { type: "tpl:Run", on: "link", end: "edition", phase: "before", op: "guardRunWrite" },
  { type: "tpl:Run", on: "link", end: "requestedBy", phase: "before", op: "guardRunWrite" },
  { type: "tpl:Run", on: "unlink", end: "template", phase: "before", op: "guardRunWrite" },
  { type: "tpl:Run", on: "unlink", end: "edition", phase: "before", op: "guardRunWrite" },
  { type: "tpl:Run", on: "unlink", end: "requestedBy", phase: "before", op: "guardRunWrite" },
  { type: "tpl:Run", on: "delete", phase: "before", op: "guardRunDelete" },
  { type: "tpl:Edition", on: "delete", phase: "before", op: "guardEditionDelete" },
  // a hidden edition is left out of every list the module reads, so guardTemplateDelete would
  // not see it: a published edition or a proof is not hidden either
  { type: "tpl:Edition", on: "hide", phase: "before", op: "guardEditionDelete" },
  { type: "tpl:Template", on: "delete", phase: "before", op: "guardTemplateDelete" },
  { type: "tpl:RunCancel", on: "create", phase: "before", op: "guardRunCancel" },
  // runs for every type attached to an object with tpl:Asset and for tpl:Asset attached anywhere
  { type: "tpl:Asset", on: "attach", phase: "before", op: "guardAsset" },
  { type: "tpl:Asset", on: "link", end: "edition", phase: "before", op: "guardAsset" },
  { type: "tpl:Asset", on: "link", end: "template", phase: "before", op: "guardAsset" },
  { type: "tpl:Asset", phase: "transaction", op: "checkAsset" },
  { type: "tpl:Rendering", on: "attach", phase: "after", op: "onFailure" },
  { type: "tpl:Run", on: "attach", phase: "after", op: "onFailure" },
  { type: "tpl:Rendering", on: "detach", phase: "after", op: "onResolve" },
  { type: "tpl:Rendering", on: "update", phase: "after", op: "onResolve" },
  { type: "tpl:Run", on: "detach", phase: "after", op: "onResolve" },
];

/** The module reports what it rejected itself, every minute (see `failRejected`). */
export const schedules: ScheduleDef[] = [{ op: "failRejected", rrule: "FREQ=MINUTELY" }];

export const filters: Record<string, FilterDef> = {
  /** The work list of drones running the worker `templates` (Typst; DOCX without PDF). Documents
   *  with an open failure or in their waiting time are left out by the kernel's lock; documents
   *  the module rejected are no work of a drone (the module reports them itself). */
  toRender: { type: "tpl:Rendering", where: "worker = 'templates' and _frozen = false and rejectedWith.empty()" },
  /** The work list of drones running `templates-office` (DOCX and ODT to PDF with LibreOffice). */
  toRenderOffice: { type: "tpl:Rendering", where: "worker = 'templates-office' and _frozen = false and rejectedWith.empty()" },
  /** The work list of drones running `templates-latex` (LaTeX to PDF with pdfLaTeX). */
  toRenderLatex: { type: "tpl:Rendering", where: "worker = 'templates-latex' and _frozen = false and rejectedWith.empty()" },
  /** Documents the module rejected and has not reported yet: the work list of `failRejected`. */
  rejected: { type: "tpl:Rendering", where: "rejectedWith.exists() and failedAt.empty()" },
  /** Failed documents, for the role `tpl:steward` in the rooms it is assigned at. */
  failedRenderings: { type: "tpl:Rendering", where: "failedAt.exists()" },
  /** The work list of the operations drone (`templates-run`). */
  runPending: { type: "tpl:RunPending", where: "_frozen = false" },
  /** Series that are not retired. Whether a series has an edition in force tells a request. */
  activeTemplates: { type: "tpl:Template", where: "retiredSince.empty()" },
};

/**
 * Pages of the browser frame (templates in `i3cm/ui/tpl.html`, components in `i3cm/ui/`). No page
 * for whoever only holds `tpl:user`.
 */
export const pages: PageDef[] = [
  /** Series with their editions; for whoever writes them. */
  { name: "main", level: "work", title: "Maintain templates", titleKey: "tpl-page-main", icon: "templates.svg",
    requires: { may: { art: "write", type: "tpl:Template", room: "tpl" } } },
  /** Failed documents of the rooms the caller is steward of (the list shows only what it reads). */
  { name: "renderings", level: "work", title: "Handle failed documents", titleKey: "tpl-page-renderings", icon: "failed.svg",
    requires: { profiles: ["steward"] } },
  /** Transitional: the module's configuration, until the kernel's shared settings page shows it to
   *  whoever may write it. */
  { name: "config", level: "moduleadmin", title: "Template settings", titleKey: "tpl-page-config",
    requires: { may: { art: "write", type: "tpl:Config", room: "tpl" } } },
];
