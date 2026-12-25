import { I3cmElement, el, fetchAll, loadBatches, objectHref } from "@i3cm/ui";
import { errorView, locate, nodeHref } from "./common.ts";
import { stateView } from "./state.ts";

/** A series as the list shows it. `status` is derived: `retired` (carries `tpl:Retired`),
 *  `active` (names an edition in force), else `draft`; a template of 0.4 not brought over yet
 *  keeps its stored status. Engine and output come from the edition in force. */
export interface TemplateRow {
  id: string; name: string; kind: string; engine: string; output: string; status: string; forType: string;
  /** The edition in force and its number, if any. */
  current: string | null; number: string;
}

/** The order of the status groups; `retired` starts folded. */
export const STATUS_ORDER = ["draft", "active", "retired"];

type Part = { type?: string; attributes?: Record<string, unknown> };
const text = (v: unknown): string => (v == null ? "" : String(v));

/** The row of a series from an object of a batch read (with references where it has them). */
export function templateRow(o: { id?: unknown; parts?: unknown; references?: unknown }): TemplateRow {
  const parts = Array.isArray(o.parts) ? (o.parts as Part[]) : [];
  const a = parts.find((p) => p.type === "tpl:Template")?.attributes ?? {};
  const refs = (o.references ?? {}) as Record<string, unknown>;
  const current = Array.isArray(refs.current) && typeof refs.current[0] === "string" ? refs.current[0].toLowerCase() : null;
  const retired = parts.some((p) => p.type === "tpl:Retired");
  const status = retired ? "retired" : current ? "active" : text(a.status) || "draft";
  return {
    id: text(o.id), name: text(a.name), kind: text(a.kind), engine: text(a.engine),
    output: text(a.output), status, forType: text(a.forType), current, number: "",
  };
}

/** Series with their references, in batches of 50 (the kernel's limit with references). */
async function loadSeries(api: Parameters<typeof locate>[0], ids: string[]): Promise<Array<{ id?: unknown; parts?: unknown; references?: unknown }>> {
  const out: Array<{ id?: unknown; parts?: unknown; references?: unknown }> = [];
  for (let i = 0; i < ids.length; i += 50) {
    const r = await api("/v1/objects/batch", {
      method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ ids: ids.slice(i, i + 50), references: true }),
    });
    const body = (await r.json()) as { objects?: Array<{ id?: unknown; parts?: unknown; references?: unknown }> };
    out.push(...(body.objects ?? []));
  }
  return out;
}

/** Go to the node of an object in an aspect, found with `locate`; else to the object itself. */
export async function goToNode(api: Parameters<typeof locate>[0], aspect: string, id: string): Promise<string> {
  const node = await locate(api, aspect, id);
  const href = node ? nodeHref(aspect, node) : objectHref(id);
  location.hash = href;
  return href;
}

/**
 * `<tpl-template-list>`: every series of the tenant the caller reads, grouped by status (draft:
 * no edition in force yet; active; retired), with the number of the edition in force and a
 * filter over the name. A row opens the template's node in the aspect `tpl:templates`; the node is
 * located only when the row is clicked.
 */
export class TemplateListElement extends I3cmElement {
  rows: TemplateRow[] = [];
  truncated = false;
  filter = "";
  /** Groups the reader opened or closed, per status; a redraw keeps that. */
  folded = new Map<string, boolean>();
  private loaded = false;
  private seq = 0;
  private body: HTMLElement | null = null;

  override update(): void {
    if (!this.api) return;
    if (!this.loaded) {
      this.loaded = true;
      this.addEventListener("i3cm-changed", () => void this.refresh());
      void this.refresh();
    }
  }

  /** Read the templates again and draw them. */
  async refresh(): Promise<void> {
    const mine = ++this.seq;
    this.replaceChildren(el("p", { class: "tpl-status", "aria-busy": "true" }, this.t("tpl-ui-loading")));
    try {
      const { items, truncated } = await fetchAll<{ id: string }>(this.api, "/v1/types/tpl%3ATemplate/objects");
      const objects = await loadSeries(this.api, items.map((i) => i.id));
      const rows = objects.map(templateRow);
      // engine, output and number from the editions in force
      const current = rows.map((r) => r.current).filter((c): c is string => !!c);
      const editions = current.length ? await loadBatches<{ id?: unknown; parts?: unknown }>(this.api, current) : [];
      const byId = new Map(editions.map((e) => [text(e.id).toLowerCase(), (Array.isArray(e.parts) ? (e.parts as Part[]) : []).find((p) => p.type === "tpl:Edition")?.attributes ?? {}]));
      for (const r of rows) {
        const e = r.current ? byId.get(r.current) : undefined;
        if (e) { r.engine = text(e.engine); r.output = text(e.output); r.number = text(e.number); }
      }
      if (mine !== this.seq) return;
      this.rows = rows;
      this.truncated = truncated;
      this.draw();
    } catch (e) {
      if (mine !== this.seq) return;
      this.replaceChildren(errorView(e));
    }
  }

  private draw(): void {
    const input = el("input", {
      type: "search", class: "tpl-filter", placeholder: this.t("tpl-ui-filter-name"), "aria-label": this.t("tpl-ui-filter-name"),
      value: this.filter,
      oninput: (ev: Event) => { this.filter = String((ev.target as HTMLInputElement | null)?.value ?? ""); this.drawBody(); },
    });
    const note = this.truncated ? el("p", { class: "tpl-status" }, this.t("tpl-ui-templates-truncated")) : null;
    this.body = el("div", { class: "tpl-groups" });
    this.replaceChildren(...(note ? [input, note, this.body] : [input, this.body]));
    this.drawBody();
  }

  private drawBody(): void {
    if (!this.body) return;
    if (!this.rows.length) {
      this.body.replaceChildren(el("p", { class: "tpl-empty" }, this.t("tpl-ui-templates-empty")));
      return;
    }
    const f = this.filter.trim().toLowerCase();
    const shown = this.rows.filter((r) => !f || r.name.toLowerCase().includes(f));
    const statuses = [...STATUS_ORDER, ...new Set(shown.map((r) => r.status).filter((s) => !STATUS_ORDER.includes(s)))];
    const groups = statuses.map((s) => ({ status: s, rows: shown.filter((r) => r.status === s).sort((a, b) => a.name.localeCompare(b.name)) }))
      .filter((g) => g.rows.length);
    if (!groups.length) {
      this.body.replaceChildren(el("p", { class: "tpl-empty" }, this.t("tpl-ui-filter-none")));
      return;
    }
    this.body.replaceChildren(...groups.map((g) => el("details", {
      class: "tpl-group", "data-status": g.status, open: this.folded.get(g.status) ?? g.status !== "retired",
      ontoggle: (ev: Event) => { this.folded.set(g.status, !!(ev.target as HTMLDetailsElement | null)?.open); },
    },
      el("summary", {}, stateView(this.t, "tpl:Template", "status", g.status), ` (${g.rows.length})`),
      el("table", { class: "tpl-rows" },
        el("thead", {}, el("tr", {},
          el("th", {}, this.t("tpl-templates--label-name")), el("th", {}, this.t("tpl-templates--label-kind")),
          el("th", {}, this.t("tpl-ui-engine-output")), el("th", {}, this.t("tpl-templates--label-forType")))),
        el("tbody", {}, g.rows.map((r) => this.row(r)))))));
  }

  private row(r: TemplateRow): HTMLElement {
    return el("tr", { "data-id": r.id },
      el("td", {}, el("button", { type: "button", class: "tpl-link", onclick: () => void goToNode(this.api, "tpl:templates", r.id) }, r.name || r.id)),
      el("td", {}, r.kind),
      el("td", {}, r.engine || r.output ? `${r.engine} → ${r.output}` : "", r.number ? ` (${r.number})` : ""),
      el("td", {}, r.forType));
  }
}
