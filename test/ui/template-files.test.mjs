// T13: <tpl-template-files> in the node of a template (upload token and the operation content).
import { test } from "node:test";
import assert from "node:assert/strict";
import { byClass, byTag, click, fakeApi, fire, flush, mount, textOf, uid } from "./helpers.mjs";

const ID = uid(1);
const NODE = "o:" + ID;
const ctx = (attrs = { engine: "typst" }) => ({ id: ID, aspect: "tpl:templates", type: "tpl:Template", node: { node: NODE, id: ID }, attrs });
const file = (name, content = "x") => ({ name, size: content.length, text: async () => content });
const enc = encodeURIComponent;

/** A template with a file (or without), its node files and the answers of the writes. */
function server({ content = { filename: "invoice.typ", mediaType: "text/x-typst" }, files = ["invoice.typ", "sample.json"], order, put } = {}) {
  return fakeApi((req) => {
    if (req.method === "GET" && req.path === `/v1/aspects/tpl%3Atemplates/node?node=${enc(NODE)}`) return { body: { node: { node: NODE }, files } };
    if (req.method === "GET" && req.path === `/v1/objects/${ID}`) return { body: { id: ID, _version: 7, content, parts: [{ type: "tpl:Template", attributes: { engine: "typst" } }] } };
    if (req.method === "POST" && req.path === "/v1/upload-tokens") return { body: { token: "ut-1", url: "/upload/t1" } };
    if (req.method === "POST" && req.path.startsWith("/upload/t1?")) return { body: { ticket: "tk_1", sha256: "a", size: 1 } };
    if (req.method === "POST" && req.path === "/v1/orders") return order ? order(req) : { body: { txn: 9 } };
    if (req.method === "POST" && req.path === "/v1/tickets/release") return { body: { released: true } };
    if (req.method === "PUT" && req.path.startsWith("/v1/aspects/tpl%3Atemplates/file?")) return put ? put(req) : { body: {} };
    if (req.method === "GET" && req.path === `/v1/aspects/tpl%3Atemplates/children?node=${enc(NODE)}`) return { body: [{ node: "c1", file: true, name: "invoice.typ" }, { node: `f:${ID}:assets`, file: false, name: "Files" }] };
    if (req.method === "POST" && req.path.startsWith("/v1/aspects/tpl%3Atemplates/drop?")) return { body: {} };
    return undefined;
  });
}

const writes = (api) => api.calls.filter((c) => c.method !== "GET");
const input = (e, kind) => byTag(e, "input").find((i) => i.getAttribute("data-kind") === kind);
const pick = (e, kind, f) => fire(input(e, kind), "change", { files: [f] });

test("T13: replacing the template file asks first; then token, upload, content order in this order", async () => {
  const api = server();
  const e = await mount("tpl-template-files", { api, context: ctx() });
  let changed = 0;
  e.addEventListener("i3cm-changed", () => changed++);
  assert.match(textOf(e), /Template file: invoice\.typ/);
  await pick(e, "template", file("letter.docx", "1234"));
  assert.equal(writes(api).length, 0, "nothing before Yes");
  assert.match(textOf(e), /letter\.docx \(4 bytes\)/);
  assert.match(textOf(e), /change engine/, "the extension does not fit engine");
  await click(byClass(e, "tpl-yes")[0]);
  const w = writes(api);
  assert.deepEqual(w.map((c) => c.path.split("?")[0]), ["/v1/upload-tokens", "/upload/t1", "/v1/orders"]);
  const docx = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
  assert.equal(w[1].path, `/upload/t1?single=1&mediaType=${enc(docx)}`);
  assert.equal(w[1].headers.Authorization, "Upload ut-1");
  assert.equal(w[1].headers["X-Filename"], "letter.docx");
  assert.deepEqual(w[2].body, { ops: [{ op: "content", id: ID, mediaType: docx, filename: "letter.docx", ticket: "tk_1" }], expectVersions: { [ID]: 7 } });
  assert.ok(w[2].headers["Idempotency-Key"]);
  assert.equal(changed, 1);
});

test("T13: the first file of a template without content goes at once", async () => {
  const api = server({ content: null, files: [] });
  const e = await mount("tpl-template-files", { api, context: ctx() });
  assert.match(textOf(e), /has no file yet/);
  await pick(e, "template", file("main.typ"));
  assert.deepEqual(writes(api).map((c) => c.path.split("?")[0]), ["/v1/upload-tokens", "/upload/t1", "/v1/orders"]);
  assert.equal(writes(api)[2].body.ops[0].mediaType, "text/x-typst");
});

test("T13: an unknown extension is not sent", async () => {
  const api = server();
  const e = await mount("tpl-template-files", { api, context: ctx() });
  await pick(e, "template", file("scan.pdf"));
  assert.equal(writes(api).length, 0);
  assert.match(textOf(e), /scan\.pdf is not sent/);
});

test("T13: a failed order releases the ticket and shows the refusal", async () => {
  const api = server({ content: null, files: [], order: () => ({ status: 403, body: { error_id: "rights.denied", description: "you may not write this template" } }) });
  const e = await mount("tpl-template-files", { api, context: ctx() });
  await pick(e, "template", file("main.typ"));
  const w = writes(api);
  assert.equal(w.at(-1).path, "/v1/tickets/release");
  assert.deepEqual(w.at(-1).body, { ticket: "tk_1" });
  assert.match(textOf(e), /you may not write this template/);
});

test("T13: sample data: invalid JSON is not sent, valid JSON replaces sample.json after Yes", async () => {
  const api = server();
  const e = await mount("tpl-template-files", { api, context: ctx() });
  await pick(e, "sample", file("data.json", "{nope"));
  assert.equal(writes(api).length, 0);
  assert.match(textOf(e), /not valid JSON/);
  await pick(e, "sample", file("data.json", '{"a": 1}'));
  assert.equal(writes(api).length, 0, "sample.json exists: ask first");
  await click(byClass(e, "tpl-yes")[0]);
  assert.deepEqual(writes(api).map((c) => [c.method, c.path]), [["PUT", `/v1/aspects/tpl%3Atemplates/file?node=${enc(NODE)}&name=sample.json`]]);
});

test("T13: the description is written under its fixed name, at once where there is none", async () => {
  const api = server();
  const e = await mount("tpl-template-files", { api, context: ctx() });
  await pick(e, "description", file("notes.md", "# Invoice"));
  assert.deepEqual(writes(api).map((c) => [c.method, c.path]), [["PUT", `/v1/aspects/tpl%3Atemplates/file?node=${enc(NODE)}&name=description.md`]]);
});

test("T13: an asset is dropped into the folder found in children", async () => {
  const api = server();
  const e = await mount("tpl-template-files", { api, context: ctx() });
  await pick(e, "asset", file("logo.png"));
  assert.deepEqual(writes(api).map((c) => c.path), [`/v1/aspects/tpl%3Atemplates/drop?node=${enc(`f:${ID}:assets`)}&name=logo.png`]);
});

test("T13: a refusal of the kernel is shown", async () => {
  const api = server({ put: () => ({ status: 404, body: { error_id: "rights.denied", description: "not allowed here", hint: "ask an author" } }) });
  const e = await mount("tpl-template-files", { api, context: ctx() });
  await pick(e, "description", file("notes.md"));
  await flush();
  assert.match(textOf(e), /not allowed here/);
  assert.match(textOf(e), /ask an author/);
});

test("T13: without a node in the context the node is located", async () => {
  const api = server();
  const base = fakeApi(async (req) => {
    if (req.path === "/v1/aspects/tpl%3Atemplates/locate") return { body: { [ID]: [{ node: "" }, { node: NODE, id: ID }] } };
    return undefined;
  });
  const both = async (p, init) => (p.endsWith("/locate") ? base(p, init) : api(p, init));
  await mount("tpl-template-files", { api: both, context: { ...ctx(), node: null } });
  assert.equal(base.calls.length, 1);
  assert.ok(api.calls.some((c) => c.path === `/v1/aspects/tpl%3Atemplates/node?node=${enc(NODE)}`));
});
