// <tpl-config>, the transitional settings page.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { byClass, click, fakeApi, fire, mount, textOf, uid } from "./helpers.mjs";

const CFG = uid(5), ROOM = uid(6);
const config = (ops, version = 4) => ({ id: CFG, _version: version, parts: [{ type: "base:ModuleConfig", attributes: {} }, { type: "tpl:Config", attributes: { dataOperations: ops } }] });

function server({ read, order }) {
  return fakeApi((req) => {
    if (req.method === "GET" && req.path === "/v1/modules/tpl/config") return read();
    if (req.method === "GET" && req.path === "/v1/rooms") return { body: { tpl: ROOM, "tpl/active": uid(7), root: uid(8) } };
    if (req.method === "POST" && req.path === "/v1/orders") return order(req);
    return undefined;
  });
}
const orders = (api) => api.calls.filter((c) => c.path === "/v1/orders");
const type = (e, text) => fire(byClass(e, "tpl-operations")[0], "input", { value: text });

test("an existing configuration is read and written against its version", async () => {
  const api = server({ read: () => ({ body: config(["sales:invoiceData"]) }), order: () => ({ body: { txn: 9 } }) });
  const e = await mount("tpl-config", { api });
  assert.match(textOf(e), /sales:invoiceData/);
  assert.match(textOf(e), /rights of whoever asks for a document/);
  await type(e, "sales:invoiceData\n\n  hr:letterData \nsales:invoiceData\n");
  await click(byClass(e, "tpl-save")[0]);
  const o = orders(api);
  assert.equal(o.length, 1);
  assert.deepEqual(o[0].body, { ops: [{ op: "update", id: CFG, types: { "tpl:Config": { dataOperations: ["sales:invoiceData", "hr:letterData"] } } }], expectVersions: { [CFG]: 4 } });
  assert.ok(o[0].headers["Idempotency-Key"]);
  assert.match(textOf(e), /Saved\./);
});

test("none yet (404 object.not_found): empty form; saving creates tpl:Config alone in the room tpl", async () => {
  const api = server({ read: () => ({ status: 404, body: { error_id: "object.not_found", description: "object not found" } }), order: () => ({ body: { txn: 9 } }) });
  const e = await mount("tpl-config", { api });
  assert.match(textOf(e), /no configuration yet/);
  await type(e, "sales:invoiceData");
  await click(byClass(e, "tpl-save")[0]);
  assert.deepEqual(orders(api)[0].body, { ops: [{ op: "create", ref: "config", room: ROOM, types: { "tpl:Config": { dataOperations: ["sales:invoiceData"] } } }] });
});

test("404 config.no_type is an error", async () => {
  const api = server({ read: () => ({ status: 404, body: { error_id: "config.no_type", description: "the module declares no configuration" } }), order: () => undefined });
  const e = await mount("tpl-config", { api });
  assert.match(textOf(e), /the module declares no configuration/);
});

test("version.changed and config.exists: read again, the other state shown, the input kept", async () => {
  for (const conflict of [{ status: 409, body: { error_id: "version.changed", description: "changed" } }, { status: 409, body: { error_id: "config.exists", description: "exists" } }]) {
    let reads = 0;
    const api = server({
      read: () => (++reads === 1 ? { body: config(["a:oneData"]) } : { body: config(["b:theirsData"], 5) }),
      order: () => conflict,
    });
    const e = await mount("tpl-config", { api });
    await type(e, "c:mineData");
    await click(byClass(e, "tpl-save")[0]);
    assert.equal(reads, 2, conflict.body.error_id);
    assert.match(textOf(e), /Someone else changed the configuration/);
    assert.match(textOf(byClass(e, "tpl-conflict")[0]), /b:theirsData/);
    assert.equal(e.draft, "c:mineData");
    assert.match(textOf(byClass(e, "tpl-operations")[0]), /c:mineData/);
    assert.equal(e.config.version, 5);
  }
});

test("a line that is no data operation of another module is not sent", async () => {
  const api = server({ read: () => ({ body: config([]) }), order: () => ({ body: {} }) });
  const e = await mount("tpl-config", { api });
  assert.match(textOf(e), /name ends in Data/);
  await type(e, "sales:invoiceData\nnot an operation\ntpl:renderData\nsales:invoice\nsales:Data");
  await click(byClass(e, "tpl-save")[0]);
  assert.equal(orders(api).length, 0);
  assert.match(textOf(e), /no data operation of another module \(ns:nameData\): not an operation, tpl:renderData, sales:invoice, sales:Data/);
});

test("a conflict with an empty list found says so; a failed read after it keeps its error", async () => {
  let reads = 0;
  const api = server({
    read: () => (++reads === 1 ? { body: config(["a:oneData"]) } : { body: config([], 5) }),
    order: () => ({ status: 409, body: { error_id: "version.changed", description: "changed" } }),
  });
  const e = await mount("tpl-config", { api });
  await type(e, "c:mineData");
  await click(byClass(e, "tpl-save")[0]);
  const shown = textOf(byClass(e, "tpl-conflict")[0]);
  assert.match(shown, /allows no data operation/);
  assert.doesNotMatch(shown, /no configuration yet/);

  let again = 0;
  const failing = server({
    read: () => (++again === 1 ? { body: config(["a:oneData"]) } : { status: 500, body: { error_id: "server.error", description: "read failed" } }),
    order: () => ({ status: 409, body: { error_id: "version.changed", description: "changed" } }),
  });
  const f = await mount("tpl-config", { api: failing });
  await type(f, "c:mineData");
  await click(byClass(f, "tpl-save")[0]);
  assert.equal(byClass(f, "tpl-conflict").length, 0);
  assert.match(textOf(f), /read failed/);
});

test("tpl.html has the template of the page config", () => {
  const html = readFileSync(new URL("../../i3cm/ui/tpl.html", import.meta.url), "utf8");
  assert.match(html, /<template data-page="tpl" data-name="config">[\s\S]*?<tpl-config><\/tpl-config>[\s\S]*?<\/template>/);
});
