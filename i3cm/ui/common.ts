// Helpers the components of the module share: calls with an idempotency key, error and result
// views, locating nodes, a question in the page and saving a file the browser downloaded.
import { ApiError, el, type Api } from "@i3cm/ui";

/** The module's texts: t(key, args). */
export type T = (key: string, args?: Record<string, unknown>) => string;

/** A fresh key for `Idempotency-Key`: one per call, never reused. */
export function newKey(): string {
  const c = globalThis.crypto;
  if (c && typeof c.randomUUID === "function") return c.randomUUID();
  return `${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

/** POST a JSON body with a new idempotency key; the answer as JSON. */
export async function postJson(api: Api, path: string, body: unknown): Promise<unknown> {
  const r = await api(path, {
    method: "POST",
    headers: { "Content-Type": "application/json", "Idempotency-Key": newKey() },
    body: JSON.stringify(body),
  });
  return r.json();
}

/** Call an operation of the module: `POST /v1/modules/tpl/ops/<op>`. */
export function operation(api: Api, op: string, params: unknown): Promise<unknown> {
  return postJson(api, `/v1/modules/tpl/ops/${op}`, params);
}

/** The text of a failure: `description` of an ApiError, else the message. */
export function describe(e: unknown): string {
  if (e instanceof ApiError) return e.description ?? e.error_id ?? e.message;
  if (e instanceof Error) return e.message;
  return String(e);
}

/** A failure as shown in a page: its description and, where given, its hint. */
export function errorView(e: unknown): HTMLElement {
  const hint = e instanceof ApiError && e.hint ? el("p", { class: "tpl-hint" }, e.hint) : null;
  return el("div", { class: "tpl-error", role: "alert" }, el("p", {}, describe(e)), hint);
}

/** The address of a node in an aspect, as the frame reads it; the node id goes in unchanged. */
export function nodeHref(aspect: string, node: string): string {
  return `#${new URLSearchParams({ a: aspect, n: node })}`;
}

/**
 * The node of an object in an aspect: the last entry of the chain `locate` answers, or null when
 * the object cannot be shown there. A failed call counts as null too; the caller then falls back.
 */
export async function locate(api: Api, aspect: string, id: string): Promise<string | null> {
  try {
    const r = await api(`/v1/aspects/${encodeURIComponent(aspect)}/locate`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ ids: [id] }),
    });
    const body = (await r.json()) as Record<string, unknown> | null;
    const chain = body?.[id] ?? body?.[id.toLowerCase()];
    if (!Array.isArray(chain) || !chain.length) return null;
    const last = chain[chain.length - 1] as { node?: unknown } | null;
    return typeof last?.node === "string" ? last.node : null;
  } catch {
    return null;
  }
}

/** Where a file the browser read through `api` goes: replaced in tests. */
export const saver = {
  save(blob: Blob, filename: string): void {
    const url = URL.createObjectURL(blob);
    const a = el("a", { href: url, download: filename });
    document.body.append(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  },
};

/** Read a file through `api` (the token goes along) and hand it to the browser to save. */
export async function download(api: Api, path: string, filename: string): Promise<void> {
  const r = await api(path);
  saver.save(await r.blob(), filename);
}

/**
 * A question in the page with "Yes" and "No" (no window.confirm). The buttons carry the focus
 * keys `<key>:yes` and `<key>:no`; a component puts the focus on "No" when it opens the question.
 */
export function question(t: T, text: string, yes: () => void, no: () => void, key = "ask"): HTMLElement {
  return el("div", { class: "tpl-question", role: "group" },
    el("span", {}, text),
    el("button", { type: "button", class: "tpl-yes", "data-focus": `${key}:yes`, onclick: yes }, t("tpl-ui-yes")),
    el("button", { type: "button", class: "tpl-no", "data-focus": `${key}:no`, onclick: no }, t("tpl-ui-no")));
}

/** The focus key (`data-focus`) of the element below root that has the focus, if any. */
export function focusKey(root: Element): string | null {
  let n = (globalThis.document as Document | undefined)?.activeElement as Element | null | undefined;
  const key = n?.getAttribute?.("data-focus") ?? null;
  while (n && n !== root) n = n.parentNode as Element | null;
  return n ? key : null;
}

/** The element below root with this focus key. */
export function findFocus(root: Element, key: string): HTMLElement | null {
  for (const c of Array.from(root.children ?? [])) {
    if (c.getAttribute?.("data-focus") === key) return c as HTMLElement;
    const below = findFocus(c, key);
    if (below) return below;
  }
  return null;
}

/**
 * Replace root's children and set the focus: on the control with the key `want`, else back on
 * the one that had it, as the redraw replaces every control. A disabled control takes no focus.
 * Answers whether the wish was met: the control `want` took the focus, or, without a wish, the
 * one that had it took it back.
 */
export function redraw(root: Element, parts: Array<Node | null>, want: string | null): boolean {
  const had = focusKey(root);
  root.replaceChildren(...parts.filter((x): x is Node => x != null));
  const usable = (key: string | null): HTMLElement | null => {
    const target = key ? findFocus(root, key) : null;
    return target && !target.hasAttribute("disabled") ? target : null;
  };
  const wanted = usable(want);
  if (wanted) {
    wanted.focus();
    return true;
  }
  const back = usable(had);
  back?.focus();
  return want == null && back != null;
}

/** Error ids of `refused` the module has a text for; any other id is shown as it is. */
export const REFUSED_TEXTS = [
  "tpl.no_data", "tpl.document_frozen", "tpl.content_present", "tpl.rendering_open", "tpl.not_found",
  "tpl.foreign_type", "tpl.template_inactive", "tpl.no_content", "tpl.bad_template", "tpl.bad_data_rule",
  "tpl.operation_not_allowed", "tpl.bad_asset", "tpl.too_many_assets", "tpl.template_changed",
  "tpl.wrong_type", "tpl.no_target_rights", "tpl.kernel_resolves", "tpl.not_retryable", "tpl.no_current",
  "tpl.referenced", "tpl.blockers_failed", "blockers.unavailable", "lock.held", "object.frozen",
  "object.not_found", "room.not_empty", "tpl.copy_incomplete",
];

/** The text of an error id in `refused`. */
export function refusedText(t: T, errorId: string): string {
  if (!REFUSED_TEXTS.includes(errorId)) return errorId;
  const key = `tpl-refused-${errorId.replace(/\./g, "-")}`;
  const s = t(key);
  return s && s !== key ? s : errorId;
}

/** One refusal of `retry` or `discard`. */
export interface Refusal { document?: string; errorId?: string }
/** What `retry` and `discard` answered, added up over calls. */
/** `emptied`: discarded in the kernel's failure list; the document stays without its rendering. */
export interface Outcome { retried: string[]; discarded: string[]; released: string[]; emptied: string[]; refused: Refusal[] }

export function emptyOutcome(): Outcome {
  return { retried: [], discarded: [], released: [], emptied: [], refused: [] };
}

const ids = (v: unknown): string[] => (Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []);

/** Add an answer of `retry` or `discard` to an outcome. */
export function addAnswer(out: Outcome, answer: unknown): Outcome {
  const a = (answer ?? {}) as Record<string, unknown>;
  out.retried.push(...ids(a.retried));
  out.discarded.push(...ids(a.discarded));
  out.released.push(...ids(a.released));
  if (Array.isArray(a.refused)) for (const r of a.refused) out.refused.push((r ?? {}) as Refusal);
  return out;
}

/** The outcome as shown below the buttons: numbers per field, refusals with their texts. */
export function outcomeView(t: T, out: Outcome, label: (id: string) => string = (id) => id.slice(0, 8)): HTMLElement {
  const lines: Array<HTMLElement> = [];
  if (out.retried.length) lines.push(el("p", { class: "tpl-done" }, t("tpl-ui-retried", { count: out.retried.length })));
  if (out.discarded.length) lines.push(el("p", { class: "tpl-done" }, t("tpl-ui-discarded", { count: out.discarded.length })));
  if (out.released.length) lines.push(el("p", { class: "tpl-released" }, t("tpl-ui-released", { count: out.released.length })));
  if (out.emptied.length) lines.push(el("p", { class: "tpl-done" }, t("tpl-ui-emptied", { count: out.emptied.length })));
  if (out.refused.length) {
    lines.push(el("p", { class: "tpl-refused" }, t("tpl-ui-refused", { count: out.refused.length })));
    lines.push(el("ul", { class: "tpl-refused-list" }, out.refused.map((r) =>
      el("li", {}, r.document ? `${label(r.document)}: ` : "", refusedText(t, r.errorId ?? "")))));
  }
  if (!lines.length) lines.push(el("p", {}, t("tpl-ui-nothing-done")));
  return el("div", { class: "tpl-outcome", role: "status" }, lines);
}

/**
 * Retry or discard documents whose failure the kernel holds (`tpl:RenderingFailure`), one call
 * per document, through the kernel's failure list. It needs `delete` on the failure type at the
 * root room; a refusal of the kernel stands in `refused` with its error id. A discarded document
 * stays without its rendering (`emptied`); an empty one has a task for whoever may delete it.
 */
export async function resolveFailures(api: Api, op: "retry" | "discard", ids: string[]): Promise<Outcome> {
  const out = emptyOutcome();
  for (const id of ids) {
    try {
      await api(`/v1/failures/${encodeURIComponent(id)}/tpl%3ARendering/${op}`, { method: "POST" });
      (op === "retry" ? out.retried : out.emptied).push(id);
    } catch (e) {
      out.refused.push({ document: id, errorId: (e as { error_id?: string | null })?.error_id ?? "" });
    }
  }
  return out;
}

/**
 * The question before a discard of `count` documents, `kernel` of them through the kernel's
 * failure list: those are not deleted (they stay without their rendering), the others are.
 */
export function discardQuestion(t: T, kernel: number, count: number): string {
  const parts: string[] = [];
  if (kernel) parts.push(t("tpl-ui-discard-kernel-question", { count: kernel }));
  if (count - kernel > 0) parts.push(t("tpl-ui-discard-question", { count: count - kernel }));
  return parts.join(" ");
}

/** Split a list into pieces of at most `size`. */
export function chunks<X>(xs: X[], size: number): X[][] {
  const out: X[][] = [];
  for (let i = 0; i < xs.length; i += size) out.push(xs.slice(i, i + size));
  return out;
}
