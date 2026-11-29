import { ns, hasContent, texts, noGrep, indexed, partOf, requires, Ref, LocalDate, DateTime, Int, Enum, AnyObject } from "@i3cm/lib";
import { Carrier } from "@i3cm/base";
import { Document } from "@i3cm/dms";

/**
 * A document template. Its content is the template file: a Typst source (`engine` typst, output
 * PDF) or a Word document with tags (`engine` docx, output DOCX or PDF). Each save is a version;
 * a generated document records the version it was made from.
 * - `dataRule`: JSON, how the data of the document are read (see the module's README);
 * - `forType`: offered on objects of this type;
 * - `titlePattern`: title and file name of generated documents, e.g. `Rechnung {number}`
 *   (`{name}` takes a top-level field of the data);
 * - texts `description` (for people) and `sample` (example data, JSON, for previews and checks).
 */
@ns("tpl") @hasContent()
@texts("description:text/markdown", "sample:application/json")
export class Template {
  @indexed name!: string;
  @indexed kind!: Enum<"letter" | "invoice" | "dunning" | "minutes" | "report" | "other">;
  engine!: Enum<"typst" | "docx">;
  output!: Enum<"pdf" | "docx">;
  pdfStandard?: string;
  locale?: string;
  dataRule?: string;
  @indexed forType?: string;
  titlePattern?: string;
  @indexed status!: Enum<"draft" | "active" | "retired">;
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
 * by lock (`@tpl:openJobs`), renders them and stores the result; failures keep the error.
 */
@ns("tpl")
@texts("data:application/json", "error:text/plain")
@noGrep("data")
export class Job {
  template!: Ref<Template, "jobs">;
  subjects!: Ref<AnyObject, "templateJobs">[];
  requestedBy!: Ref<Carrier, "requestedTemplateJobs">;
  @indexed state!: Enum<"open" | "done" | "failed">;
  requestedAt!: DateTime;
  documentDate!: LocalDate;
  templateVersion!: Int;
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

/** A batch over a filter: one job per object (serial letters, dunning runs). */
@ns("tpl")
export class Run {
  template!: Ref<Template, "runs">;
  requestedBy!: Ref<Carrier, "requestedTemplateRuns">;
  filter!: string;
  @indexed state!: Enum<"open" | "done">;
  requestedAt!: DateTime;
  total!: Int;
  done!: Int;
  failed!: Int;
}

/** Attached to a document made from a template: what made it, so that it can be checked and made again. */
@ns("tpl") @requires(Document)
export class Generated {
  template!: Ref<Template, "generated", "0..n">;
  templateVersion!: Int;
  dataHash!: string;
  engine!: string;
}
