import type { ProfileDef, FilterDef, CarrierDef, OperationDef } from "@i3cm/lib";

export const module = { name: "tpl", requires: ["base", "dms"] };
export const rooms: string[] = ["tpl"];

export const profiles: ProfileDef[] = [
  /** Uses active templates: reads them and their assets, asks for documents, sees own jobs and runs. */
  { name: "user", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Template"], room: "tpl", when: "status = 'active'" },
    { sign: "+", art: ["read"], types: ["tpl:Asset"], room: "tpl", when: "template.status = 'active'" },
    { sign: "+", art: ["read"], types: ["tpl:Job"], room: "tpl", when: "requestedBy = %me" },
    { sign: "+", art: ["read"], types: ["tpl:Run"], room: "tpl", when: "requestedBy = %me" },
    /** own finished jobs may go */
    { sign: "+", art: ["delete"], types: ["tpl:Job"], room: "tpl", when: "requestedBy = %me and state in ('done', 'failed')" } ] },
  /** Writes templates and their assets, in every status. */
  { name: "author", includes: ["tpl:user"],
    selfService: "authors decide which templates are active and which assets belong to them; that is what makes a template usable",
    rights: [
    { sign: "+", art: ["read", "write", "create", "delete"], types: ["tpl:Template", "tpl:Asset"], room: "tpl" } ] },
  /** Keeps the module's settings: which data operations templates may call. */
  { name: "admin", rights: [
    { sign: "+", art: ["read", "write", "create", "delete"], types: ["tpl:Settings"], room: "tpl" } ] },
  /**
   * For the drone that renders: reads jobs, templates and assets. Creating `tpl:Attempt` lets it
   * lock open jobs without writing them; `store` and `fail` check for this right.
   */
  { name: "renderer", rights: [
    { sign: "+", art: ["read"], types: ["tpl:Job", "tpl:Template", "tpl:Asset"], room: "tpl" },
    { sign: "+", art: ["create"], types: ["tpl:Attempt"], room: "tpl" } ] },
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
 * Code in `ops/` (WebAssembly component); MODULE.md describes parameters, answers and errors:
 * - `request {template, object?, objects?, title?, documentDate?}` reads the data with the caller's rights and
 *   opens a job; answers `{job, title, dataHash}`;
 * - `startRun {template, type, filter? | where?, after?, limit?, run?, documentDate?}` opens one job per object
 *   the caller may read (at most 50 per call; continue with `after` and `run`); answers
 *   `{run, jobs, skipped, next}`;
 * - `jobInput {id}` (drone) answers the worker, its task and the input objects;
 * - `store {id, status: "done", upload, mediaType, filename?, metrics?, toolVersion?}` (drone)
 *   files the result as a document and closes the job;
 * - `fail {id, status: "failed" | "retry", errorId, description, hint?}` (drone) records a failure.
 */
export const operations: OperationDef[] = [
  { name: "request", impersonates: ["system"] },
  { name: "startRun", impersonates: ["system"] },
  { name: "jobInput" },
  { name: "store", impersonates: ["system"] },
  { name: "fail", impersonates: ["system"] },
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
