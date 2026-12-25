import { ApiError, I3cmElement, el, loadBatches, type Api } from "@i3cm/ui";
import { errorView, locate, newKey, postJson } from "./common.ts";

/** Media type and engine per extension of a template file; another extension is not sent. */
export const TEMPLATE_FILES: Record<string, { mediaType: string; engine: string }> = {
  typ: { mediaType: "text/x-typst", engine: "typst" },
  docx: { mediaType: "application/vnd.openxmlformats-officedocument.wordprocessingml.document", engine: "docx" },
  odt: { mediaType: "application/vnd.oasis.opendocument.text", engine: "odt" },
  tex: { mediaType: "application/x-tex", engine: "latex" },
};

/** The fixed names of the texts of a template in the aspect. */
export const SAMPLE = "sample.json";
export const DESCRIPTION = "description.md";

/** A file the browser picked: the part of `File` the component uses. */
export interface Picked { name: string; size: number; text(): Promise<string> }

const ext = (name: string): string => {
  const i = name.lastIndexOf(".");
  return i < 0 ? "" : name.slice(i + 1).toLowerCase();
};

type Kind = "template" | "sample" | "description" | "asset";
interface Pending { kind: Kind; file: Picked }

const ASPECT = "tpl:templates";
const A = encodeURIComponent(ASPECT);
/** Pages of a template's children read at most to find its folder `assets`. */
export const MAX_CHILD_PAGES = 20;

/** The engine a template file name stands for, by its extension; undefined for another one. */
export const engineOf = (name: string): string | undefined => TEMPLATE_FILES[ext(name)]?.engine;

/**
 * The last save, per template id: which element saved and when. After a save the component
 * reports a change, and the frame then builds the node again with a new element: the first other
 * element that loads the template within a few seconds takes the message over and shows it, once;
 * a later one does not. The entry holds a token, not the element.
 */
const saved = new Map<string, { by: object; at: number }>();
/** How long after a save a new element takes "Saved." over, in milliseconds. */
const SAVED_FRESH_MS = 10_000;

/**
 * Whether `request` would refuse an asset of this name next to these: the same rule, names
 * compared exactly (case matters), none empty, none `template`.
 */
export function assetNameTaken(name: string, names: string[]): boolean {
  return name === "" || name === "template" || names.includes(name);
}

/**
 * Upload a file with an upload token and attach it as the content of an object in one order
 * (`content` with `ticket`, `filename`, `mediaType`, against the version read). A ticket the order
 * did not use is released.
 */
export async function uploadContent(api: Api, id: string, version: number | null, file: Picked, mediaType: string): Promise<void> {
  const tok = (await (await api("/v1/upload-tokens", { method: "POST" })).json()) as { token?: string; url?: string };
  if (!tok.token || !tok.url) throw new Error("upload token without token or url");
  const up = (await (await api(`${tok.url}?single=1&mediaType=${encodeURIComponent(mediaType)}`, {
    method: "POST",
    headers: { Authorization: `Upload ${tok.token}`, "X-Filename": encodeURIComponent(file.name) },
    body: file as unknown as BodyInit,
  })).json()) as { ticket?: string };
  if (!up.ticket) throw new Error("upload without ticket");
  const order: Record<string, unknown> = { ops: [{ op: "content", id, mediaType, filename: file.name, ticket: up.ticket }] };
  if (version != null) order.expectVersions = { [id]: version };
  try {
    await postJson(api, "/v1/orders", order);
  } catch (e) {
    try {
      await postJson(api, "/v1/tickets/release", { ticket: up.ticket });
    } catch {
      // the ticket expires on its own
    }
    throw e;
  }
}

/**
 * `<tpl-template-files>`, in the node of an edition (a draft; a published edition is frozen and
 * the kernel refuses every write, which is shown as it is): sets or replaces the template file (upload
 * and `content` in one order, which sets the file name and media type too), replaces the sample
 * data and the description, and adds assets into the folder `assets`. Every call runs with the
 * caller's rights; a refusal of the kernel is shown as it is.
 */
export class TemplateFilesElement extends I3cmElement {
  node: string | null = null;
  files: string[] = [];
  content: { filename?: string; mediaType?: string } | null = null;
  engine = "";
  version: number | null = null;
  pending: Pending | null = null;
  message: HTMLElement | null = null;
  busy = false;
  /** This element shows "Saved." (it saved, or took the message over) until the next pick. */
  private savedHere = false;
  private loadedFor: string | null = null;
  /** Identifies this element in `saved` without holding it. */
  private readonly token = {};

  override update(): void {
    const id = this.context?.id ?? null;
    if (!this.api || !id) return;
    if (this.loadedFor !== id) {
      this.loadedFor = id;
      const last = saved.get(id);
      if (last && last.by !== this.token) {
        saved.delete(id);
        if (Date.now() - last.at < SAVED_FRESH_MS) this.savedHere = true;
      }
      void this.load();
    }
  }

  /** The node id: from the node the component stands in, else located. */
  private async nodeId(): Promise<string | null> {
    const n = this.context?.node?.node;
    if (typeof n === "string" && n) return n;
    const id = this.context?.id;
    return id ? locate(this.api, this.context?.aspect || ASPECT, id) : null;
  }

  /** Read the node's files and the template's content, engine and version. */
  async load(): Promise<void> {
    const id = this.context?.id;
    if (!id) return;
    try {
      this.node = await this.nodeId();
      if (this.node) {
        const d = (await (await this.api(`/v1/aspects/${A}/node?node=${encodeURIComponent(this.node)}`)).json()) as { files?: unknown };
        this.files = Array.isArray(d.files) ? d.files.filter((f): f is string => typeof f === "string") : [];
      }
      const o = (await (await this.api(`/v1/objects/${encodeURIComponent(id)}`)).json()) as {
        _version?: number; content?: { filename?: string; mediaType?: string } | null; parts?: Array<{ type?: string; attributes?: Record<string, unknown> }>;
      };
      this.version = typeof o._version === "number" ? o._version : null;
      this.content = o.content ?? null;
      const engine = o.parts?.find((p) => p.type === "tpl:Edition" || p.type === "tpl:Template")?.attributes?.engine;
      this.engine = typeof engine === "string" ? engine : String(this.context?.attrs?.engine ?? "");
      this.draw();
    } catch (e) {
      this.message = errorView(e);
      this.draw();
    }
  }

  /** Whether the node already has the file a pick would write. */
  private exists(kind: Kind): boolean {
    if (kind === "template") return !!this.content;
    if (kind === "sample") return this.files.includes(SAMPLE);
    if (kind === "description") return this.files.includes(DESCRIPTION);
    return false;
  }

  /** A file was picked: check it, then ask where a file is replaced, else send it. */
  async pick(kind: Kind, file: Picked | null | undefined): Promise<void> {
    if (!file || this.busy) return;
    this.message = null;
    const id = this.context?.id;
    if (id) saved.delete(id);
    this.savedHere = false;
    if (kind === "template" && !TEMPLATE_FILES[ext(file.name)]) {
      this.pending = null;
      this.message = el("p", { class: "tpl-error", role: "alert" }, this.t("tpl-ui-file-unknown-extension", { name: file.name }));
      this.draw();
      return;
    }
    if (kind === "sample") {
      try {
        JSON.parse(await file.text());
      } catch {
        this.pending = null;
        this.message = el("p", { class: "tpl-error", role: "alert" }, this.t("tpl-ui-sample-invalid"));
        this.draw();
        return;
      }
    }
    this.pending = { kind, file };
    if (this.exists(kind)) this.draw();
    else await this.send();
  }

  /** Send the pending file. */
  async send(): Promise<void> {
    const p = this.pending;
    const id = this.context?.id;
    if (!p || !id || this.busy) return;
    this.busy = true;
    this.draw();
    try {
      if (p.kind === "template") {
        await uploadContent(this.api, id, this.version, p.file, TEMPLATE_FILES[ext(p.file.name)].mediaType);
      } else if (p.kind === "asset") {
        const folder = await this.assetsFolder();
        if (assetNameTaken(p.file.name, await this.assetNames(id))) {
          this.busy = false;
          this.pending = null;
          this.message = el("p", { class: "tpl-error", role: "alert" }, this.t(p.file.name === "template" || !p.file.name ? "tpl-ui-asset-reserved" : "tpl-ui-asset-exists", { name: p.file.name }));
          this.draw();
          return;
        }
        await this.api(`/v1/aspects/${A}/drop?node=${encodeURIComponent(folder)}&name=${encodeURIComponent(p.file.name)}`, {
          method: "POST", headers: { "Idempotency-Key": newKey() }, body: p.file as unknown as BodyInit,
        });
      } else {
        const name = p.kind === "sample" ? SAMPLE : DESCRIPTION;
        if (!this.node) throw new Error(this.t("tpl-ui-no-node"));
        await this.api(`/v1/aspects/${A}/file?node=${encodeURIComponent(this.node)}&name=${encodeURIComponent(name)}`, {
          method: "PUT", headers: { "Idempotency-Key": newKey() }, body: p.file as unknown as BodyInit,
        });
      }
      this.pending = null;
      saved.set(id, { by: this.token, at: Date.now() });
      this.savedHere = true;
      this.busy = false;
      this.changed();
      await this.load();
    } catch (e) {
      this.busy = false;
      this.pending = null;
      this.message = errorView(e);
      this.draw();
    }
  }

  /**
   * The node of the folder `assets` below the template: the child that is neither file nor
   * object. The folder's node id carries its translated label, so it is found by its shape; this
   * holds while the template's node has exactly one folder (see the aspect `tpl:templates`).
   * The children are paged by the kernel's opaque cursor (`I3cm-Next`, passed back as `after`)
   * until it is absent: a short or empty page is not the end.
   */
  private async assetsFolder(): Promise<string> {
    if (!this.node) throw new Error(this.t("tpl-ui-no-node"));
    let after: string | null = null;
    for (let page = 0; page < MAX_CHILD_PAGES; page++) {
      const r = await this.api(`/v1/aspects/${A}/children?node=${encodeURIComponent(this.node)}${after ? `&after=${encodeURIComponent(after)}` : ""}`);
      const kids = (await r.json()) as Array<{ node?: string; file?: boolean; id?: string | null }>;
      const f = Array.isArray(kids) ? kids.find((k) => k && k.file === false && !k.id && typeof k.node === "string") : undefined;
      if (f?.node) return f.node;
      after = r.headers.get("I3cm-Next");
      // the folder is not there: the listing ended without it
      if (!after) throw new ApiError(404, { error_id: "aspect.no_folder", description: this.t("tpl-ui-no-assets-folder") });
      // the kernel may skip or repeat an entry between two pages when the children change
      // meanwhile; the folder `assets` is made with the template and stays, so it is not missed
    }
    // not found within the pages read: stop instead of reading without end
    throw new ApiError(409, { error_id: "tpl.ui_too_many_children", description: this.t("tpl-ui-too-many-children", { pages: MAX_CHILD_PAGES }) });
  }

  /**
   * The names of the template's assets, as `request` reads them: the reference end `assets` of
   * the template and the attribute `name` of each `tpl:Asset`.
   */
  private async assetNames(id: string): Promise<string[]> {
    const r = await this.api("/v1/objects/batch", {
      method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ ids: [id], references: true }),
    });
    const body = (await r.json()) as { objects?: Array<{ references?: Record<string, unknown> }> };
    const refs = body.objects?.[0]?.references?.assets;
    const ids = Array.isArray(refs) ? refs.filter((x): x is string => typeof x === "string") : [];
    if (!ids.length) return [];
    const assets = await loadBatches<{ parts?: Array<{ type?: string; attributes?: Record<string, unknown> }> }>(this.api, ids);
    return assets.map((o) => o.parts?.find((p) => p.type === "tpl:Asset")?.attributes?.name)
      .filter((n): n is string => typeof n === "string");
  }

  /** The hint that the file does not fit the template's `engine`, from what is loaded or picked. */
  private mismatch(): HTMLElement | null {
    const name = this.pending?.kind === "template" ? this.pending.file.name : this.content?.filename;
    const file = name ? engineOf(name) : undefined;
    if (!this.engine || !file || file === this.engine) return null;
    return el("p", { class: "tpl-hint tpl-engine-mismatch" }, this.t("tpl-ui-engine-mismatch", { engine: this.engine, file }));
  }

  private picker(kind: Kind, label: string, accept: string | null): HTMLElement {
    return el("label", { class: "tpl-pick" }, label, " ",
      el("input", { type: "file", accept, disabled: this.busy, "data-kind": kind,
        onchange: (ev: Event) => {
          const input = ev.target as HTMLInputElement | null;
          void this.pick(kind, input?.files?.[0] as unknown as Picked | undefined);
          if (input) input.value = "";
        } }));
  }

  draw(): void {
    const t = this.t;
    const current = this.content?.filename
      ? el("p", {}, t("tpl-ui-template-file", { name: this.content.filename }))
      : el("p", { class: "tpl-status" }, t("tpl-ui-template-file-none"));
    const pending = this.pending
      ? el("div", { class: "tpl-pending" },
        el("p", {}, t("tpl-ui-picked", { name: this.pending.file.name, size: this.pending.file.size })),
        this.busy
          ? el("p", { class: "tpl-status", "aria-busy": "true" }, t("tpl-ui-sending"))
          : el("div", { class: "tpl-question", role: "group" },
            el("span", {}, t("tpl-ui-replace-question")),
            el("button", { type: "button", class: "tpl-yes", onclick: () => void this.send() }, t("tpl-ui-yes")),
            el("button", { type: "button", class: "tpl-no", onclick: () => { this.pending = null; this.draw(); } }, t("tpl-ui-no"))))
      : null;
    this.replaceChildren(el("div", { class: "tpl-files" },
      current,
      this.picker("template", t("tpl-ui-pick-template"), ".typ,.docx,.odt,.tex"),
      this.picker("sample", t("tpl-ui-pick-sample"), ".json,application/json"),
      this.picker("description", t("tpl-ui-pick-description"), ".md,text/markdown"),
      this.picker("asset", t("tpl-ui-pick-asset"), null),
      pending,
      this.mismatch(),
      this.message ?? this.savedNote()));
  }

  /** "Saved." after this element saved, or once in the element the frame built after a save. */
  private savedNote(): HTMLElement | null {
    if (!this.savedHere || this.busy || this.pending) return null;
    return el("p", { class: "tpl-done", role: "status" }, this.t("tpl-ui-saved"));
  }
}
