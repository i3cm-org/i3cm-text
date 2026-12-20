import { I3cmElement, el } from "@i3cm/ui";
import { errorView, operation } from "./common.ts";

/** Calls of `runState` in one go (500 documents each). */
export const MAX_CALLS = 10;

/** Counts of a run, added up over the pages of `runState`. */
export interface Progress { total: number; open: number; failed: number; done: number; released: number; gone: number | null; next: unknown }

const num = (v: unknown): number => (typeof v === "number" && Number.isFinite(v) ? v : 0);

/**
 * `<tpl-run-progress>`, in the node of a run: counts its documents with `runState` when asked,
 * page by page, at most ten calls in one go; then it offers to count on.
 */
export class RunProgressElement extends I3cmElement {
  progress: Progress | null = null;
  busy = false;
  error: unknown = null;

  override update(): void {
    if (!this.api) return;
    this.draw();
  }

  /** Count from the start, or on from where the last count stopped. */
  async count(more = false): Promise<void> {
    const run = this.context?.id;
    if (!run || this.busy) return;
    this.busy = true;
    this.error = null;
    this.draw();
    const p: Progress = more && this.progress
      ? { ...this.progress }
      : { total: 0, open: 0, failed: 0, done: 0, released: 0, gone: null, next: null };
    try {
      for (let i = 0; i < MAX_CALLS; i++) {
        const params: Record<string, unknown> = { run };
        if (p.next != null) params.after = p.next;
        const a = ((await operation(this.api, "runState", params)) ?? {}) as Record<string, unknown>;
        p.total = num(a.total);
        p.open += num(a.open);
        p.failed += num(a.failed);
        p.done += num(a.done);
        p.released += num(a.released);
        p.next = a.next ?? null;
        if (p.next == null) {
          p.gone = num(a.gone);
          break;
        }
      }
      this.progress = p;
    } catch (e) {
      this.error = e;
    } finally {
      this.busy = false;
      this.draw();
    }
  }

  draw(): void {
    const t = this.t;
    const p = this.progress;
    const counts = p
      ? el("dl", { class: "tpl-progress" },
        el("dt", {}, t("tpl-ui-run-total")), el("dd", {}, String(p.total)),
        el("dt", {}, t("tpl-ui-run-open")), el("dd", {}, String(p.open)),
        el("dt", {}, t("tpl-ui-run-failed")), el("dd", {}, String(p.failed)),
        el("dt", {}, t("tpl-ui-run-done")), el("dd", {}, String(p.done)),
        el("dt", {}, t("tpl-ui-run-released")), el("dd", {}, String(p.released)),
        p.gone != null ? el("dt", {}, t("tpl-ui-run-gone")) : null, p.gone != null ? el("dd", {}, String(p.gone)) : null)
      : null;
    const incomplete = p && p.next != null
      ? el("p", { class: "tpl-status tpl-incomplete" }, t("tpl-ui-run-incomplete"), " ",
        el("button", { type: "button", class: "tpl-more", disabled: this.busy, onclick: () => void this.count(true) }, t("tpl-ui-run-count-on")))
      : null;
    this.replaceChildren(el("div", { class: "tpl-run" },
      el("button", { type: "button", class: "tpl-count", disabled: this.busy, onclick: () => void this.count(false) }, t("tpl-ui-run-count")),
      this.busy ? el("p", { class: "tpl-status", "aria-busy": "true" }, t("tpl-ui-loading")) : null,
      counts, incomplete,
      this.error ? errorView(this.error) : null));
  }
}
