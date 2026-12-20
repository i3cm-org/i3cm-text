// T5 to T12 and T14: <tpl-failed-list>, the page "Handle failed documents".
import { test } from "node:test";
import assert from "node:assert/strict";
import { byClass, byTag, click, fakeApi, fire, flush, mount, textOf, uid, walk } from "./helpers.mjs";

const { saver } = await import("../../i3cm/ui/common.ts");

const T1 = uid(9001), T2 = uid(9002), T3 = uid(9003);
const doc = (n, { template = T1, errorId = "template.compile_failed", state = "failed" } = {}) => ({
  id: uid(n), _version: 3,
  parts: [{ type: "tpl:Rendering", attributes: { state, requestedAt: "2026-12-01T10:00:00Z", attempts: 3, errorId } }],
  references: { template: template ? [template] : [] },
});
const template = (id, name, status = "active") => ({ id, parts: [{ type: "tpl:Template", attributes: { name, status } }] });

/**
 * A server: `pages` lists the ids page by page (after the id of the last one), `docs` the
 * documents, `templates` the readable templates; `op(op, body, n)` answers the n-th operation.
 */
function server({ pages, docs, templates = [template(T1, "Invoice"), template(T2, "Dunning", "draft")], op, locate, files } = {}) {
  const byId = new Map(docs.map((d) => [d.id, d]));
  let ops = 0;
  return fakeApi((req) => {
    if (req.method === "GET" && req.path.startsWith("/v1/types/tpl%3ARendering/objects?")) {
      const after = new URLSearchParams(req.path.split("?")[1]).get("after");
      const i = after == null ? 0 : pages.findIndex((p) => p.at(-1) === after) + 1;
      return { body: (pages[i] ?? []).map((id) => ({ id, displayName: "Kündigung Müller", types: ["dms:Document", "tpl:Rendering"] })) };
    }
    if (req.method === "POST" && req.path === "/v1/objects/batch") {
      if (req.body.references) return { body: { objects: req.body.ids.filter((id) => byId.has(id)).map((id) => byId.get(id)), missing: [] } };
      return { body: { objects: templates.filter((x) => req.body.ids.includes(x.id)), missing: [] } };
    }
    if (req.method === "POST" && req.path.startsWith("/v1/modules/tpl/ops/")) return op(req.path.split("/").at(-1), req.body, ++ops);
    if (req.method === "POST" && req.path.endsWith("/locate")) return { body: locate ? locate(req) : Object.fromEntries(req.body.ids.map((id) => [id, [{ node: "" }, { node: "n:" + id }]])) };
    if (req.method === "GET" && req.path.startsWith("/v1/aspects/tpl%3Arenderings/file?")) return files ? files(req) : { body: "compile error at line 3" };
    return undefined;
  });
}

const ids = (from, count) => Array.from({ length: count }, (_, i) => uid(from + i));
const opCalls = (api) => api.calls.filter((c) => c.path.startsWith("/v1/modules/tpl/ops/"));
const selectAll = (e) => fire(byClass(e, "tpl-actions")[0].children[0], "change", { checked: true });

test("T5: the named filter, batches of 50 with references, groups by template and error id", async () => {
  const all = ids(1, 120);
  const docs = all.map((id, i) => doc(i + 1, { template: i < 100 ? T1 : T2, errorId: i % 2 ? "a.one" : "b.two" }));
  const api = server({ pages: [all, []], docs });
  const e = await mount("tpl-failed-list", { api });
  const list = api.calls.filter((c) => c.path.startsWith("/v1/types/"));
  assert.equal(list.length, 1);
  assert.equal(list[0].path, "/v1/types/tpl%3ARendering/objects?where=@tpl:failedRenderings&limit=200");
  const batches = api.calls.filter((c) => c.path === "/v1/objects/batch" && c.body.references);
  assert.deepEqual(batches.map((c) => c.body.ids.length), [50, 50, 20]);
  const groups = byClass(e, "tpl-group");
  assert.deepEqual(groups.map((g) => g.getAttribute("data-template")), [T2, T1], "by template name: Dunning, Invoice");
  assert.deepEqual(byClass(groups[1], "tpl-error-group").map((g) => g.getAttribute("data-error")).sort(), ["a.one", "b.two"]);
  assert.equal(byClass(e, "tpl-row").length, 120);
});

test("T6: a short page does not end the list; the empty page does; after is the last id", async () => {
  const p1 = ids(1, 3), p2 = ids(10, 2);
  const api = server({ pages: [p1, p2, []], docs: [...p1, ...p2].map((id) => doc(Number(id.slice(-4)))) });
  const e = await mount("tpl-failed-list", { api });
  assert.equal(byClass(e, "tpl-row").length, 3);
  assert.equal(byClass(e, "tpl-more").length, 1, "Load more stays after a short page");
  await click(byClass(e, "tpl-more")[0]);
  const list = api.calls.filter((c) => c.path.startsWith("/v1/types/"));
  assert.match(list[1].path, new RegExp(`&after=${p1[2]}$`));
  assert.equal(byClass(e, "tpl-row").length, 5);
  assert.equal(byClass(e, "tpl-more").length, 1);
  await click(byClass(e, "tpl-more")[0]);
  assert.equal(byClass(e, "tpl-more").length, 0, "the empty page ends the list");
});

test("T7: the group head links the template, shows its status and a hint; unreadable templates; no title", async () => {
  const docs = [doc(1, { template: T1 }), doc(2, { template: T2 }), doc(3, { template: T3 })];
  const api = server({ pages: [docs.map((d) => d.id), []], docs,
    locate: (req) => Object.fromEntries(req.body.ids.map((id) => [id, [{ node: "" }, { node: "o:" + id }]])) });
  const e = await mount("tpl-failed-list", { api });
  const groups = byClass(e, "tpl-group");
  const dunning = groups.find((g) => g.getAttribute("data-template") === T2);
  assert.equal(byTag(dunning, "base-signal")[0].getAttribute("key"), "draft");
  assert.match(textOf(dunning), /Template not active/);
  const invoice = groups.find((g) => g.getAttribute("data-template") === T1);
  assert.doesNotMatch(textOf(invoice), /Template not active/);
  const unreadable = groups.find((g) => g.getAttribute("data-template") === "");
  assert.match(textOf(unreadable), /Template not readable/);
  assert.doesNotMatch(textOf(e), /Kündigung|Müller/);
  await click(byClass(invoice, "tpl-template-link")[0]);
  const loc = api.calls.filter((c) => c.path === "/v1/aspects/tpl%3Atemplates/locate");
  assert.deepEqual(loc.map((c) => c.body.ids), [[T1]]);
  assert.equal(new URLSearchParams(location.hash.slice(1)).get("n"), "o:" + T1);
});

test("T8: retry for 120 documents: three calls of 50, 50, 20, each with its own key; buttons locked", async () => {
  const all = ids(1, 120);
  const api = server({ pages: [all, []], docs: all.map((_, i) => doc(i + 1)),
    op: (op, body) => ({ body: { retried: body.documents.slice(1), refused: [{ document: body.documents[0], errorId: "tpl.no_data" }] } }) });
  const e = await mount("tpl-failed-list", { api });
  await selectAll(e);
  const button = byClass(e, "tpl-retry-selected")[0];
  button.dispatchEvent({ type: "click" });
  assert.equal(byClass(e, "tpl-retry-selected")[0].hasAttribute("disabled"), true, "locked while running");
  button.dispatchEvent({ type: "click" });
  await e.act("retry");
  await flush();
  const calls = opCalls(api);
  assert.deepEqual(calls.map((c) => c.body.documents.length), [50, 50, 20]);
  assert.ok(calls.every((c) => c.path.endsWith("/retry")));
  const keys = calls.map((c) => c.headers["Idempotency-Key"]);
  assert.equal(new Set(keys).size, 3);
  assert.match(textOf(e), /117 document\(s\) retried/);
  assert.match(textOf(e), /3 document\(s\) refused/);
});

test("T9: discard asks first; No sends nothing; released is shown on its own", async () => {
  const all = ids(1, 3);
  const api = server({ pages: [all, []], docs: all.map((_, i) => doc(i + 1)),
    op: (op, body) => ({ body: { discarded: body.documents.slice(1), released: body.documents.slice(0, 1), refused: [] } }) });
  const e = await mount("tpl-failed-list", { api });
  await selectAll(e);
  await click(byClass(e, "tpl-discard-selected")[0]);
  assert.match(textOf(e), /Delete 3 document\(s\)\?/);
  await click(byClass(e, "tpl-no")[0]);
  assert.equal(opCalls(api).length, 0);
  await click(byClass(e, "tpl-discard-selected")[0]);
  await click(byClass(e, "tpl-yes")[0]);
  assert.deepEqual(opCalls(api).map((c) => c.path), ["/v1/modules/tpl/ops/discard"]);
  assert.match(textOf(e), /2 document\(s\) deleted/);
  assert.match(textOf(e), /1 document\(s\) had a file already and stay/);
});

test("T10: texts of refusals; no_data does not send the steward to request; unknown ids as they are", async () => {
  const all = ids(1, 3);
  const api = server({ pages: [all, []], docs: all.map((_, i) => doc(i + 1)),
    op: (op, body) => ({ body: { retried: [], refused: [
      { document: body.documents[0], errorId: "tpl.no_data" },
      { document: body.documents[1], errorId: "tpl.template_inactive" },
      { document: body.documents[2], errorId: "x.unknown_thing" }] } }) });
  const e = await mount("tpl-failed-list", { api });
  await selectAll(e);
  await click(byClass(e, "tpl-retry-selected")[0]);
  const refused = textOf(byClass(e, "tpl-refused-list")[0]);
  assert.match(refused, /Without data: cannot be retried\. Discard the document; whoever needs it asks for it again\./);
  assert.doesNotMatch(refused, /request/);
  assert.match(refused, /The template is not active\./);
  assert.match(refused, /x\.unknown_thing/);
});

test("T11: the second of three calls fails: the third is not sent, the rest stays selected, the named document is marked", async () => {
  const all = ids(1, 120);
  const api = server({ pages: [all, []], docs: all.map((_, i) => doc(i + 1)),
    op: (op, body, n) => n === 2
      ? { status: 409, body: { error_id: "lock.held", description: "the object is locked", hint: "try again later", params: { id: body.documents[3] } } }
      : { body: { retried: body.documents, refused: [] } } });
  const e = await mount("tpl-failed-list", { api });
  await selectAll(e);
  await click(byClass(e, "tpl-retry-selected")[0]);
  assert.equal(opCalls(api).length, 2);
  assert.match(textOf(e), /the object is locked/);
  assert.match(textOf(e), /try again later/);
  assert.match(textOf(e), /50 document\(s\) retried/);
  assert.equal(e.selected.size, 70);
  for (const id of all.slice(50)) assert.ok(e.selected.has(id));
  const marked = byClass(e, "tpl-marked");
  assert.equal(marked.length, 1);
  assert.equal(marked[0].getAttribute("data-id"), all[53]);
});

test("T12: the selection stays over Load more and i3cm-changed; ids no longer listed drop out", async () => {
  const p1 = ids(1, 3), p2 = ids(10, 2);
  let gone = false;
  const docs = [...p1, ...p2].map((id) => doc(Number(id.slice(-4))));
  const api = server({ pages: [p1, p2, []], docs });
  const e = await mount("tpl-failed-list", { api });
  await selectAll(e);
  assert.equal(e.selected.size, 3);
  await click(byClass(e, "tpl-more")[0]);
  assert.equal(e.selected.size, 3);
  // the first document is no longer failed
  docs[0].parts[0].attributes.state = "open";
  gone = true;
  e.dispatchEvent({ type: "i3cm-changed" });
  await flush();
  assert.ok(gone);
  assert.equal(e.selected.size, 2);
  assert.ok(!e.selected.has(p1[0]));
  assert.equal(byClass(e, "tpl-row").length, 4, "both pages read again");
});

test("T14: details open in the row without changing the address; data through api; pinned document", async () => {
  const all = ids(1, 2);
  const saved = [];
  saver.save = (blob, name) => saved.push(name);
  const api = server({ pages: [all, []], docs: all.map((_, i) => doc(i + 1)) });
  location.hash = "#p=tpl/renderings";
  const e = await mount("tpl-failed-list", { api });
  await click(byClass(e, "tpl-details")[0]);
  assert.equal(location.hash, "#p=tpl/renderings");
  const loc = api.calls.filter((c) => c.path === "/v1/aspects/tpl%3Arenderings/locate");
  assert.deepEqual(loc.map((c) => c.body.ids), [[all[0]]]);
  const file = api.calls.find((c) => c.path.includes("name=error.txt"));
  assert.equal(file.path, `/v1/aspects/tpl%3Arenderings/file?node=${encodeURIComponent("n:" + all[0])}&name=error.txt`);
  assert.match(textOf(e), /compile error at line 3/);
  assert.equal(byTag(e, "tpl-resolve").length, 1);
  assert.equal(byTag(e, "tpl-resolve")[0].getAttribute("document"), all[0]);
  await click(byClass(e, "tpl-download")[0]);
  assert.ok(api.calls.some((c) => c.path.endsWith("&name=data.json")));
  assert.deepEqual(saved, [`${all[0]}.json`]);
  for (const a of byTag(e, "a")) assert.doesNotMatch(a.getAttribute("href") ?? "", /\/v1\//, "no link to a file");
  const address = byClass(e, "tpl-address")[0];
  assert.equal(byTag(address, "a")[0].getAttribute("href"), `#p=tpl/renderings&a=tpl%3Arenderings&n=${encodeURIComponent("n:" + all[0])}`);
});

test("T14: opened for a node, the page pins that document and opens it, also beyond the first page", async () => {
  const first = ids(1, 2);
  const far = doc(500);
  const api = server({ pages: [first, []], docs: [...first.map((_, i) => doc(i + 1)), far] });
  const e = await mount("tpl-failed-list", { api, context: { id: far.id, aspect: "tpl:renderings", type: "tpl:Rendering", node: { node: "n:x" }, attrs: { state: "failed" } } });
  await flush();
  const pinned = byClass(e, "tpl-pinned")[0];
  assert.ok(pinned);
  assert.equal(byClass(pinned, "tpl-row")[0].getAttribute("data-id"), far.id);
  assert.ok(e.open.has(far.id));
  assert.equal(walk(pinned).filter((x) => x.getAttribute?.("data-detail") === far.id).length, 1);
  const open = doc(600, { state: "open" });
  const api2 = server({ pages: [first, []], docs: [...first.map((_, i) => doc(i + 1)), open] });
  const e2 = await mount("tpl-failed-list", { api: api2, context: { id: open.id, aspect: "tpl:renderings", type: "tpl:Rendering", node: null, attrs: { state: "open" } } });
  assert.equal(byClass(e2, "tpl-pinned").length, 0);
  assert.match(textOf(e2), /has not failed \(any more\), or you cannot read it/);
});

test("the empty list says so", async () => {
  const e = await mount("tpl-failed-list", { api: server({ pages: [[]], docs: [] }) });
  assert.match(textOf(e), /No failed documents in your rooms\./);
  assert.equal(byClass(e, "tpl-more").length, 0);
});
