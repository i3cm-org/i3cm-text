import { ApiError, I3cmElement, el } from "@i3cm/ui";
import { errorView, postJson } from "./common.ts";

/** The form of an operation: `ns:name`. */
export const OPERATION = /^[A-Za-z][A-Za-z0-9_-]*:[A-Za-z][A-Za-z0-9_]*$/;

/**
 * Whether a line names a data operation the module will call: `ns:name` of another module, the
 * name ending in `Data` (`sales:invoiceData`); the same rule the module applies to a data rule.
 */
export function isDataOperation(line: string): boolean {
  if (!OPERATION.test(line)) return false;
  const i = line.indexOf(":");
  const ns = line.slice(0, i), name = line.slice(i + 1);
  return ns !== "tpl" && name.endsWith("Data") && name.length > 4;
}

/** The lines of the field: trimmed, empty ones and duplicates dropped; the lines that are no data operation. */
export function parseOperations(text: string): { operations: string[]; invalid: string[] } {
  const operations: string[] = [];
  const invalid: string[] = [];
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (!line) continue;
    if (!isDataOperation(line)) { if (!invalid.includes(line)) invalid.push(line); continue; }
    if (!operations.includes(line)) operations.push(line);
  }
  return { operations, invalid };
}

/** The configuration as read: id, version and the operations; null when there is none. */
export interface ConfigState { id: string; version: number | null; operations: string[] }

type Obj = { id?: unknown; _version?: unknown; parts?: Array<{ type?: string; attributes?: Record<string, unknown> }> };

function configOf(o: Obj): ConfigState {
  const ops = o.parts?.find((p) => p.type === "tpl:Config")?.attributes?.dataOperations;
  return {
    id: String(o.id ?? ""),
    version: typeof o._version === "number" ? o._version : null,
    operations: Array.isArray(ops) ? ops.filter((x): x is string => typeof x === "string") : [],
  };
}

/**
 * `<tpl-config>`, the transitional settings page: the data operations templates may call
 * (`dataOperations` of `tpl:Config`). It reads the configuration, creates it in the room `tpl`
 * where there is none, and writes against the version read; a conflict shows the state found and
 * keeps the input.
 */
export class ConfigElement extends I3cmElement {
  config: ConfigState | null = null;
  draft = "";
  loaded = false;
  busy = false;
  message: HTMLElement | null = null;
  private started = false;

  override update(): void {
    if (!this.api) return;
    if (!this.started) {
      this.started = true;
      void this.load(true);
    }
  }

  /** Read the configuration; `reset` puts its operations into the field. */
  async load(reset: boolean): Promise<boolean> {
    try {
      const o = (await (await this.api("/v1/modules/tpl/config")).json()) as Obj;
      this.config = configOf(o);
    } catch (e) {
      if (e instanceof ApiError && e.status === 404 && e.error_id === "object.not_found") this.config = null;
      else {
        this.message = errorView(e);
        this.loaded = true;
        this.draw();
        return false;
      }
    }
    if (reset) this.draft = (this.config?.operations ?? []).join("\n");
    this.loaded = true;
    this.draw();
    return true;
  }

  /** Check the field and write it. */
  async save(): Promise<void> {
    if (this.busy) return;
    const { operations, invalid } = parseOperations(this.draft);
    if (invalid.length) {
      this.message = el("p", { class: "tpl-error", role: "alert" }, this.t("tpl-ui-config-invalid", { lines: invalid.join(", ") }));
      this.draw();
      return;
    }
    this.busy = true;
    this.message = null;
    this.draw();
    try {
      const values = { "tpl:Config": { dataOperations: operations } };
      if (this.config) {
        const order: Record<string, unknown> = { ops: [{ op: "update", id: this.config.id, types: values }] };
        if (this.config.version != null) order.expectVersions = { [this.config.id]: this.config.version };
        await postJson(this.api, "/v1/orders", order);
      } else {
        const rooms = (await (await this.api("/v1/rooms")).json()) as Record<string, unknown>;
        const room = rooms?.tpl;
        if (typeof room !== "string") throw new ApiError(404, { error_id: "tpl.no_module_room", description: this.t("tpl-ui-config-no-room") });
        await postJson(this.api, "/v1/orders", { ops: [{ op: "create", ref: "config", room, types: values }] });
      }
      this.busy = false;
      this.changed();
      // a failed read after the save leaves its error standing
      if (await this.load(true)) this.message = el("p", { class: "tpl-done", role: "status" }, this.t("tpl-ui-saved"));
    } catch (e) {
      this.busy = false;
      if (e instanceof ApiError && (e.error_id === "version.changed" || e.error_id === "config.exists")) {
        // the state found is shown only when it could be read; else the read's error stays
        if (await this.load(false)) {
          const found = this.config?.operations;
          this.message = el("div", { class: "tpl-conflict", role: "alert" },
            el("p", {}, this.t("tpl-ui-config-conflict")),
            el("pre", {}, !found ? this.t("tpl-ui-config-none") : found.length ? found.join("\n") : this.t("tpl-ui-config-found-empty")));
        }
      } else {
        this.message = errorView(e);
      }
    }
    this.draw();
  }

  draw(): void {
    const t = this.t;
    if (!this.loaded) {
      this.replaceChildren(el("p", { class: "tpl-status", "aria-busy": "true" }, t("tpl-ui-loading")));
      return;
    }
    this.replaceChildren(el("div", { class: "tpl-config" },
      el("p", { class: "tpl-warning" }, t("tpl-ui-config-warning")),
      this.config ? null : el("p", { class: "tpl-status" }, t("tpl-ui-config-none")),
      el("label", { class: "tpl-field" }, t("tpl-ui-config-operations"),
        el("textarea", { rows: "8", class: "tpl-operations", disabled: this.busy,
          oninput: (ev: Event) => { this.draft = String((ev.target as HTMLTextAreaElement | null)?.value ?? ""); } }, this.draft)),
      el("p", { class: "tpl-hint" }, t("tpl-ui-config-hint")),
      el("button", { type: "button", class: "tpl-save", disabled: this.busy, onclick: () => void this.save() }, t("tpl-ui-save")),
      this.busy ? el("p", { class: "tpl-status", "aria-busy": "true" }, t("tpl-ui-sending")) : null,
      this.message));
  }
}
