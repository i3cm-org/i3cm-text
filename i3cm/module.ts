import type { CarrierDef, FilterDef, HookDef, OperationDef, PlacementDef, ProfileDef } from "@i3cm/lib";

export const module = { name: "tpl", requires: ["base", "dms"], version: "0.2.0" };

/**
 * `tpl` holds templates in every status, their assets and `tpl:Settings`; `tpl/active` holds the
 * active templates in addition (placed by the rule below); `tpl/requests` holds one request room
 * per requesting account with its jobs and runs.
 */
export const rooms: string[] = ["tpl", "tpl/active", "tpl/requests"];

/** An active template lies in `tpl/active` as well; its assets follow as parts. */
export const placements: PlacementDef[] = [
  { name: "activeTemplate", type: "tpl:Template", on: "status", is: ["active"],
    action: "place", target: "@tpl/active", fallback: "@tpl" },
];

export const profiles: ProfileDef[] = [
  /** Uses active templates and their assets. Own jobs and runs come with `requester`. */
  { name: "user", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Template", "tpl:Asset"], room: "tpl/active" } ] },

  /**
   * Own jobs and runs. Only the module's carrier assigns it, at the holder's own request room,
   * where every right of the profile acts. Its fixed room holds no jobs, so an assignment
   * with the profile's rooms gives nothing.
   */
  { name: "requester", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Job", "tpl:Run"], room: "tpl/active" },
    { sign: "+", art: ["delete"], types: ["tpl:Job"], room: "tpl/active" } ] },

  /** Writes templates and their assets, in every status. */
  { name: "author", includes: ["tpl:user"], rights: [
    { sign: "+", art: ["read", "write", "create", "delete"], types: ["tpl:Template", "tpl:Asset"], room: "tpl" } ] },

  /** Keeps the module's settings. */
  { name: "admin", rights: [
    { sign: "+", art: ["read", "write", "create", "delete"], types: ["tpl:Settings"], room: "tpl" } ] },

  /** For the drone that renders. Unchanged: rights at `tpl` reach the request rooms below it. */
  { name: "renderer", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Job", "tpl:Template", "tpl:Asset"], room: "tpl" },
    { sign: "+", art: ["create"], types: ["tpl:Attempt"], room: "tpl" } ] },

  /** Only for the module's carrier `system`. */
  { name: "keeper", rights: [
    // K1 reads everything: templates, jobs, the objects a job concerns, room objects
    { sign: "+", art: ["read"], types: ["*"], room: "root" },
    // K2 files results where the caller may file documents (as before)
    { sign: "+", art: ["read", "create", "write"], types: ["dms:Document", "tpl:Generated"], room: "root" },
    // K3 jobs and runs (as before); reaches the request rooms below `tpl`
    { sign: "+", art: ["read", "write", "create"], types: ["tpl:Job", "tpl:Run"], room: "tpl" },
    // K4 the placement rule activeTemplate
    { sign: "+", art: ["place", "remove"], types: ["tpl:Template"], room: "tpl/active" },
    // K5 creates request rooms and deletes an empty one of its own
    { sign: "+", art: ["create", "delete"], types: ["base:Room"], room: "tpl/requests" },
    // K6 assigns `requester` at a request room
    { sign: "+", art: ["grant"], types: ["base:Assignment"], room: "tpl/requests" },
    // K7 holds every right of `requester` itself (grant.beyond_own)
    { sign: "+", art: ["delete"], types: ["tpl:Job"], room: "tpl/requests" },
    // K8, K9 move old jobs and runs (migrate012): place at the target, remove at the source
    { sign: "+", art: ["place"], types: ["tpl:Job", "tpl:Run"], room: "tpl/requests" },
    { sign: "+", art: ["remove"], types: ["tpl:Job", "tpl:Run"], room: "tpl" } ] },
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
 * - `guardJobDelete` (hook only) lets a job be deleted only when it is `done` or `failed`;
 * - `migrate012` (hook only, on activate and upgrade) moves jobs and runs from the room `tpl` into
 *   the request rooms of their requesters.
 */
export const operations: OperationDef[] = [
  { name: "request", impersonates: ["system"] },
  { name: "startRun", impersonates: ["system"] },
  { name: "jobInput" },
  { name: "store", impersonates: ["system"] },
  { name: "fail", impersonates: ["system"] },
  { name: "guardJobDelete", hookOnly: true },
  { name: "migrate012", hookOnly: true },
];

export const hooks: HookDef[] = [
  { type: "tpl:Job", on: "delete", phase: "before", op: "guardJobDelete" },
  { on: "activate", op: "migrate012" },
  { on: "upgrade", op: "migrate012" },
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
