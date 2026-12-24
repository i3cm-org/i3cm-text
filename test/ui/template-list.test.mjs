// <tpl-template-list>, the page "Maintain templates".
import { test } from "node:test";
import assert from "node:assert/strict";
import { byClass, byTag, click, fakeApi, fire, mount, textOf, uid, walk } from "./helpers.mjs";

const LIST = "/v1/types/tpl%3ATemplate/objects";
const tpl = (n, name, status, extra = {}) => ({ id: uid(n), _version: 1, parts: [{ type: "tpl:Template", attributes: { name, status, kind: "invoice", engine: "typst", output: "pdf", forType: "sales:Invoice", ...extra } }] });

function routes(objects, { locate } = {}) {
  return (req) => {
    if (req.method === "GET" && req.path.startsWith(LIST)) return { body: req.path.includes("offset=0") ? objects.filter((o) => o.parts[0].type === "tpl:Template").map((o) => ({ id: o.id, displayName: "x", types: ["tpl:Template"] })) : [] };
    if (req.method === "POST" && req.path === "/v1/objects/batch") return { body: { objects: objects.filter((o) => req.body.ids.includes(o.id)), missing: [] } };
    if (req.method === "POST" && req.path === "/v1/aspects/tpl%3Atemplates/locate") return { body: locate ? locate(req.body.ids) : {} };
    return undefined;
  };
}

test("groups draft, active, retired; the signal at the group heading; no locate while loading", async () => {
  const api = fakeApi(routes([tpl(1, "Retired one", "retired"), tpl(2, "Invoice", "active"), tpl(3, "Dunning", "draft")]));
  const e = await mount("tpl-template-list", { api });
  const groups = byTag(e, "details");
  assert.deepEqual(groups.map((g) => g.getAttribute("data-status")), ["draft", "active", "retired"]);
  assert.equal(groups[2].hasAttribute("open"), false, "retired is folded");
  assert.equal(groups[0].hasAttribute("open"), true);
  const keys = (x) => byTag(x, "base-signal").map((s) => s.getAttribute("key"));
  assert.deepEqual(keys(byTag(groups[0], "summary")[0]), ["draft"]);
  assert.deepEqual(keys(byTag(groups[1], "summary")[0]), []);
  assert.deepEqual(keys(byTag(groups[2], "summary")[0]), ["neutral"]);
  for (const row of byTag(e, "tr")) assert.equal(byTag(row, "base-signal").length, 0, "no signal in a row");
  assert.equal(api.calls.filter((c) => c.path.includes("/locate")).length, 0);
  assert.match(textOf(e), /typst → pdf/);
  assert.match(textOf(e), /sales:Invoice/);
});

test("a click on a row locates that one template and opens its node unchanged", async () => {
  const node = "o:" + uid(2);
  const api = fakeApi(routes([tpl(2, "Invoice", "active"), tpl(3, "Dunning", "draft")], {
    locate: (ids) => Object.fromEntries(ids.map((id) => [id, [{ node: "" }, { node: "g:invoice/active" }, { node, id }]])),
  }));
  const e = await mount("tpl-template-list", { api });
  const button = byClass(e, "tpl-link").find((b) => textOf(b) === "Invoice");
  await click(button);
  const locates = api.calls.filter((c) => c.path.endsWith("/locate"));
  assert.equal(locates.length, 1);
  assert.deepEqual(locates[0].body, { ids: [uid(2)] });
  const params = new URLSearchParams(location.hash.slice(1));
  assert.equal(params.get("a"), "tpl:templates");
  assert.equal(params.get("n"), node);
});

test("locate answers null: the object's own address", async () => {
  const api = fakeApi(routes([tpl(2, "Invoice", "active")], { locate: (ids) => Object.fromEntries(ids.map((id) => [id, null])) }));
  const e = await mount("tpl-template-list", { api });
  await click(byClass(e, "tpl-link")[0]);
  assert.equal(location.hash, `#a=_id&n=o:${uid(2)}`);
});

test("the filter over the name", async () => {
  const api = fakeApi(routes([tpl(1, "Invoice", "active"), tpl(2, "Dunning letter", "active"), tpl(3, "Invoice B2B", "draft")]));
  const e = await mount("tpl-template-list", { api });
  assert.equal(byClass(e, "tpl-link").length, 3);
  await fire(byClass(e, "tpl-filter")[0], "input", { value: "invo" });
  assert.deepEqual(byClass(e, "tpl-link").map(textOf).sort(), ["Invoice", "Invoice B2B"]);
  await fire(byClass(e, "tpl-filter")[0], "input", { value: "zzz" });
  assert.equal(byClass(e, "tpl-link").length, 0);
  assert.match(textOf(e), /No template matches/);
});

test("a group the reader opened or closed stays so while the filter is typed", async () => {
  const api = fakeApi(routes([tpl(1, "Invoice old", "retired"), tpl(2, "Invoice", "active")]));
  const e = await mount("tpl-template-list", { api });
  const group = (s) => byTag(e, "details").find((g) => g.getAttribute("data-status") === s);
  await fire(group("retired"), "toggle", { open: true });
  await fire(group("active"), "toggle", { open: false });
  await fire(byClass(e, "tpl-filter")[0], "input", { value: "inv" });
  assert.equal(group("retired").hasAttribute("open"), true);
  assert.equal(group("active").hasAttribute("open"), false);
});

test("empty, truncated and an error of the API", async () => {
  const empty = await mount("tpl-template-list", { api: fakeApi(routes([])) });
  assert.match(textOf(empty), /no templates yet/);
  // a server that names a next page on every page: five pages, then the list is cut
  let n = 0;
  const paged = fakeApi((req) => {
    if (req.path.startsWith(LIST)) { n++; return { body: [{ id: uid(100 + n) }], headers: { "I3cm-Next": String(n * 1000) } }; }
    if (req.path === "/v1/objects/batch") return { body: { objects: req.body.ids.map((id, i) => tpl(0, "T" + i, "active", {})).map((o, i) => ({ ...o, id: req.body.ids[i] })) } };
    return undefined;
  });
  const cut = await mount("tpl-template-list", { api: paged });
  assert.match(textOf(cut), /Not all templates are loaded/);
  const failing = fakeApi(() => ({ status: 403, body: { error_id: "rights.denied", description: "you may not read templates", hint: "ask for tpl:author" } }));
  const err = await mount("tpl-template-list", { api: failing });
  assert.match(textOf(err), /you may not read templates/);
  assert.match(textOf(err), /ask for tpl:author/);
});

test("a name with mark-up is shown as text", async () => {
  const evil = "<img src=x onerror=alert(1)>";
  const e = await mount("tpl-template-list", { api: fakeApi(routes([tpl(1, evil, "active")])) });
  assert.equal(textOf(byClass(e, "tpl-link")[0]), evil);
  assert.equal(walk(e).filter((x) => x.localName === "img").length, 0);
});

test("a series: active with an edition in force (engine, output and number from it), retired with its mark, else draft", async () => {
  const ED = uid(50);
  const series = (n, name, { current, retired } = {}) => ({
    id: uid(n), _version: 1,
    parts: [{ type: "tpl:Template", attributes: { name, kind: "invoice", forType: "sales:Invoice" } }, ...(retired ? [{ type: "tpl:Retired", attributes: {} }] : [])],
    references: current ? { current: [current] } : {},
  });
  const edition = { id: ED, _version: 1, parts: [{ type: "tpl:Edition", attributes: { number: 4, engine: "docx", output: "pdf" } }] };
  const objects = [series(1, "Invoice", { current: ED }), series(2, "Old", { current: ED, retired: true }), series(3, "New")];
  const api = fakeApi(routes([...objects, edition]));
  const e = await mount("tpl-template-list", { api });
  const group = (s) => byTag(e, "details").find((g) => g.getAttribute("data-status") === s);
  assert.match(textOf(group("active")), /Invoice/);
  assert.match(textOf(group("active")), /docx → pdf \(4\)/);
  assert.match(textOf(group("retired")), /Old/);
  assert.match(textOf(group("draft")), /New/);
});
