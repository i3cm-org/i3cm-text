import { I3cmElement, el } from "@i3cm/ui";
import { signalOf } from "./signals.ts";
import type { T } from "./common.ts";

/** The text of a state value: the module's text for it, else the value. */
export function stateText(t: T, type: string, attr: string, value: string): string {
  const key = `tpl-ui-${type.replace(/^tpl:/, "").toLowerCase()}-${attr}-${value}`;
  const s = t(key);
  return s && s !== key ? s : value;
}

/** A state value with its signal: `<base-signal key="<class>">` where it has one, else plain text. */
export function stateView(t: T, type: string, attr: string, value: string): HTMLElement {
  const text = stateText(t, type, attr, value);
  const cls = signalOf(type, attr, value);
  return cls ? el("base-signal", { key: cls }, text) : el("span", {}, text);
}

/**
 * `<tpl-state attr="…">`: the value of an attribute of the node it stands in (`attr` is the key
 * of the aspect, `state` or `status`) with its signal.
 */
export class StateElement extends I3cmElement {
  override update(): void {
    const attr = this.getAttribute("attr") ?? "";
    const type = this.context?.type ?? "";
    const value = this.context?.attrs?.[attr];
    if (typeof value !== "string" || !type) {
      this.replaceChildren();
      return;
    }
    this.replaceChildren(stateView(this.t, type, attr, value));
  }
}
