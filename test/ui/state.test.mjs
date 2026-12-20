// T17: the signal classes in one place and <tpl-state>.
import { test } from "node:test";
import assert from "node:assert/strict";
import { byTag, mount, textOf, fakeApi } from "./helpers.mjs";

const { signalOf } = await import("../../i3cm/ui/signals.ts");

test("T17: signalOf names a class only where the state is not the calm normal case", () => {
  assert.equal(signalOf("tpl:Rendering", "state", "failed"), "error");
  assert.equal(signalOf("tpl:Rendering", "state", "open"), null);
  assert.equal(signalOf("tpl:Template", "status", "draft"), "draft");
  assert.equal(signalOf("tpl:Template", "status", "active"), null);
  assert.equal(signalOf("tpl:Template", "status", "retired"), "neutral");
  assert.equal(signalOf("tpl:Template", "status", "unknown"), null);
  assert.equal(signalOf("tpl:Run", "state", "failed"), null);
  assert.equal(signalOf(null, "state", "failed"), null);
});

test("T17: <tpl-state> writes <base-signal key> only with a class", async () => {
  const api = fakeApi(() => undefined);
  const failed = await mount("tpl-state", { api, attrs: { attr: "state" }, context: { id: "x", aspect: "tpl:renderings", type: "tpl:Rendering", node: null, attrs: { state: "failed" } } });
  const sig = byTag(failed, "base-signal");
  assert.equal(sig.length, 1);
  assert.equal(sig[0].getAttribute("key"), "error");
  assert.equal(textOf(failed), "Failed");
  const open = await mount("tpl-state", { api, attrs: { attr: "state" }, context: { id: "x", aspect: "tpl:renderings", type: "tpl:Rendering", node: null, attrs: { state: "open" } } });
  assert.equal(byTag(open, "base-signal").length, 0);
  assert.equal(textOf(open), "Waiting");
  const draft = await mount("tpl-state", { api, attrs: { attr: "status" }, context: { id: "x", aspect: "tpl:templates", type: "tpl:Template", node: null, attrs: { status: "draft" } } });
  assert.equal(byTag(draft, "base-signal")[0].getAttribute("key"), "draft");
  assert.equal(api.calls.length, 0, "no call");
});
