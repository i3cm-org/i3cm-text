// <tpl-run-progress> in the node of a run.
import { test } from "node:test";
import assert from "node:assert/strict";
import { byClass, click, fakeApi, mount, textOf, uid } from "./helpers.mjs";

const ctx = { id: uid(1), aspect: "tpl:runs", type: "tpl:Run", node: { node: "o:1" }, attrs: {} };

test("no call before the button; pages are added up over next (a string, as the operation answers)", async () => {
  const answers = [
    { total: 1200, open: 10, failed: 2, done: 480, released: 1, next: "500" },
    { total: 1200, open: 0, failed: 1, done: 499, released: 0, next: "1000" },
    { total: 1200, open: 3, failed: 0, done: 190, released: 0, gone: 7, next: null },
  ];
  const api = fakeApi((req) => req.path === "/v1/modules/tpl/ops/runState" ? { body: answers.shift() } : undefined);
  const e = await mount("tpl-run-progress", { api, context: ctx });
  assert.equal(api.calls.length, 0);
  await click(byClass(e, "tpl-count")[0]);
  assert.deepEqual(api.calls.map((c) => c.body), [{ run: uid(1) }, { run: uid(1), after: "500" }, { run: uid(1), after: "1000" }]);
  const text = textOf(e);
  assert.match(text, /Created1200/);
  assert.match(text, /Waiting13/);
  assert.match(text, /Failed3/);
  assert.match(text, /Made1169/);
  assert.match(text, /With a file of someone else1/);
  assert.match(text, /Deleted7/);
  assert.equal(byClass(e, "tpl-incomplete").length, 0);
});

test("after ten calls the count is incomplete and goes on when asked", async () => {
  let n = 0;
  const api = fakeApi((req) => {
    if (req.path !== "/v1/modules/tpl/ops/runState") return undefined;
    n++;
    return { body: { total: 6000, open: 0, failed: 0, done: 500, released: 0, next: n < 12 ? String(n * 500) : null, ...(n >= 12 ? { gone: 0 } : {}) } };
  });
  const e = await mount("tpl-run-progress", { api, context: ctx });
  await click(byClass(e, "tpl-count")[0]);
  assert.equal(api.calls.length, 10);
  assert.equal(byClass(e, "tpl-incomplete").length, 1);
  assert.match(textOf(e), /Made5000/);
  assert.doesNotMatch(textOf(e), /Deleted/);
  await click(byClass(e, "tpl-more")[0]);
  assert.equal(api.calls.length, 12);
  assert.deepEqual(api.calls[10].body, { run: uid(1), after: "5000" });
  assert.match(textOf(e), /Made6000/);
  assert.equal(byClass(e, "tpl-incomplete").length, 0);
});
