import { ns, hasContent, texts, noGrep, indexed, noFreeze, partOf, requires, Ref, LocalDate, DateTime, Int, Enum, AnyObject } from "@i3cm/lib";
import { Carrier } from "@i3cm/base";
import { Document } from "@i3cm/dms";

/**
 * A document template. Its content is the template file: a Typst source (`engine` typst, output
 * PDF), a Word or OpenDocument text with tags (`engine` docx or odt, output itself or PDF), or a
 * LaTeX source (`engine` latex, output PDF). All formats are offered alike. Each save is a version;
 * a job records the template's state (`templateHash`) and is made only from that state.
 * - `dataRule`: JSON, how the data of the document are read (see MODULE.md);
 * - `forType`: offered on objects of this type;
 * - `titlePattern`: title and file name of generated documents, e.g. `Rechnung {number}`
 *   (`{name}` takes a field of the data, `{invoice.number}` a path of up to three keys);
 * - texts `description` (for people) and `sample` (example data, JSON, for previews and checks).
 */
@ns("tpl") @hasContent()
@texts("description:text/markdown", "sample:application/json")
export class Template {
  @indexed name!: string;
  @indexed kind!: Enum<"letter" | "invoice" | "dunning" | "minutes" | "report" | "other">;
  engine!: Enum<"typst" | "docx" | "odt" | "latex">;
  output!: Enum<"pdf" | "docx" | "odt">;
  /**
   * DOCX or ODT to PDF: `office` (default) converts with LibreOffice in a drone (worker
   * `templates-office`), `worker` with the built-in converter of the worker `templates`.
   */
  pdfRoute?: Enum<"office" | "worker">;
  pdfStandard?: string;
  /**
   * An electronic invoice (EN 16931, CII) embedded in the PDF as Factur-X / ZUGFeRD: profile
   * `factur-x-en16931` or `factur-x-basic`. Only with engine typst and output pdf; the PDF is
   * PDF/A-3b. The data must then be an invoice in the fixed form (see the README); its amounts
   * are computed by the worker, not taken from the data.
   */
  eInvoice?: Enum<"factur-x-en16931" | "factur-x-basic">;
  locale?: string;
  dataRule?: string;
  @indexed forType?: string;
  titlePattern?: string;
  @indexed status!: Enum<"draft" | "active" | "retired">;
  /**
   * What the template is for, set by the module that brings it (`accounting:invoice`): a
   * module finds its base template by it when it is activated or upgraded and creates the
   * template only if none with this purpose exists in the room. One template per purpose
   * and room by convention; the kernel does not enforce it.
   */
  @indexed purpose?: string;
}

/** A file a template uses (logo, font, Typst include, image), by the name the template uses. Part of the template. */
@ns("tpl") @hasContent()
export class Asset {
  @partOf template!: Ref<Template, "assets">;
  @indexed name!: string;
}

/**
 * One document to make: the template, the objects it concerns and the data, read with the
 * rights of the person who asked for it when they asked (text `data`). A drone takes open jobs
 * by lock (`@tpl:openJobs`, `@tpl:openOfficeJobs` or `@tpl:openLatexJobs`, by worker), renders them
 * and stores the result; failures keep the error.
 */
@ns("tpl")
@texts("data:application/json", "error:text/plain")
@noGrep("data")
export class Job {
  template!: Ref<Template, "jobs">;
  subjects!: Ref<AnyObject, "templateJobs">[];
  requestedBy!: Ref<Carrier, "requestedTemplateJobs">;
  @indexed state!: Enum<"open" | "done" | "failed">;
  /** the worker that renders it, chosen at request: `templates` or `templates-office` */
  @indexed worker!: string;
  requestedAt!: DateTime;
  documentDate!: LocalDate;
  /** the template's state at the request: sha256 over the file, the rendering attributes and the assets (see MODULE.md) */
  templateHash!: string;
  dataHash!: string;
  attempts!: Int;
  title?: string;
  /** The room the document goes to: that of the first subject as the requester saw it, else the module room. */
  targetRoom?: string;
  errorId?: string;
  toolVersion?: string;
  result?: Ref<Document, "templateJob", "0..1">;
  run?: Ref<Run, "jobs", "0..n">;
}

/**
 * Marks that a drone works on a job. A drone may create it (and so lock open jobs) but never
 * writes the job itself; `store` and `fail` accept only callers that may create it. It is never
 * attached: its only purpose is the right.
 */
@ns("tpl") @requires(Job)
export class Attempt {
  note?: string;
}

/**
 * A batch over a filter: one job per object (serial letters, dunning runs). How far it is shows
 * at its jobs (`jobs`, by state); the run keeps no counters of its own, so that jobs finishing at
 * the same time never race for it.
 */
@ns("tpl")
export class Run {
  template!: Ref<Template, "runs">;
  requestedBy!: Ref<Carrier, "requestedTemplateRuns">;
  filter!: string;
  requestedAt!: DateTime;
  total!: Int;
  /** where the next page starts (`next` of the last call); a page is taken only once */
  cursor?: string;
}

/**
 * Settings of the module in a tenant, kept by its administrators. `dataOperations` lists the
 * operations (`ns:…Data`) that data rules of templates may call: such an operation runs with
 * the rights of whoever asks for a document, so the tenant decides which ones are fit for that.
 */
@ns("tpl")
export class Settings {
  dataOperations?: string[];
}

/** Attached to a document made from a template: what made it, so that it can be checked and made again. */
@ns("tpl") @requires(Document)
export class Generated {
  template!: Ref<Template, "generated", "0..n">;
  /** the template's state it was made from (see `Job.templateHash`) */
  templateHash!: string;
  dataHash!: string;
  engine!: string;
}

/**
 * Mark of an object that the operation `upgradeStock` passed over because moving it failed (a
 * lock someone held, a refusal the module could not foresee). It lies in the room `tpl`, written
 * by the module's carrier; the module's administrators read it. Every later call of
 * `upgradeStock` passes a marked object over, until a run with `retryFailed` deletes the marks
 * and tries the objects again.
 * - `objectId`: the id of the object (a job or a run);
 * - `step`: the step in which moving it failed (`jobs` or `runs`);
 * - `cause`: the kernel's `error_id` of the failure, if known.
 * When it was marked is the object's own creation time.
 */
@ns("tpl") @noFreeze
export class UpgradeFailure {
  @indexed objectId!: string;
  step!: string;
  cause?: string;
}
