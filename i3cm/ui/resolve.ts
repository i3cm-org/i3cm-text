import { I3cmElement, el } from "@i3cm/ui";
import { addAnswer, discardQuestion, emptyOutcome, errorView, operation, outcomeView, question, redraw, resolveFailures } from "./common.ts";

/**
 * `<tpl-resolve>`: ends one failed or waiting document. "Retry" only for `failed`, "Discard"
 * for `open` and `failed`, after a question. The document is the node's object, or the attribute
 * `document` (with `state`) in a row of the steward's list. A document whose failure the kernel
 * holds (attribute `kernel`) is resolved through the kernel's failure list. A refusal in the
 * answer is shown as a refusal, not as a success.
 */
export class ResolveElement extends I3cmElement {
  busy = false;
  asking = false;
  /** Where the focus goes with the next redraw: "No" of a question just opened, or its trigger. */
  focusNext: string | null = null;
  result: HTMLElement | null = null;

  /** The document and its state. */
  target(): { id: string | null; state: string } {
    const id = this.getAttribute("document") ?? this.context?.id ?? null;
    const state = this.getAttribute("state") ?? String(this.context?.attrs?.state ?? "");
    return { id, state };
  }

  override update(): void {
    if (!this.api) return;
    this.draw();
  }

  /** Call `retry` or `discard` for the document and show the outcome. */
  async run(op: "retry" | "discard"): Promise<void> {
    const { id } = this.target();
    if (!id || this.busy) return;
    this.busy = true;
    this.asking = false;
    this.result = null;
    this.draw();
    try {
      const out = this.getAttribute("kernel") !== null
        ? await resolveFailures(this.api, op, [id])
        : addAnswer(emptyOutcome(), await operation(this.api, op, { document: id }));
      this.result = outcomeView(this.t, out);
      if (out.retried.length || out.discarded.length || out.released.length || out.emptied.length) this.changed({ documents: [id] });
    } catch (e) {
      this.result = errorView(e);
    } finally {
      this.busy = false;
      this.draw();
    }
  }

  draw(): void {
    const { id, state } = this.target();
    if (!id || (state !== "open" && state !== "failed")) {
      this.replaceChildren(...(this.result ? [this.result] : []));
      // the buttons are gone: a focus wished for them goes to the result
      if (this.focusNext && this.result && !this.busy) {
        this.result.setAttribute("tabindex", "-1");
        this.result.focus();
      }
      if (!this.busy) this.focusNext = null;
      return;
    }
    const retry = state === "failed"
      ? el("button", { type: "button", class: "tpl-retry", "data-focus": `retry:${id}`, disabled: this.busy, onclick: () => { this.focusNext = `retry:${id}`; void this.run("retry"); } }, this.t("tpl-ui-retry"))
      : null;
    const discard = el("button", { type: "button", class: "tpl-discard", "data-focus": `discard:${id}`, disabled: this.busy,
      onclick: () => { if (!this.busy) { this.asking = true; this.focusNext = `ask:${id}:no`; this.draw(); } } }, this.t("tpl-ui-discard"));
    const ask = this.asking
      ? question(this.t, discardQuestion(this.t, this.getAttribute("kernel") !== null ? 1 : 0, 1),
        () => { this.focusNext = `discard:${id}`; void this.run("discard"); },
        () => { this.asking = false; this.focusNext = `discard:${id}`; this.draw(); }, `ask:${id}`)
      : null;
    const busy = this.busy ? el("p", { class: "tpl-status", "aria-busy": "true" }, this.t("tpl-ui-sending")) : null;
    if (redraw(this, [el("div", { class: "tpl-resolve" }, retry, discard, ask, busy, this.result)], this.focusNext) || !this.busy) this.focusNext = null;
  }
}
