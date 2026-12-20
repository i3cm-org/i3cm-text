// The signal classes of the module's states, in one place. A state that is the calm normal case
// carries none; the module names a class, never a colour.

/** Signal class per type, attribute and value. */
const SIGNALS: Record<string, Record<string, Record<string, string>>> = {
  "tpl:Rendering": { state: { failed: "error" } },
  "tpl:Template": { status: { draft: "draft", retired: "neutral" } },
};

/** The signal class of a value, or null for the calm normal case and anything unknown. */
export function signalOf(type: string | null | undefined, attr: string, value: unknown): string | null {
  if (!type || typeof value !== "string") return null;
  return SIGNALS[type]?.[attr]?.[value] ?? null;
}
