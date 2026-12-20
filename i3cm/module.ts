import type { CarrierDef, FilterDef, HookDef, OperationDef, PageDef, ProfileDef } from "@i3cm/lib";

export const module = { name: "tpl", requires: ["base", "dms", "tasks"], version: "0.3.0-alpha.2", minKernel: "0.12.7" };

/**
 * `tpl` holds templates in every status, their assets, `tpl:Config` and the marks of
 * `upgradeStock`; `tpl/active` holds the active templates in addition (placed by the rule below);
 * `tpl/requests` holds one request room per account that started a run, with its runs. Documents
 * lie where they go: in the room of the first object they concern, from the request on.
 */
export const rooms: string[] = ["tpl", "tpl/active", "tpl/requests"];

/** An active template lies in `tpl/active` as well; its assets follow as parts. */
export const placements = [
  { name: "activeTemplate", type: "tpl:Template", on: "status", is: ["active"],
    action: "place", target: "@tpl/active", fallback: "@tpl" },
];

export const profiles: ProfileDef[] = [
  /** Uses active templates and their assets. */
  { name: "user", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Template", "tpl:Asset"], room: "tpl/active" } ] },

  /**
   * Own runs (and the jobs of 0.2 until they are brought over). Only the module's carrier assigns
   * it, at the holder's own request room; its rights name no room, so they act only where it is
   * assigned.
   */
  { name: "requester", assign: "data", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Run", "tpl:Job"] } ] },

  /** Writes templates and their assets, in every status. */
  { name: "author", includes: ["tpl:user"], rights: [
    { sign: "+", art: ["read", "write", "create", "delete"], types: ["tpl:Template", "tpl:Asset"], room: "tpl" } ] },

  /**
   * Keeps the module's configuration and brings the stock of earlier versions over
   * (`upgradeStock`); reads the marks of `upgradeStock` with their tasks.
   */
  { name: "admin", rights: [
    { sign: "+", art: ["read", "write", "create", "delete"], types: ["tpl:Config", "base:ModuleConfig"], room: "tpl" },
    { sign: "+", art: ["read"], types: ["tpl:Settings", "tpl:UpgradeFailure", "tasks:Task"], room: "tpl" } ] },

  /**
   * Responsible for the process of making documents: sees failed documents with their data and
   * error and their tasks, and ends them with `retry` or `discard`. Its rights on renderings and
   * tasks name no room: the tenant assigns it per room, in the rooms where documents are made, and
   * it acts there only.
   */
  { name: "steward", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Template", "tpl:Asset"], room: "tpl" },
    { sign: "+", art: ["read"], types: ["tpl:Rendering", "tasks:Task"] },
    { sign: "+", art: ["create"], types: ["tpl:Resolve"] } ] },

  /**
   * For the drone that renders. It reads only the part `tpl:Rendering` of a document, wherever the
   * document lies, and locks it through the right to create `tpl:Attempt`.
   */
  { name: "renderer", assign: "account", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Rendering"], room: "root" },
    { sign: "+", art: ["read"], types: ["tpl:Template", "tpl:Asset"], room: "tpl" },
    { sign: "+", art: ["create"], types: ["tpl:Attempt"], room: "root" } ] },

  /** Only for the module's carrier `system`. */
  { name: "keeper", assign: "account", rights: [
    // K1 reads everything: templates, documents, the objects a request concerns, room objects
    { sign: "+", art: ["read"], types: ["*"], room: "root" },
    // K2 creates documents without content where the caller may file them, sets their content
    // and attaches tpl:Generated
    { sign: "+", art: ["read", "create", "write"], types: ["dms:Document", "tpl:Generated"], room: "root" },
    // K3 attaches, writes and takes off tpl:Rendering
    { sign: "+", art: ["create", "write", "delete"], types: ["tpl:Rendering"], room: "root" },
    // K3 takes off a marker type attached by mistake
    { sign: "+", art: ["delete"], types: ["tpl:Attempt", "tpl:Resolve"], room: "root" },
    // K4 the placement rule activeTemplate: the carrier needs `place` in the target room for the
    // template's types; the rule takes its own placement back without `remove`
    { sign: "+", art: ["place"], types: ["tpl:Template"], room: "tpl/active" },
    // K5 creates request rooms and deletes an empty one of its own
    { sign: "+", art: ["create", "delete"], types: ["base:Room"], room: "tpl/requests" },
    // K6 assigns `requester` at a request room
    { sign: "+", art: ["grant"], types: ["base:Assignment"], room: "tpl/requests" },
    // K7 runs, with the end `renderedDocuments`
    { sign: "+", art: ["write", "create"], types: ["tpl:Run"], room: "tpl" },
    // K8 attaches the task of a final failure and takes it off: the ends a person set on it are
    // unlinked first (write), a deadline taken off before the task
    { sign: "+", art: ["create", "write", "delete"], types: ["tasks:Task"], room: "root" },
    { sign: "+", art: ["delete"], types: ["tasks:Deadline"], room: "root" },
    // K9 discard: deletes documents still waiting or failed
    { sign: "+", art: ["delete"], types: ["dms:Document"], room: "root" },
    // K10 the marks of upgradeStock
    { sign: "+", art: ["create", "delete"], types: ["tpl:UpgradeFailure"], room: "tpl" },
    // K11 upgradeStock: the settings of 0.2 into the configuration
    { sign: "+", art: ["create", "write"], types: ["tpl:Config", "base:ModuleConfig"], room: "tpl" },
    { sign: "+", art: ["delete"], types: ["tpl:Settings"], room: "tpl" },
    // K12 upgradeStock: takes the jobs of 0.2 apart, moves the runs of 0.1 into request rooms
    { sign: "+", art: ["delete"], types: ["tpl:Job"], room: "tpl" },
    { sign: "+", art: ["place"], types: ["tpl:Run"], room: "tpl/requests" },
    { sign: "+", art: ["remove"], types: ["tpl:Run"], room: "tpl" } ] },
];

export const carriers: CarrierDef[] = [{ name: "system", profiles: ["keeper"] }];

/**
 * Code in `ops/` (WebAssembly component); MODULE.md describes parameters, answers and errors.
 * For callers:
 * - `request {template, object?, objects?, title?, documentDate?, document?}` reads the data with
 *   the caller's rights and creates the document without content, with `tpl:Rendering`; answers
 *   `{document, title, dataHash, state}`; with `document` a failed document is asked for again;
 * - `startRun {template, type, filter? | where?, after?, limit?, run?, documentDate?}` does the
 *   same for each object the caller may read (at most 50 per call; continue with `after` and
 *   `run`); answers `{run, documents, failed, skipped, next}`;
 * - `state {document}` and `runState {run, after?}` tell how far a document or a run is;
 * - `retry {document? | documents?}` and `discard {document? | documents?}` end failed documents
 *   (`tpl:steward`; `discard` also whoever asked for them).
 * For drones:
 * - `renderInput {id}` answers the worker, its task and the input objects;
 * - `store {id, status: "done", upload, mediaType, filename?, metrics?, toolVersion?}` sets the
 *   result as the document's content and attaches `tpl:Generated`;
 * - `fail {id, status: "failed" | "retry", errorId, description, hint?}` records a failure.
 * For module administrators:
 * - `upgradeStock {next?, limit?, retryFailed?}` brings the stock of earlier versions over, one
 *   budgeted part per call; call it again with `next` while the answer says `more`.
 * Hook only:
 * - `guardFreeze` refuses to freeze a document while it carries `tpl:Rendering`;
 * - `guardMarker` refuses to create or attach `tpl:Attempt` or `tpl:Resolve`, which only mark a
 *   right that `may` asks for.
 */
export const operations: OperationDef[] = [
  { name: "request", impersonates: ["system"] },
  { name: "startRun", impersonates: ["system"] },
  { name: "renderInput", impersonates: ["system"] },
  { name: "store", impersonates: ["system"] },
  { name: "fail", impersonates: ["system"] },
  { name: "state", impersonates: ["system"] },
  { name: "runState", impersonates: ["system"] },
  { name: "retry", impersonates: ["system"] },
  { name: "discard", impersonates: ["system"] },
  { name: "upgradeStock", impersonates: ["system"] },
  { name: "guardFreeze", hookOnly: true },
  { name: "guardMarker", hookOnly: true },
];

/** No lifecycle hook: nothing holds a new version back in a tenant; the stock moves through
 *  `upgradeStock`. A document waiting for its rendering is not frozen. */
export const hooks: HookDef[] = [
  { type: "tpl:Rendering", on: "freeze", phase: "before", op: "guardFreeze" },
  { type: "tpl:Attempt", on: "create", phase: "before", op: "guardMarker" },
  { type: "tpl:Resolve", on: "create", phase: "before", op: "guardMarker" },
];

export const filters: Record<string, FilterDef> = {
  /** The work list of drones running the worker `templates` (Typst; DOCX without PDF). */
  openRenderings: { type: "tpl:Rendering", where: "state = 'open' and worker = 'templates' and _frozen = false" },
  /** The work list of drones running `templates-office` (DOCX to PDF with LibreOffice). */
  openOfficeRenderings: { type: "tpl:Rendering", where: "state = 'open' and worker = 'templates-office' and _frozen = false" },
  /** The work list of drones running `templates-latex` (LaTeX to PDF with pdfLaTeX). */
  openLatexRenderings: { type: "tpl:Rendering", where: "state = 'open' and worker = 'templates-latex' and _frozen = false" },
  /** Failed documents, for the role `tpl:steward` in the rooms it is assigned at. */
  failedRenderings: { type: "tpl:Rendering", where: "state = 'failed'" },
  activeTemplates: { type: "tpl:Template", where: "status = 'active'" },
};

/**
 * Pages of the browser frame (templates in `i3cm/ui/tpl.html`, components in `i3cm/ui/`). No page
 * for whoever only holds `tpl:user`.
 */
export const pages: PageDef[] = [
  /** Templates in every status; for whoever writes them. */
  { name: "main", level: "work", title: "Maintain templates", titleKey: "tpl-page-main",
    requires: { may: { art: "write", type: "tpl:Template", room: "tpl" } } },
  /** Failed documents of the rooms the caller is steward of (the list shows only what it reads). */
  { name: "renderings", level: "work", title: "Handle failed documents", titleKey: "tpl-page-renderings",
    requires: { profiles: ["steward"] } },
  /** Transitional: the module's configuration, until the kernel's shared settings page shows it to
   *  whoever may write it. */
  { name: "config", level: "moduleadmin", title: "Template settings", titleKey: "tpl-page-config",
    requires: { may: { art: "write", type: "tpl:Config", room: "tpl" } } },
];
