import { ApiError, I3cmElement, el, loadBatches, pageHref, type Api } from "@i3cm/ui";
import {
  addAnswer, chunks, discardQuestion, download, emptyOutcome, errorView, locate, operation, outcomeView, question, redraw, resolveFailures, type Outcome,
} from "./common.ts";
import { goToNode, templateRow } from "./template-list.ts";
import { stateView } from "./state.ts";
import type { ResolveElement } from "./resolve.ts";

/** Ids per page of the list, objects per batch read with references, documents per call. */
export const PAGE = 200;
export const BATCH = 50;
export const PER_CALL = 50;

/** A failed document as the list shows it: only attributes of `tpl:Rendering`, never a title. */
export interface FailedRow {
  id: string; requestedAt: string; attempts: string; errorId: string; state: string; template: string | null;
  /** The kernel holds the failure (`tpl:RenderingFailure`): resolved through its failure list. */
  kernel?: boolean;
  /** The failure's message, when the kernel holds it. */
  message?: string;
}
/** A template of a group: name and status, or null when the caller cannot read it. */
export interface TemplateInfo { name: string; status: string }
/** What an opened row holds. */
interface Detail { node: string | null; error: string | null; failure: unknown; loading: boolean; downloading: boolean }

type Obj = { id?: unknown; parts?: unknown; references?: unknown };
const text = (v: unknown): string => (v == null ? "" : String(v));

/** The error id at the front of a failure's message (`<errorId>: <description>`); behind
 *  `tpl.rejected: ` stands the id the module rejected with; `tpl.render_failed` without one. */
export function errorIdOf(message: string): string {
  const front = (m: string): [string, string] | null => {
    const i = m.indexOf(": ");
    if (i < 0) return null;
    const id = m.slice(0, i);
    return /^[a-z0-9_-]+(\.[a-z0-9_-]+)+$/.test(id) ? [id, m.slice(i + 2)] : null;
  };
  const f = front(message);
  if (!f) return "tpl.render_failed";
  if (f[0] === "tpl.rejected") return front(f[1])?.[0] ?? f[0];
  return f[0];
}

/** The row of a document from a batch read with references: failed when the kernel attached
 *  `tpl:RenderingFailure` (error id and attempts from it); a document of 0.4 not brought over yet
 *  keeps its stored state. */
export function failedRow(o: Obj): FailedRow {
  const parts = Array.isArray(o.parts) ? (o.parts as Array<{ type?: string; attributes?: Record<string, unknown> }>) : [];
  const a = parts.find((p) => p.type === "tpl:Rendering")?.attributes ?? {};
  const f = parts.find((p) => p.type === "tpl:RenderingFailure")?.attributes;
  const refs = (o.references ?? {}) as Record<string, unknown>;
  const tpl = Array.isArray(refs.template) && typeof refs.template[0] === "string" ? refs.template[0].toLowerCase() : null;
  if (f) {
    return {
      id: text(o.id).toLowerCase(), requestedAt: text(a.requestedAt), attempts: text(f.attempts), errorId: errorIdOf(text(f.message)),
      state: "failed", template: tpl, kernel: true, message: text(f.message),
    };
  }
  return { id: text(o.id).toLowerCase(), requestedAt: text(a.requestedAt), attempts: text(a.attempts), errorId: text(a.errorId), state: text(a.state), template: tpl };
}

/** Objects with their references, in batches of 50 (the kernel's limit with references). */
export async function loadWithReferences(api: Api, ids: string[]): Promise<Obj[]> {
  const out: Obj[] = [];
  for (const part of chunks(ids, BATCH)) {
    const r = await api("/v1/objects/batch", {
      method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ ids: part, references: true }),
    });
    const body = (await r.json()) as { objects?: Obj[] };
    out.push(...(body.objects ?? []));
  }
  return out;
}

/** The document an error names in its params, if it names one. */
export function namedDocument(e: unknown): string | null {
  if (!(e instanceof ApiError)) return null;
  const p = e.params ?? {};
  for (const k of ["document", "id", "object"]) if (typeof p[k] === "string") return (p[k] as string).toLowerCase();
  return null;
}

/** A time as the reader's locale writes it; a value that is no time stays as it is. */
export function localTime(v: string, lang: string): string {
  if (!v) return v;
  const d = new Date(v);
  if (Number.isNaN(d.getTime())) return v;
  try {
    return d.toLocaleString(lang || undefined);
  } catch {
    return v;
  }
}

const RENDERINGS = "tpl:renderings";
const R = encodeURIComponent(RENDERINGS);

/**
 * `<tpl-failed-list>`: the failed documents the caller reads (named filter
 * `@tpl:failedRenderings`), grouped by template and error id, with their details in the row and
 * `retry` and `discard` for one or many. Opened for a node, the page pins that document on top.
 */
export class FailedListElement extends I3cmElement {
  order: string[] = [];
  rows = new Map<string, FailedRow>();
  templates = new Map<string, TemplateInfo | null>();
  /** The last id read: the next page starts after it. */
  cursor: string | null = null;
  ended = false;
  selected = new Set<string>();
  open = new Set<string>();
  details = new Map<string, Detail>();
  pinned: FailedRow | null = null;
  pinnedMissing = false;
  marked: string | null = null;
  busy = false;
  asking = false;
  /** Where the focus goes with the next redraw: "No" of a question just opened, or its trigger. */
  focusNext: string | null = null;
  loading = false;
  failure: unknown = null;
  result: HTMLElement | null = null;
  /** Pages read so far; reading again reads as many. */
  pagesRead = 0;
  private started = false;
  private seq = 0;
  /**
   * The `<tpl-resolve>` of each opened row, kept across redraws so that its question, its busy
   * state and its answer stay; `resolved` holds the rows whose own action changed something.
   */
  private resolvers = new Map<string, ResolveElement>();
  private resolved = new Set<string>();

  override update(): void {
    if (!this.api) return;
    if (!this.started) {
      this.started = true;
      this.addEventListener("i3cm-changed", (ev: Event) => {
        const from = ev.target as Element | null;
        if (from && from !== this && from.localName === "tpl-resolve") {
          const id = from.getAttribute("document");
          if (id) this.resolved.add(id);
        }
        void this.refresh();
      });
      void this.refresh();
    }
  }

  /** Read the list again from the start; the selection keeps the ids still listed. */
  async refresh(): Promise<void> {
    const mine = ++this.seq;
    this.loading = true;
    this.draw();
    try {
      const order: string[] = [];
      const rows = new Map<string, FailedRow>();
      let after: string | null = null;
      let ended = false;
      // as many pages as were read before, at least one
      const pages = Math.max(1, this.pagesRead);
      let read = 0;
      for (let i = 0; i < pages && !ended; i++) {
        const page = await this.page(after);
        if (mine !== this.seq) return;
        read++;
        if (!page.ids.length) ended = true;
        else after = page.ids[page.ids.length - 1];
        for (const r of page.rows) if (!rows.has(r.id)) { rows.set(r.id, r); order.push(r.id); }
      }
      const pinned = await this.loadPinned();
      if (mine !== this.seq) return;
      await this.loadTemplates([...rows.values(), ...(pinned ? [pinned] : [])]);
      if (mine !== this.seq) return;
      Object.assign(this, { order, rows, cursor: after, ended, pinned, pagesRead: read });
      for (const id of [...this.selected]) if (!rows.has(id) && pinned?.id !== id) this.selected.delete(id);
      this.dropResolvers();
      this.failure = null;
    } catch (e) {
      if (mine !== this.seq) return;
      this.failure = e;
    }
    this.loading = false;
    this.draw();
    if (this.pinned && !this.details.has(this.pinned.id)) void this.loadDetail(this.pinned.id);
  }

  /**
   * Forget the row actions of documents no longer listed. A row that went away through its own
   * action leaves its answer in the list's result, so the action is confirmed.
   */
  private dropResolvers(): void {
    const listed = (id: string) => this.rows.has(id) || this.pinned?.id === id;
    const done: HTMLElement[] = [];
    for (const [id, r] of [...this.resolvers]) {
      if (listed(id)) continue;
      if (this.resolved.has(id) && r.result) done.push(el("div", { class: "tpl-row-result", "data-id": id }, `${id.slice(0, 8)}: `, r.result));
      this.resolvers.delete(id);
    }
    this.resolved.clear();
    if (done.length) this.result = el("div", { class: "tpl-result" }, done);
  }

  /** Load the next page. The list ends only with an empty page. */
  async more(): Promise<void> {
    if (this.ended || this.loading) return;
    const mine = ++this.seq;
    this.loading = true;
    this.draw();
    try {
      const page = await this.page(this.cursor);
      await this.loadTemplates(page.rows);
      if (mine !== this.seq) return;
      this.pagesRead++;
      if (!page.ids.length) this.ended = true;
      else this.cursor = page.ids[page.ids.length - 1];
      for (const r of page.rows) if (!this.rows.has(r.id)) { this.rows.set(r.id, r); this.order.push(r.id); }
    } catch (e) {
      if (mine !== this.seq) return;
      this.failure = e;
    }
    this.loading = false;
    this.draw();
  }

  /** One page of ids after `after`, with the rows of the documents that are still failed. */
  private async page(after: string | null): Promise<{ ids: string[]; rows: FailedRow[] }> {
    const q = `/v1/types/tpl%3ARendering/objects?where=@tpl:failedRenderings&limit=${PAGE}${after ? `&after=${encodeURIComponent(after)}` : ""}`;
    const list = (await (await this.api(q)).json()) as Array<{ id?: string }>;
    const ids = (Array.isArray(list) ? list : []).map((x) => text(x.id)).filter(Boolean);
    const objects = ids.length ? await loadWithReferences(this.api, ids) : [];
    return { ids, rows: objects.map(failedRow).filter((r) => r.state === "failed") };
  }

  /** The document of the node the page was opened for, if any. */
  private async loadPinned(): Promise<FailedRow | null> {
    this.pinnedMissing = false;
    const id = this.context?.id;
    if (!id) return null;
    const [o] = await loadWithReferences(this.api, [id]);
    const row = o ? failedRow(o) : null;
    if (!row || row.state !== "failed") {
      this.pinnedMissing = true;
      return null;
    }
    this.open.add(row.id);
    return row;
  }

  /** Names and statuses of the templates not read yet; one the caller cannot read is null. */
  private async loadTemplates(rows: FailedRow[]): Promise<void> {
    const want = [...new Set(rows.map((r) => r.template).filter((t): t is string => !!t && !this.templates.has(t)))];
    if (!want.length) return;
    const got = await loadWithReferences(this.api, want);
    for (const id of want) this.templates.set(id, null);
    for (const o of got) {
      const r = templateRow(o);
      this.templates.set(r.id.toLowerCase(), { name: r.name, status: r.status });
    }
  }

  /** Open or close a row; opening reads its error text through the node `locate` finds. */
  async toggle(id: string): Promise<void> {
    if (this.open.has(id)) {
      this.open.delete(id);
      this.draw();
      return;
    }
    this.open.add(id);
    await this.loadDetail(id);
  }

  private async loadDetail(id: string): Promise<void> {
    const d: Detail = this.details.get(id) ?? { node: null, error: null, failure: null, loading: false, downloading: false };
    this.details.set(id, d);
    if (d.error != null || d.loading) { this.draw(); return; }
    d.loading = true;
    this.draw();
    const row = this.rows.get(id) ?? (this.pinned?.id === id ? this.pinned : undefined);
    try {
      d.node ??= await locate(this.api, RENDERINGS, id);
      if (!d.node) throw new Error(this.t("tpl-ui-no-node"));
      if (row?.kernel) {
        d.error = row.message ?? "";
        d.failure = null;
        d.loading = false;
        this.draw();
        return;
      }
      d.error = await (await this.api(`/v1/aspects/${R}/file?node=${encodeURIComponent(d.node)}&name=error.txt`)).text();
      d.failure = null;
    } catch (e) {
      d.failure = e;
    }
    d.loading = false;
    this.draw();
  }

  /** Download the data of a document through `api`. */
  async downloadData(id: string): Promise<void> {
    const d = this.details.get(id);
    if (!d || d.downloading) return;
    d.downloading = true;
    this.draw();
    try {
      d.node ??= await locate(this.api, RENDERINGS, id);
      if (!d.node) throw new Error(this.t("tpl-ui-no-node"));
      await download(this.api, `/v1/aspects/${R}/file?node=${encodeURIComponent(d.node)}&name=data.json`, `${id}.json`);
    } catch (e) {
      d.failure = e;
    }
    d.downloading = false;
    this.draw();
  }

  /** The selected documents in the order of the list. */
  chosen(): string[] {
    const all = [...(this.pinned ? [this.pinned.id] : []), ...this.order];
    return [...new Set(all)].filter((id) => this.selected.has(id));
  }

  /** `retry` or `discard` for the selection, 50 per call, one call after the other. */
  /** Whether the kernel holds the failure of the document: it is resolved in its failure list. */
  private byKernel(id: string): boolean {
    return !!(this.rows.get(id) ?? (this.pinned?.id === id ? this.pinned : undefined))?.kernel;
  }

  async act(op: "retry" | "discard"): Promise<void> {
    const ids = this.chosen();
    if (!ids.length || this.busy) return;
    this.busy = true;
    this.asking = false;
    this.marked = null;
    this.result = null;
    this.draw();
    const out: Outcome = emptyOutcome();
    let failed: unknown = null;
    // the kernel resolves the failures it holds; the module the documents it rejected or of 0.4
    const kernel = (id: string) => this.byKernel(id);
    const byKernel = ids.filter(kernel);
    if (byKernel.length) {
      const got = await resolveFailures(this.api, op, byKernel);
      out.retried.push(...got.retried);
      out.emptied.push(...got.emptied);
      out.refused.push(...got.refused);
      for (const id of byKernel) this.selected.delete(id);
    }
    for (const part of chunks(ids.filter((id) => !kernel(id)), PER_CALL)) {
      try {
        addAnswer(out, await operation(this.api, op, { documents: part }));
        for (const id of part) this.selected.delete(id);
      } catch (e) {
        failed = e;
        this.marked = namedDocument(e);
        break;
      }
    }
    const label = (id: string) => id.slice(0, 8);
    this.result = el("div", { class: "tpl-result" },
      failed ? errorView(failed) : null,
      failed ? el("p", { class: "tpl-status" }, this.t("tpl-ui-stopped", { count: this.selected.size })) : null,
      outcomeView(this.t, out, label));
    this.busy = false;
    if (out.retried.length || out.discarded.length || out.released.length || out.emptied.length) this.changed({ documents: ids });
    else this.draw();
  }

  private checkbox(ids: string[], label: string, focus: string): HTMLElement {
    const all = ids.length > 0 && ids.every((id) => this.selected.has(id));
    return el("input", {
      type: "checkbox", checked: all, "aria-label": label, "data-ids": ids.join(","), "data-focus": `select:${focus}`,
      onchange: (ev: Event) => {
        const on = !!(ev.target as HTMLInputElement | null)?.checked;
        for (const id of ids) {
          if (on) this.selected.add(id);
          else this.selected.delete(id);
        }
        this.draw();
      },
    });
  }

  private row(r: FailedRow): HTMLElement[] {
    const t = this.t;
    const out = [el("tr", { "data-id": r.id, class: r.id === this.marked ? "tpl-row tpl-marked" : "tpl-row" },
      el("td", {}, this.checkbox([r.id], t("tpl-ui-select-one"), `row:${r.id}`)),
      el("td", {}, localTime(r.requestedAt, this.lang)),
      el("td", {}, r.attempts),
      el("td", {}, r.errorId),
      el("td", { class: "tpl-id" }, r.id.slice(0, 8)),
      el("td", {}, el("button", { type: "button", class: "tpl-details", "data-focus": `details:${r.id}`, "aria-expanded": this.open.has(r.id) ? "true" : "false",
        onclick: () => void this.toggle(r.id) }, t("tpl-ui-details"))))];
    if (this.open.has(r.id)) out.push(el("tr", { class: "tpl-detail-row", "data-detail": r.id }, el("td", { colspan: "6" }, this.detail(r))));
    return out;
  }

  private detail(r: FailedRow): HTMLElement {
    const t = this.t;
    const d = this.details.get(r.id);
    const resolve = this.resolver(r);
    return el("div", { class: "tpl-detail" },
      d?.loading ? el("p", { class: "tpl-status", "aria-busy": "true" }, t("tpl-ui-loading")) : null,
      d?.error != null ? el("pre", { class: "tpl-error-text" }, d.error) : null,
      d?.failure ? errorView(d.failure) : null,
      el("button", { type: "button", class: "tpl-download", "aria-busy": d?.downloading ? "true" : "false", disabled: !!d?.downloading,
        onclick: () => void this.downloadData(r.id) }, t("tpl-ui-download-data")),
      d?.node ? el("p", { class: "tpl-address" }, t("tpl-ui-address"), " ",
        el("a", { href: pageHref("tpl", "renderings", { a: RENDERINGS, n: d.node }) }, r.id)) : null,
      resolve);
  }

  /** The row's `<tpl-resolve>`: the one made before, or a new one wired like the frame would. */
  private resolver(r: FailedRow): ResolveElement {
    let resolve = this.resolvers.get(r.id);
    if (!resolve) {
      resolve = document.createElement("tpl-resolve") as ResolveElement;
      resolve.setAttribute("document", r.id);
      resolve.setAttribute("state", r.state);
      if (r.kernel) resolve.setAttribute("kernel", "");
      Object.assign(resolve, { api: this.api, t: this.t, lang: this.lang, theme: this.theme, context: null });
      // drawn at once: its update runs only once it is in the page
      resolve.draw();
      this.resolvers.set(r.id, resolve);
    } else if (resolve.getAttribute("state") !== r.state) {
      resolve.setAttribute("state", r.state);
      resolve.draw();
    }
    return resolve;
  }

  private groups(): HTMLElement[] {
    const t = this.t;
    const byTemplate = new Map<string, FailedRow[]>();
    for (const id of this.order) {
      const r = this.rows.get(id);
      if (!r || r.id === this.pinned?.id) continue;
      const info = r.template ? this.templates.get(r.template) : null;
      const key = info ? (r.template as string) : "";
      (byTemplate.get(key) ?? byTemplate.set(key, []).get(key) ?? []).push(r);
    }
    const keys = [...byTemplate.keys()].sort((a, b) => {
      if (!a) return 1;
      if (!b) return -1;
      return (this.templates.get(a)?.name ?? "").localeCompare(this.templates.get(b)?.name ?? "");
    });
    return keys.map((key) => {
      const rows = byTemplate.get(key) ?? [];
      const info = key ? this.templates.get(key) ?? null : null;
      const head = info
        ? el("div", { class: "tpl-group-head" },
          this.checkbox(rows.map((r) => r.id), t("tpl-ui-select-group"), `group:${key}`),
          el("button", { type: "button", class: "tpl-link tpl-template-link", onclick: () => void goToNode(this.api, "tpl:templates", key) }, info.name || key),
          " ", stateView(t, "tpl:Template", "status", info.status),
          ` (${rows.length})`,
          info.status !== "active" ? el("p", { class: "tpl-hint" }, t("tpl-ui-template-not-active")) : null)
        : el("div", { class: "tpl-group-head" },
          this.checkbox(rows.map((r) => r.id), t("tpl-ui-select-group"), "group:"),
          el("span", { class: "tpl-unreadable" }, t("tpl-ui-template-unreadable")), ` (${rows.length})`);
      const byError = new Map<string, FailedRow[]>();
      for (const r of rows) (byError.get(r.errorId) ?? byError.set(r.errorId, []).get(r.errorId) ?? []).push(r);
      return el("section", { class: "tpl-group", "data-template": key },
        head,
        [...byError.entries()].map(([errorId, rs]) => el("div", { class: "tpl-error-group", "data-error": errorId },
          el("h4", {}, errorId || t("tpl-ui-no-error-id"), ` (${rs.length})`),
          el("table", { class: "tpl-rows" },
            el("thead", {}, el("tr", {}, el("th", {}, ""), el("th", {}, t("tpl-renderings--label-requested")),
              el("th", {}, t("tpl-renderings--label-attempts")), el("th", {}, t("tpl-renderings--label-error")),
              el("th", {}, t("tpl-ui-id")), el("th", {}, ""))),
            el("tbody", {}, rs.flatMap((r) => this.row(r)))))));
    });
  }

  draw(): void {
    const t = this.t;
    const n = this.chosen().length;
    const listed = [...(this.pinned ? [this.pinned.id] : []), ...this.order.filter((id) => id !== this.pinned?.id)];
    const actions = el("div", { class: "tpl-actions" },
      this.checkbox(listed, t("tpl-ui-select-all"), "all"), " ", t("tpl-ui-selected", { count: n }), " ",
      el("button", { type: "button", class: "tpl-retry-selected", "data-focus": "retry", disabled: this.busy || !n, onclick: () => { this.focusNext = "retry"; void this.act("retry"); } }, t("tpl-ui-retry")),
      el("button", { type: "button", class: "tpl-discard-selected", "data-focus": "discard", disabled: this.busy || !n,
        onclick: () => { if (!this.busy && this.chosen().length) { this.asking = true; this.focusNext = "ask:no"; this.draw(); } } }, t("tpl-ui-discard")),
      this.asking
        ? question(t, discardQuestion(t, this.chosen().filter((id) => this.byKernel(id)).length, n),
          () => { this.focusNext = "discard"; void this.act("discard"); },
          () => { this.asking = false; this.focusNext = "discard"; this.draw(); })
        : null,
      this.busy ? el("p", { class: "tpl-status", "aria-busy": "true" }, t("tpl-ui-sending")) : null,
      this.result);
    const pinned = this.pinned
      ? el("section", { class: "tpl-pinned" }, el("h4", {}, t("tpl-ui-pinned")),
        el("table", { class: "tpl-rows" }, el("tbody", {}, this.row(this.pinned))))
      : this.pinnedMissing ? el("p", { class: "tpl-status tpl-pinned-missing" }, t("tpl-ui-pinned-missing")) : null;
    const empty = !this.loading && !this.failure && !this.order.length && !this.pinned
      ? el("p", { class: "tpl-empty" }, t("tpl-ui-failed-empty")) : null;
    const more = !this.ended
      ? el("button", { type: "button", class: "tpl-more", "data-focus": "more", disabled: this.loading, onclick: () => void this.more() }, t("tpl-ui-load-more"))
      : null;
    const parts: Array<HTMLElement | null> = [
      actions,
      this.failure ? errorView(this.failure) : null,
      pinned,
      ...this.groups(),
      empty,
      this.loading ? el("p", { class: "tpl-status", "aria-busy": "true" }, t("tpl-ui-loading")) : null,
      more,
    ];
    // the focus wanted waits while an action runs and its button is locked; once the action is
    // done and the button stays locked (nothing selected any more), the focus goes to "select all"
    const want = !this.busy && !n && (this.focusNext === "discard" || this.focusNext === "retry")
      ? "select:all" : this.focusNext;
    if (redraw(this, parts, want) || !this.busy) this.focusNext = null;
  }
}
