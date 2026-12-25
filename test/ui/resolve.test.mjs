// <tpl-resolve> in the node of a document.
import { test } from "node:test";
import assert from "node:assert/strict";
import { byClass, click, fakeApi, mount, textOf, uid } from "./helpers.mjs";

const ctx = (state) => ({ id: uid(1), aspect: "tpl:renderings", type: "tpl:Rendering", node: { node: "n:1" }, attrs: { state } });

test("open offers only Discard, failed both", async () => {
  const api = fakeApi(() => undefined);
  const open = await mount("tpl-resolve", { api, context: ctx("open") });
  assert.equal(byClass(open, "tpl-retry").length, 0);
  assert.equal(byClass(open, "tpl-discard").length, 1);
  const failed = await mount("tpl-resolve", { api, context: ctx("failed") });
  assert.equal(byClass(failed, "tpl-retry").length, 1);
  assert.equal(byClass(failed, "tpl-discard").length, 1);
  assert.equal(api.calls.length, 0);
});

test("a refusal in the answer is shown as a refusal, not as a success", async () => {
  const api = fakeApi((req) => req.path === "/v1/modules/tpl/ops/retry"
    ? { body: { retried: [], refused: [{ document: uid(1), errorId: "tpl.no_data" }] } } : undefined);
  const e = await mount("tpl-resolve", { api, context: ctx("failed") });
  let changed = 0;
  e.addEventListener("i3cm-changed", () => changed++);
  await click(byClass(e, "tpl-retry")[0]);
  assert.deepEqual(api.calls.map((c) => [c.path, c.body]), [["/v1/modules/tpl/ops/retry", { document: uid(1) }]]);
  assert.match(textOf(e), /1 document\(s\) refused/);
  assert.match(textOf(e), /Without data: cannot be retried/);
  assert.doesNotMatch(textOf(e), /document\(s\) retried/);
  assert.equal(changed, 0);
});

test("discard asks first, then calls discard for the document", async () => {
  const api = fakeApi((req) => req.path === "/v1/modules/tpl/ops/discard" ? { body: { discarded: [uid(1)], released: [], refused: [] } } : undefined);
  const e = await mount("tpl-resolve", { api, context: ctx("open") });
  let changed = 0;
  e.addEventListener("i3cm-changed", () => changed++);
  await click(byClass(e, "tpl-discard")[0]);
  assert.equal(api.calls.length, 0);
  assert.match(textOf(e), /Delete 1 document\(s\)\?/);
  await click(byClass(e, "tpl-yes")[0]);
  assert.deepEqual(api.calls.map((c) => c.body), [{ document: uid(1) }]);
  assert.match(textOf(e), /1 document\(s\) deleted/);
  assert.equal(changed, 1);
});

test("a discard in the kernel's failure list asks its own question and says the documents stay", async () => {
  const api = fakeApi((req) => req.method === "POST" && req.path.startsWith("/v1/failures/") ? { body: { resolution: "discarded" } } : undefined);
  const e = await mount("tpl-resolve", { api, attrs: { document: uid(1), state: "failed", kernel: "" } });
  let changed = 0;
  e.addEventListener("i3cm-changed", () => changed++);
  await click(byClass(e, "tpl-discard")[0]);
  assert.match(textOf(e), /Discard 1 document\(s\) in the failure list\? They are not deleted/);
  assert.doesNotMatch(textOf(e), /Delete 1 document/);
  await click(byClass(e, "tpl-yes")[0]);
  assert.deepEqual(api.calls.map((c) => c.path), [`/v1/failures/${uid(1)}/tpl%3ARendering/discard`]);
  assert.match(textOf(e), /1 document\(s\) discarded in the failure list: they stay without their rendering/);
  assert.doesNotMatch(textOf(e), /document\(s\) deleted/);
  assert.equal(changed, 1);
});

test("in a row of the list, the document comes from the attributes", async () => {
  const api = fakeApi(() => undefined);
  const e = await mount("tpl-resolve", { api, attrs: { document: uid(7), state: "failed" } });
  assert.equal(byClass(e, "tpl-retry").length, 1);
});

test("the question takes the focus on No; closed, the focus is back on Discard", async () => {
  const api = fakeApi((req) => req.path === "/v1/modules/tpl/ops/discard"
    ? { body: { discarded: [], released: [], refused: [{ document: uid(1), errorId: "tpl.document_frozen" }] } } : undefined);
  const e = await mount("tpl-resolve", { api, context: ctx("failed") });
  await click(byClass(e, "tpl-discard")[0]);
  assert.equal(document.activeElement, byClass(e, "tpl-no")[0]);
  await click(byClass(e, "tpl-no")[0]);
  assert.equal(document.activeElement, byClass(e, "tpl-discard")[0]);
  await click(byClass(e, "tpl-discard")[0]);
  await click(byClass(e, "tpl-yes")[0]);
  assert.equal(api.calls.length, 1);
  assert.equal(document.activeElement, byClass(e, "tpl-discard")[0], "after the answer too");
});
