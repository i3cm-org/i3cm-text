import type { ProfileDef, FilterDef, CarrierDef, OperationDef } from "@i3cm/lib";

export const module = { name: "tpl", requires: ["base", "dms"] };
export const rooms: string[] = ["tpl"];

export const profiles: ProfileDef[] = [
  /** Uses active templates: reads them and their assets, asks for documents, sees own jobs and runs. */
  { name: "user", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Template", "tpl:Asset"], room: "tpl", when: "status = 'active'" },
    { sign: "+", art: ["read"], types: ["tpl:Asset"], room: "tpl", when: "template.status = 'active'" },
    { sign: "+", art: ["read"], types: ["tpl:Job"], room: "tpl", when: "requestedBy = %me" },
    { sign: "+", art: ["read"], types: ["tpl:Run"], room: "tpl", when: "requestedBy = %me" },
    { sign: "+", art: ["read"], types: ["tpl:Generated"], room: "root" } ] },
  /** Writes templates and their assets, in every status. */
  { name: "author", includes: ["tpl:user"], rights: [
    { sign: "+", art: ["read", "write", "create", "delete"], types: ["tpl:Template", "tpl:Asset"], room: "tpl" } ] },
  /** For the drone that renders: reads jobs, templates and assets; results go through the module's operations. */
  { name: "renderer", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Job", "tpl:Template", "tpl:Asset"], room: "tpl" } ] },
  /** Only for the module's carrier `system`: writes jobs, runs and generated documents inside the module's operations. */
  { name: "keeper",
    selfService: "held only by the module's carrier, which writes only inside the module's operations",
    rights: [
    { sign: "+", art: ["read", "write", "create"], types: ["tpl:Job", "tpl:Run"], room: "tpl" },
    { sign: "+", art: ["read"], types: ["tpl:Template", "tpl:Asset"], room: "tpl" },
    { sign: "+", art: ["read", "create", "write"], types: ["dms:Document", "tpl:Generated"], room: "root" },
    /** linking a job and its document to the objects they concern needs read on those objects;
     *  the operations check first that the caller may read them */
    { sign: "+", art: ["read"], types: ["*"], room: "root" } ] },
];

export const carriers: CarrierDef[] = [{ name: "system", profiles: ["keeper"] }];

/**
 * Code in `ops/` (WebAssembly component):
 * - `request {template, object?, objects?, title?}` reads the data with the caller's rights and
 *   opens a job; answers `{job}`;
 * - `startRun {template, filter?, where?, type?, after?, limit?}` opens one job per object the
 *   caller may read (at most 200 per call; continue with `after`); answers `{run, jobs, next}`;
 * - `jobInput {job}` (drone) answers the worker, its task and the input objects;
 * - `store {job, upload, mediaType, filename?, toolVersion?}` (drone) files the result as a
 *   document and closes the job;
 * - `fail {job, errorId, description, hint?}` (drone) records a failure.
 */
export const operations: OperationDef[] = [
  { name: "request", impersonates: ["system"] },
  { name: "startRun", impersonates: ["system"] },
  { name: "jobInput" },
  { name: "store", impersonates: ["system"] },
  { name: "fail", impersonates: ["system"] },
];

export const filters: Record<string, FilterDef> = {
  /** The drone's work list. */
  openJobs: { type: "tpl:Job", where: "state = 'open'" },
  failedJobs: { type: "tpl:Job", where: "state = 'failed'" },
  activeTemplates: { type: "tpl:Template", where: "status = 'active'" },
};
