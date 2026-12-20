import type { CarrierDef, FilterDef, HookDef, OperationDef, ProfileDef } from "@i3cm/lib";

export const module = { name: "tpl", requires: ["base", "dms"], version: "0.2.3", minKernel: "0.12.4" };

/**
 * `tpl` holds templates in every status, their assets, `tpl:Settings` and the marks of
 * `upgradeStock`; `tpl/active` holds the active templates in addition (placed by the rule below);
 * `tpl/requests` holds one request room per requesting account with its jobs and runs.
 */
export const rooms: string[] = ["tpl", "tpl/active", "tpl/requests"];

/** An active template lies in `tpl/active` as well; its assets follow as parts. */
export const placements = [
  { name: "activeTemplate", type: "tpl:Template", on: "status", is: ["active"],
    action: "place", target: "@tpl/active", fallback: "@tpl" },
];

export const profiles: ProfileDef[] = [
  /** Uses active templates and their assets. Own jobs and runs come with `requester`. */
  { name: "user", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Template", "tpl:Asset"], room: "tpl/active" } ] },

  /**
   * Own jobs and runs. Only the module's carrier assigns it, at the holder's own request room;
   * its rights name no room, so they act only where it is assigned.
   */
  { name: "requester", assign: "data", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Job", "tpl:Run"] },
    { sign: "+", art: ["delete"], types: ["tpl:Job"] } ] },

  /** Writes templates and their assets, in every status. */
  { name: "author", includes: ["tpl:user"], rights: [
    { sign: "+", art: ["read", "write", "create", "delete"], types: ["tpl:Template", "tpl:Asset"], room: "tpl" } ] },

  /** Keeps the module's settings and brings the stock of earlier versions over (`upgradeStock`). */
  { name: "admin", rights: [
    { sign: "+", art: ["read", "write", "create", "delete"], types: ["tpl:Settings"], room: "tpl" },
    { sign: "+", art: ["read"], types: ["tpl:UpgradeFailure"], room: "tpl" } ] },

  /** For the drone that renders: rights at `tpl` reach the request rooms below it. */
  { name: "renderer", assign: "account", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Job", "tpl:Template", "tpl:Asset"], room: "tpl" },
    { sign: "+", art: ["create"], types: ["tpl:Attempt"], room: "tpl" } ] },

  /** Only for the module's carrier `system`. */
  { name: "keeper", assign: "account", rights: [
    // K1 reads everything: templates, jobs, the objects a job concerns, room objects
    { sign: "+", art: ["read"], types: ["*"], room: "root" },
    // K2 files results where the caller may file documents
    { sign: "+", art: ["read", "create", "write"], types: ["dms:Document", "tpl:Generated"], room: "root" },
    // K3 jobs and runs; reaches the request rooms below `tpl`
    { sign: "+", art: ["read", "write", "create"], types: ["tpl:Job", "tpl:Run"], room: "tpl" },
    // K4 the placement rule activeTemplate: the carrier needs `place` in the target room for the
    // template's types; the rule takes its own placement back without `remove`
    { sign: "+", art: ["place"], types: ["tpl:Template"], room: "tpl/active" },
    // K5 creates request rooms and deletes an empty one of its own
    { sign: "+", art: ["create", "delete"], types: ["base:Room"], room: "tpl/requests" },
    // K6 assigns `requester` at a request room
    { sign: "+", art: ["grant"], types: ["base:Assignment"], room: "tpl/requests" },
    // K7 holds every right of `requester` itself (grant.beyond_own)
    { sign: "+", art: ["delete"], types: ["tpl:Job"], room: "tpl/requests" },
    // K8, K9 move jobs and runs of earlier versions (upgradeStock): place at the target, remove
    // at the source
    { sign: "+", art: ["place"], types: ["tpl:Job", "tpl:Run"], room: "tpl/requests" },
    { sign: "+", art: ["remove"], types: ["tpl:Job", "tpl:Run"], room: "tpl" },
    // K10 the marks of upgradeStock
    { sign: "+", art: ["create", "delete"], types: ["tpl:UpgradeFailure"], room: "tpl" } ] },
];

export const carriers: CarrierDef[] = [{ name: "system", profiles: ["keeper"] }];

/**
 * Code in `ops/` (WebAssembly component); MODULE.md describes parameters, answers and errors:
 * - `request {template, object?, objects?, title?, documentDate?}` reads the data with the caller's rights and
 *   opens a job in the caller's request room; answers `{job, title, dataHash}`;
 * - `startRun {template, type, filter? | where?, after?, limit?, run?, documentDate?}` opens one job per object
 *   the caller may read (at most 50 per call; continue with `after` and `run`); answers
 *   `{run, jobs, skipped, next}`;
 * - `jobInput {id}` (drone) answers the worker, its task and the input objects;
 * - `store {id, status: "done", upload, mediaType, filename?, metrics?, toolVersion?}` (drone)
 *   files the result as a document and closes the job;
 * - `fail {id, status: "failed" | "retry", errorId, description, hint?}` (drone) records a failure;
 * - `upgradeStock {next?, limit?, retryFailed?}` (module administrators) moves jobs and runs of earlier
 *   versions from the room `tpl` into the request rooms of their requesters, one budgeted part
 *   per call; call it again with `next` while the answer says `more`;
 * - `guardJobDelete` (hook only) lets a job be deleted only when it is `done` or `failed`.
 */
export const operations: OperationDef[] = [
  { name: "request", impersonates: ["system"] },
  { name: "startRun", impersonates: ["system"] },
  { name: "jobInput" },
  { name: "store", impersonates: ["system"] },
  { name: "fail", impersonates: ["system"] },
  { name: "upgradeStock", impersonates: ["system"] },
  { name: "guardJobDelete", hookOnly: true },
];

/** No lifecycle hook: nothing holds a new version back in a tenant; the stock moves through
 *  `upgradeStock`. */
export const hooks: HookDef[] = [
  { type: "tpl:Job", on: "delete", phase: "before", op: "guardJobDelete" },
];

export const filters: Record<string, FilterDef> = {
  /** The work list of drones running the worker `templates` (Typst; DOCX without PDF). */
  openJobs: { type: "tpl:Job", where: "state = 'open' and worker = 'templates'" },
  /** The work list of drones running `templates-office` (DOCX to PDF with LibreOffice). */
  openOfficeJobs: { type: "tpl:Job", where: "state = 'open' and worker = 'templates-office'" },
  /** The work list of drones running `templates-latex` (LaTeX to PDF with pdfLaTeX). */
  openLatexJobs: { type: "tpl:Job", where: "state = 'open' and worker = 'templates-latex'" },
  failedJobs: { type: "tpl:Job", where: "state = 'failed'" },
  activeTemplates: { type: "tpl:Template", where: "status = 'active'" },
};
