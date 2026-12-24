import { ns, hasContent, texts, noGrep, noSearch, indexed, noFreeze, movesWithHost, partOf, requires, Ref, LocalDate, DateTime, Int, Enum, AnyObject } from "@i3cm/lib";
import { Carrier, ModuleConfig } from "@i3cm/base";
import { Document } from "@i3cm/dms";

/**
 * A document template. Its content is the template file: a Typst source (`engine` typst, output
 * PDF), a Word or OpenDocument text with tags (`engine` docx or odt, output itself or PDF), or a
 * LaTeX source (`engine` latex, output PDF). All formats are offered alike. Each save is a version;
 * a rendering records the template's state (`templateHash`) and is made only from that state.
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
 * A document still to be made from a template, attached to the `dms:Document` that the caller
 * creates without content, with the caller's own rights, when it is requested (`tpl:request`, or an
 * order of the caller's own that the hooks of this type check): the template, the worker, the
 * template's state and the data, read with the rights of the person who asked for it when they
 * asked, or given by the caller (text `renderingData`). A drone takes open ones by lock (`@tpl:openRenderings`,
 * `@tpl:openOfficeRenderings` or `@tpl:openLatexRenderings`, by worker), renders them and stores
 * the result: the content is set, this part is taken off and `tpl:Generated` attached. A failure
 * keeps the error (text `renderingError`); a final one (`state` failed) carries a `tasks:Task` for
 * the role `tpl:steward`. Title, date, room and the objects concerned are those of the document.
 */
@ns("tpl") @requires(Document) @movesWithHost
@texts("renderingData:application/json", "renderingError:text/plain")
@noGrep("renderingData", "renderingError") @noSearch("renderingData", "renderingError")
export class Rendering {
  template!: Ref<Template, "renderings">;
  /** who asked for it; empty for a request of 0.2 whose account could not be read */
  requestedBy?: Ref<Carrier, "requestedRenderings", "0..n">;
  @indexed state!: Enum<"open" | "failed">;
  /** the worker that renders it, chosen at request: `templates`, `templates-office` or `templates-latex` */
  @indexed worker!: string;
  requestedAt!: DateTime;
  /** the template's state at the request: sha256 over the file, the rendering attributes and the assets (see MODULE.md) */
  templateHash!: string;
  /** missing when no data are kept (a limit of the processing was reached at the request) */
  dataHash?: string;
  attempts!: Int;
  @indexed errorId?: string;
}

/**
 * A document job of 0.2. Kept until 0.4 so that `upgradeStock` can take the stock apart: no code
 * creates one any more.
 */
@ns("tpl")
@texts("data:application/json", "error:text/plain")
@noGrep("data")
export class Job {
  template!: Ref<Template, "jobs">;
  subjects!: Ref<AnyObject, "templateJobs">[];
  requestedBy!: Ref<Carrier, "requestedTemplateJobs">;
  @indexed state!: Enum<"open" | "done" | "failed">;
  @indexed worker!: string;
  requestedAt!: DateTime;
  documentDate!: LocalDate;
  templateHash!: string;
  dataHash!: string;
  attempts!: Int;
  title?: string;
  targetRoom?: string;
  errorId?: string;
  toolVersion?: string;
  result?: Ref<Document, "templateJob", "0..1">;
  run?: Ref<Run, "jobs", "0..n">;
}

/**
 * Marks that a drone may work on a rendering. A drone may create it (and so lock documents with
 * `tpl:Rendering`) but never writes the rendering itself; `renderInput`, `store` and `fail` accept
 * only callers that may create it. It is never attached: its only purpose is the right.
 */
@ns("tpl") @requires(Rendering)
export class Attempt {
  note?: string;
}

/**
 * Marks who may end a failed rendering (`retry`, `discard`): whoever may create it, the role
 * `tpl:steward`. It is never attached: its only purpose is the right.
 */
@ns("tpl") @requires(Rendering)
export class Resolve {
  note?: string;
}

/**
 * A batch over a filter: one document per object (serial letters, dunning runs). The run holds
 * its documents (`renderedDocuments`, linked when they are requested; not `documents`, the end
 * every object has as the target of `dms:Document.concerns`); how far it is tells the operation
 * `runState`. The run keeps no counters besides `total`, so that documents finishing at the same
 * time never race for it. `jobs` holds the jobs of 0.2 until `upgradeStock` has taken them apart.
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
  renderedDocuments!: Ref<Document, "templateRun", "0..n">[];
}

/**
 * The configuration of the module in a tenant, kept by its administrators (one object, in the
 * room `tpl`). `dataOperations` lists the operations (`ns:…Data`) that data rules of templates
 * may call: such an operation runs with the rights of whoever asks for a document, so the tenant
 * decides which ones are fit for that.
 */
@ns("tpl")
export class Config extends ModuleConfig {
  dataOperations?: string[];
}

/** The settings of 0.2. Kept until 0.4: `upgradeStock` moves them into `tpl:Config`. */
@ns("tpl")
export class Settings {
  dataOperations?: string[];
}

/**
 * Attached to a document made from a template: what made it, so that it can be checked and made
 * again. A module that asked for documents finds its finished ones by its own mark and
 * `generatedAt.exists()` (its drone account needs `tpl:generatedReader` there).
 */
@ns("tpl") @requires(Document) @movesWithHost
export class Generated {
  template!: Ref<Template, "generated", "0..n">;
  /** the template's state it was made from (see `Rendering.templateHash`) */
  templateHash!: string;
  dataHash!: string;
  engine!: string;
  /** when the content was set; missing on documents made before 0.4 */
  @indexed generatedAt?: DateTime;
}

/**
 * Mark of an object that the operation `upgradeStock` passed over because bringing it over failed
 * (a lock someone held, a refusal the module could not foresee). It lies in the room `tpl`,
 * written by the module's carrier, and carries a `tasks:Task` for the role `tpl:admin`; the
 * module's administrators read it. Every later call of `upgradeStock` passes a marked object
 * over, until a run with `retryFailed` deletes the marks with their tasks and tries the objects
 * again.
 * - `objectId`: the id of the object (a job or a run);
 * - `step`: the step in which it failed (`jobs` or `runs`);
 * - `cause`: the kernel's `error_id` of the failure, if known.
 * When it was marked is the object's own creation time.
 */
@ns("tpl") @noFreeze
export class UpgradeFailure {
  @indexed objectId!: string;
  step!: string;
  cause?: string;
}
