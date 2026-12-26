import { ns, hasContent, texts, noGrep, noSearch, indexed, noFreeze, noClone, notClonable, movesWithHost, partOf, requires, retries, failureContext, Ref, LocalDate, DateTime, Int, Enum, AnyObject } from "@i3cm/lib";
import { Carrier, ModuleConfig } from "@i3cm/base";
import { Document } from "@i3cm/dms";

/**
 * A template series: what a template is for (`name`, `kind`, `purpose`, `forType`), and which of
 * its editions (`tpl:Edition`) is in force (`current`). The series itself is never frozen; its
 * editions are. A series without `current` has only a draft. A series that is no longer offered
 * carries `tpl:Retired`.
 * - `forType`: offered on objects of this type;
 * - `purpose`: what the series is for, set by the module that brings it (`accounting:invoice`); a
 *   module finds its base template by it. Unique per room among series that are not retired
 *   (checked by the hook `checkTemplate`).
 * The other attributes, the content and the texts are kept for the stock of 0.4: only
 * `upgradeStock` reads them, to make edition 1 of the series.
 */
@ns("tpl") @hasContent() @notClonable
@texts("description:text/markdown", "sample:application/json")
export class Template {
  @indexed name!: string;
  @indexed kind!: Enum<"letter" | "letterhead" | "invoice" | "dunning" | "minutes" | "report" | "other">;
  @indexed purpose?: string;
  @indexed forType?: string;
  /** the edition in force; none while the series has only a draft */
  current?: Ref<Edition, "currentOf", "0..1">;
  /** kept for the stock of 0.4 */
  engine?: Enum<"typst" | "docx" | "odt" | "latex">;
  /** kept for the stock of 0.4 */
  output?: Enum<"pdf" | "docx" | "odt">;
  /** kept for the stock of 0.4 */
  pdfRoute?: Enum<"office" | "worker">;
  /** kept for the stock of 0.4 */
  pdfStandard?: string;
  /** kept for the stock of 0.4 */
  eInvoice?: Enum<"factur-x-en16931" | "factur-x-basic">;
  /** kept for the stock of 0.4 */
  locale?: string;
  /** kept for the stock of 0.4 */
  dataRule?: string;
  /** kept for the stock of 0.4 */
  titlePattern?: string;
  /** kept for the stock of 0.4: a template of 0.4 that `upgradeStock` has not brought over yet */
  @indexed status?: Enum<"draft" | "active" | "retired">;
}

/**
 * One state of a series: the template file (content), its technique and its parts (`tpl:Asset`).
 * States without a field of their own: a draft is not frozen; a published edition is frozen and
 * numbered (`publish`); a proof is frozen and carries `proof` (`proof`); the edition in force is
 * the target of `current` of its series. Only the module's carrier freezes an edition. A document
 * points to the edition it is made from, so a new edition never changes a waiting document.
 * - `engine`, `output`: a Typst source (typst, pdf), a Word or OpenDocument text with tags (docx
 *   or odt, output itself or pdf), or a LaTeX source (latex, pdf);
 * - `pdfRoute`: DOCX or ODT to PDF: `office` (default) with LibreOffice in a drone (worker
 *   `templates-office`), `worker` with the built-in converter of the worker `templates`;
 * - `eInvoice`: an electronic invoice (EN 16931, CII) embedded as Factur-X / ZUGFeRD; only with
 *   engine typst and output pdf, PDF/A-3b;
 * - `dataRule`: JSON, how the data of the document are read (see MODULE.md);
 * - `titlePattern`: title and file name of documents, e.g. `Invoice {number}`;
 * - `legacyHash`: only on edition 1 made by `upgradeStock`: the template hash of 0.4 it stands for;
 * - texts `description` (for people) and `sample` (example data, JSON, used by `proof`).
 */
@ns("tpl") @hasContent()
@texts("description:text/markdown", "sample:application/json")
export class Edition {
  /** not taken over by a clone: the order that clones names the series */
  @noClone template!: Ref<Template, "editions">;
  /** given at publication (1, 2, 3 ...); a draft and a proof have none */
  @indexed @noClone number?: Int;
  engine!: Enum<"typst" | "docx" | "odt" | "latex">;
  output!: Enum<"pdf" | "docx" | "odt">;
  pdfRoute?: Enum<"office" | "worker">;
  pdfStandard?: string;
  eInvoice?: Enum<"factur-x-en16931" | "factur-x-basic">;
  locale?: string;
  dataRule?: string;
  titlePattern?: string;
  /** a proof edition: frozen, never numbered, never current */
  @noClone proof?: boolean;
  /** only on edition 1 made by upgradeStock: the template hash of 0.4 it stands for */
  @indexed @noClone legacyHash?: string;
}

/**
 * A file an edition uses (logo, font, Typst include, image), by the name the template uses. Part
 * of its edition; `template` holds the assets of templates of 0.4 until `upgradeStock` moves them
 * to edition 1.
 */
@ns("tpl") @hasContent()
export class Asset {
  @partOf edition?: Ref<Edition, "assets">;
  /** kept for the stock of 0.4 */
  @partOf template?: Ref<Template, "assets">;
  @indexed name!: string;
  /** `asset` (default): an input of the worker; `attachment`: a file that goes along */
  role?: Enum<"asset" | "attachment">;
}

/**
 * The series is no longer offered: `request` and `startRun` refuse it. Attached and taken off by
 * whoever may write the series (`retire`, `revive`). `retiredBy` is as stated by whoever attached
 * it (the hook `checkTemplate` only asks that it names an account that wrote it); the kernel's
 * version list is authoritative.
 */
@ns("tpl") @requires(Template) @noClone
export class Retired {
  @indexed retiredSince!: DateTime;
  reason?: string;
  retiredBy?: Ref<Carrier, "retiredTemplates", "0..n">;
}

/**
 * A document still to be made, attached to the `dms:Document` that the caller creates without
 * content when it is requested (`tpl:request`, or an order of the caller's own that the hooks of
 * this type check): the series, the edition it is made from, the worker and the data, read with
 * the rights of the person who asked when they asked, or given by the caller (text
 * `renderingData`). A drone takes it by lock (`@tpl:toRender`, `@tpl:toRenderOffice` or
 * `@tpl:toRenderLatex`, by worker), renders it and stores the result: the content is set, this
 * part is taken off and `tpl:Generated` attached. It is the processing type of the drones: the
 * kernel counts failed attempts and, at the third or a final one, attaches
 * `tpl:RenderingFailure` (failure context `tpl:render`). An error the module knew when it accepted
 * the request (a limit of the processing) stands in `rejectedWith`, with the text `rejectedDetail`;
 * the drone reports it as final. A document waiting here cannot be frozen.
 */
@ns("tpl") @requires(Document) @movesWithHost @noFreeze
@retries(3) @failureContext("render")
@texts("renderingData:application/json", "rejectedDetail:text/plain", "renderingError:text/plain")
@noGrep("renderingData", "rejectedDetail", "renderingError") @noSearch("renderingData", "rejectedDetail", "renderingError")
export class Rendering {
  template!: Ref<Template, "renderings">;
  /** the edition it is made from; required for every new rendering (hook `checkRendering`) */
  edition?: Ref<Edition, "renderings", "0..n">;
  /** who asked for it; empty for a request of 0.2 whose account could not be read */
  requestedBy?: Ref<Carrier, "requestedRenderings", "0..n">;
  /** the worker that renders it: `templates`, `templates-office` or `templates-latex` */
  @indexed worker!: string;
  requestedAt!: DateTime;
  /** missing when no data are kept (a limit of the processing was reached at the request) */
  dataHash?: string;
  /** a proof of a draft (`tpl:proof`) */
  proof?: boolean;
  /** the batch run that made it */
  run?: Ref<Run, "runRenderings", "0..n">;
  /** an error the module knew when it accepted the request: the drone reports it as final */
  @indexed rejectedWith?: string;
  /** kept for the stock of 0.4 */
  @indexed state?: Enum<"open" | "failed">;
  /** kept for the stock of 0.4 */
  templateHash?: string;
  /** kept for the stock of 0.4 */
  attempts?: Int;
  /** kept for the stock of 0.4 */
  @indexed errorId?: string;
}

/**
 * A document job of 0.2. Kept until 0.4 so that `upgradeStock` can take the stock apart: no code
 * creates one any more.
 */
@ns("tpl") @notClonable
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
 * A batch run: one document per selected object (serial letters, dunning runs). `startRun` creates
 * it through the module's carrier in the target room, with the edition in force, the ids selected
 * (text `selected`, at most 20 000, in a fixed order), how they were selected (`selection`) and the
 * mark of the module that asks (`mark`). While it carries `tpl:RunPending`, the operations drone
 * creates its documents portion by portion (`tpl:stepRun`); `created` counts how many leading ids
 * of `selected` have their documents, written with each portion. Its documents point to it
 * (`runRenderings` while they wait, `runDocuments` once made). Only the module's carrier writes a
 * run. Runs of 0.4 hold their documents at `renderedDocuments` and keep `filter` and `cursor`.
 */
@ns("tpl") @notClonable
@texts("selected:application/json", "selection:application/json", "mark:application/json")
@noGrep("selected", "mark") @noSearch("selected", "mark")
export class Run {
  template!: Ref<Template, "runs">;
  /** the edition the documents are made from, resolved at the start */
  edition?: Ref<Edition, "runs", "0..n">;
  requestedBy!: Ref<Carrier, "requestedTemplateRuns">;
  requestedAt!: DateTime;
  /** number of ids in `selected` (so far, while selecting) */
  total!: Int;
  /** the room the documents go to (room id) */
  targetRoom?: string;
  documentDate?: LocalDate;
  /** while the selection is being collected: where the next call continues; empty once complete */
  selectedUntil?: string;
  /** how many leading ids of `selected` have their documents */
  created?: Int;
  /** kept for runs of 0.4 */
  filter?: string;
  /** kept for runs of 0.4 */
  cursor?: string;
  /** kept for runs of 0.4: their documents */
  renderedDocuments!: Ref<Document, "templateRun", "0..n">[];
}

/**
 * Work for the operations drone: create the documents of the run (`tpl:stepRun`). The processing
 * type of that drone: the kernel attaches `tpl:RunPendingFailure` (failure context `tpl:run`) at
 * the third or a final failure. Phase `check` reads every selected object first; phase `create`
 * makes the documents; `done` is the position in `selected` up to which the phase has handled the
 * ids. `tx` stays empty in this version.
 */
@ns("tpl") @requires(Run) @noFreeze @retries(3) @failureContext("run")
export class RunPending {
  @indexed phase!: Enum<"check" | "create">;
  done!: Int;
  tx?: string;
}

/** What `stepRun` found missing: text `missing`, a JSON list of at most 1 000 `{id, reason}`;
 *  `count` is the full number. */
@ns("tpl") @requires(Run) @noClone
@texts("missing:application/json")
@noGrep("missing") @noSearch("missing")
export class RunMissing {
  count!: Int;
}

/** Stays after the end of a run: how many documents it made and how it ended (`closed`: a run of
 *  0.4 ended by `upgradeStock`). */
@ns("tpl") @requires(Run) @noClone
export class RunReport {
  created!: Int;
  @indexed outcome!: Enum<"created" | "cancelled" | "closed">;
  endedAt!: DateTime;
}

/** Whoever asked for the run wants it stopped; the next `stepRun` ends it. */
@ns("tpl") @requires(Run) @noClone
export class RunCancel {
  note?: string;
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
@ns("tpl") @notClonable
export class Settings {
  dataOperations?: string[];
}

/**
 * Attached to a document made from a template: what made it, so that it can be checked and made
 * again. New documents name their edition; documents of 0.4 keep `template` and `templateHash`
 * (the edition of 0.4 they stand for has that hash as `legacyHash`). A module that asked for
 * documents finds its finished ones by its own mark and `generatedAt.exists()` (its drone account
 * needs `tpl:generatedReader` there).
 */
@ns("tpl") @requires(Document) @movesWithHost @noClone
export class Generated {
  edition?: Ref<Edition, "generated", "0..n">;
  /** documents of 0.4 only */
  template?: Ref<Template, "generated", "0..n">;
  /** documents of 0.4 only: the template's state they were made from */
  templateHash?: string;
  dataHash!: string;
  engine!: string;
  /** the worker's version */
  toolVersion?: string;
  /** the batch run that made it */
  run?: Ref<Run, "runDocuments", "0..n">;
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
 * - `objectId`: the id of the object (a job, a run, a template or a document);
 * - `step`: the step in which it failed (`jobs`, `runs`, `templates`, `documents`, `openRuns`);
 * - `cause`: the kernel's `error_id` of the failure, if known.
 * When it was marked is the object's own creation time.
 */
/**
 * The state of `upgradeStock` at the server: the open transaction in which it brings one series
 * over (`tx`), the series and since when. One object in the room `tpl`, and one more with `dry`
 * for a dry run; only the module's carrier writes them, and a module administrator reads them.
 */
@ns("tpl") @noFreeze @notClonable
export class UpgradeState {
  dry?: boolean;
  tx?: string;
  template?: string;
  startedAt?: string;
}

/**
 * A pickup ticket for the file of a template of 0.4 that `upgradeStock` took in one call, for the
 * request of the series' transaction in a later call: a ticket module code takes is written in the
 * open order and is found by a request of an explicit transaction only once that order is
 * committed. `version` is the template's version it was taken for, `tries` counts the tickets
 * refused before. One object per template in the room `tpl` (also written by a dry run, and kept
 * for the real run), deleted once the end of the template's transaction committed and when the
 * step of a real run ends; until then a rollback, an abort or a dry run leaves the ticket valid
 * and it is sent again. Only the module's
 * carrier writes them, and a ticket gives the file to whoever holds it: no profile of the module
 * reads them, but an account with `read` on every type in `tpl` or with `history` there sees the
 * ticket (valid for at most 24 hours).
 */
@ns("tpl") @noFreeze @notClonable
export class UpgradeTicket {
  @indexed template!: string;
  ticket!: string;
  version!: Int;
  tries!: Int;
}

@ns("tpl") @noFreeze @notClonable
export class UpgradeFailure {
  @indexed objectId!: string;
  step!: string;
  cause?: string;
}

/**
 * Marks that a drone may work on a rendering. A drone may create it (and so lock documents with
 * `tpl:Rendering`); `renderInput` and `store` accept only callers that may create it. It is never
 * attached: its only purpose is the right.
 */
@ns("tpl") @requires(Rendering) @noClone
export class Attempt {
  note?: string;
}

/**
 * Marks that a drone may work on a run. A drone may create it (and so lock runs with
 * `tpl:RunPending`); `stepRun` and `failRun` accept only callers that may create it. It is never
 * attached: its only purpose is the right.
 */
@ns("tpl") @requires(Run) @noClone
export class RunAttempt {
  note?: string;
}

/**
 * Marks who may end a failed rendering (`retry`, `discard`) or a failed run (`retryRun`,
 * `cancelRun`): whoever may create it, the role `tpl:steward`. It is never attached: its only purpose is the right.
 */
@ns("tpl") @requires(Rendering, Run) @noClone
export class Resolve {
  note?: string;
}
