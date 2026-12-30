// Checks of the declaration of pages (i3cm/module.ts), of the template file (i3cm/ui/tpl.html) and
// of the texts (i3cm/i18n/*.ftl), read as text without the kernel. With a kernel checkout in
// .i3cm-kernel (as in the CI), `typecat check` runs as well and must report no page.* or ui.* issue.
// Run with: node --test test/module.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { execFileSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const read = (p) => readFileSync(path.join(root, p), "utf8");
const moduleTs = read("i3cm/module.ts");
const html = read("i3cm/ui/tpl.html");
const aspects = read("i3cm/aspects/templates.ts");
const ftl = { en: read("i3cm/i18n/en.ftl"), de: read("i3cm/i18n/de.ftl") };

/** The keys of a Fluent file. */
const keys = (text) => new Set([...text.matchAll(/^([A-Za-z][\w-]*)\s*=/gm)].map((m) => m[1]));
/** The value of a key in a Fluent file. */
const value = (text, key) => new RegExp(`^${key}\\s*=\\s*(.*)$`, "m").exec(text)?.[1];

/** The text without block and line comments. */
function stripComments(text) {
  return text.replace(/\/\*[\s\S]*?\*\//g, "").replace(/(^|[^:"])\/\/.*$/gm, "$1");
}

/** The pages of module.ts: name, level, titleKey, icon (if any) and the text of requires. */
function pages() {
  const code = stripComments(moduleTs);
  const m = /^export\s+const\s+pages\b[\s\S]*?\n\];/m.exec(code);
  assert.ok(m, "module.ts declares pages");
  return [...m[0].matchAll(/\{\s*name:\s*"([^"]+)",\s*level:\s*"([^"]+)",\s*title:\s*"([^"]+)",\s*titleKey:\s*"([^"]+)",\s*(?:icon:\s*"([^"]+)",\s*)?requires:\s*(\{[^\n]*\})\s*\}/g)]
    .map(([, name, level, title, titleKey, icon, requires]) => ({ name, level, title, titleKey, ...(icon ? { icon } : {}), requires: requires.replace(/\s+/g, " ") }));
}

test("the pages main, renderings and config with level, titleKey, icon and requires", () => {
  assert.deepEqual(pages(), [
    { name: "main", level: "work", title: "Maintain templates", titleKey: "tpl-page-main", icon: "templates.svg",
      requires: '{ may: { art: "write", type: "tpl:Template", room: "tpl" } }' },
    { name: "renderings", level: "work", title: "Handle failed documents", titleKey: "tpl-page-renderings", icon: "failed.svg",
      requires: '{ profiles: ["steward"] }' },
    { name: "config", level: "moduleadmin", title: "Template settings", titleKey: "tpl-page-config",
      requires: '{ may: { art: "write", type: "tpl:Config", room: "tpl" } }' },
  ]);
  // a work page names an icon of the module (typecat refuses one without: page.no_icon)
  for (const p of pages().filter((p) => p.level === "work"))
    assert.ok(p.icon && existsSync(path.join(root, "i3cm/ui/icons", p.icon)), `${p.name}: i3cm/ui/icons/${p.icon}`);
  // the module and its operations crate carry one version
  const crate = read("ops/Cargo.toml").match(/^version = "([^"]+)"/m)[1];
  assert.match(crate, /^0\.5\.0-/);
  assert.ok(moduleTs.includes(`version: "${crate}"`), `module.ts names version ${crate}`);
  // the first kernel release with the features the module needs (a pre-release, ordered as SemVer)
  assert.match(moduleTs, /minKernel: "0\.13\.0-beta\.5"/);
  assert.match(moduleTs, /kernelFeatures: \["failures", "module-transactions", "blockers", "clone", "query-room"\]/);
});

/** The profiles of module.ts: name, assign and their rows as written. */
function profiles() {
  const code = stripComments(moduleTs);
  const m = /^export\s+const\s+profiles\b[\s\S]*?\n\];/m.exec(code);
  assert.ok(m, "module.ts declares profiles");
  return [...m[0].matchAll(/\{\s*name:\s*"(\w+)",([^\n]*?)rights:\s*\[([\s\S]*?\})\s*\]\s*\}/g)].map(([, name, head, rows]) => ({
    name,
    assign: /assign:\s*"(\w+)"/.exec(head)?.[1],
    rows: [...rows.matchAll(/\{\s*sign:[^}]*\}/g)].map((r) => r[0].replace(/\s+/g, " ")),
  }));
}

test("issuer and generatedReader: one row each, without a room; only the keeper else names tpl:Generated", () => {
  const all = profiles();
  const by = (n) => all.find((p) => p.name === n);
  assert.deepEqual(by("issuer"), { name: "issuer", assign: "person",
    rows: ['{ sign: "+", art: ["create"], types: ["tpl:Rendering"] }'] });
  assert.deepEqual(by("generatedReader"), { name: "generatedReader", assign: "account",
    rows: ['{ sign: "+", art: ["read"], types: ["tpl:Generated"] }'] });
  const naming = all.filter((p) => p.rows.some((r) => r.includes('"tpl:Generated"'))).map((p) => p.name).sort();
  assert.deepEqual(naming, ["generatedReader", "keeper"]);
  // the hook on creating tpl:Rendering, as an operation that runs only as a hook
  const code = stripComments(moduleTs);
  assert.ok(code.includes(`{ type: "tpl:Rendering", on: "create", phase: "before", op: "guardRendering" }`), "hook guardRendering");
  assert.ok(code.includes(`{ name: "guardRendering", hookOnly: true, impersonates: ["system"] }`), "operation guardRendering");
  // upgradeStock: a person's account only, refused at once for an invited agent
  assert.ok(code.includes(`{ name: "upgradeStock", impersonates: ["system"], humanOnly: true }`), "upgradeStock is humanOnly");
});

test("every titleKey, the module title and the name of tpl:Rendering are in en.ftl and de.ftl", () => {
  const want = [...pages().map((p) => p.titleKey), "tpl-module-title", "tpl-Rendering-name"];
  for (const lang of ["en", "de"]) for (const k of want) assert.ok(keys(ftl[lang]).has(k), `${k} in ${lang}.ftl`);
  assert.deepEqual([...keys(ftl.en)].sort(), [...keys(ftl.de)].sort(), "en.ftl and de.ftl have the same keys");
});

test("the name of tpl:Rendering uses only requestedAt", () => {
  for (const lang of ["en", "de"]) {
    const v = value(ftl[lang], "tpl-Rendering-name");
    assert.deepEqual([...v.matchAll(/\$(\w+)/g)].map((m) => m[1]), ["requestedAt"], lang);
  }
});

/** The templates of tpl.html: their attributes and their content. */
function templates() {
  return [...html.matchAll(/<template\s+([^>]*)>([\s\S]*?)<\/template>/g)].map(([, attrs, body]) => ({
    page: /data-page="([^"]+)"/.exec(attrs)?.[1] ?? null,
    name: /data-name="([^"]+)"/.exec(attrs)?.[1] ?? null,
    aspect: /data-aspect="([^"]+)"/.exec(attrs)?.[1] ?? null,
    type: /data-type="([^"]+)"/.exec(attrs)?.[1] ?? null,
    body,
  }));
}

/** The attribute keys of an aspect, from i3cm/aspects/templates.ts. */
function aspectKeys(aspect, type) {
  const start = aspects.indexOf(`aspect("${aspect}"`);
  assert.notEqual(start, -1, `aspect ${aspect}`);
  let body = aspects.slice(start, aspects.indexOf("\n});", start));
  // the aspect templates names its nodes through constants
  const named = new RegExp(`"${type}":\\s*(\\w+)`).exec(body);
  if (aspect === "templates" && named) body = aspects.slice(aspects.indexOf(`const ${named[1]}`));
  const attrs = /attributes:\s*\{([^}]*)\}/.exec(body);
  assert.ok(attrs, `attributes of ${aspect}`);
  return new Set([...attrs[1].matchAll(/(\w+):/g)].map((m) => m[1]));
}

test("one template per declared page, none undeclared, no <base-action>", () => {
  const declared = pages().map((p) => p.name).sort();
  const pageTemplates = templates().filter((x) => x.page);
  assert.ok(pageTemplates.every((x) => x.page === "tpl"));
  assert.deepEqual(pageTemplates.map((x) => x.name).sort(), declared);
  assert.doesNotMatch(html, /<base-action/);
  assert.doesNotMatch(html, /<script|\son\w+=|javascript:/i, "no code in the snippets");
});

test("every data-attr of a node template is a key of its aspect", () => {
  const nodes = templates().filter((x) => x.aspect);
  assert.deepEqual(nodes.map((x) => `${x.aspect} ${x.type}`).sort(), ["renderings tpl:Rendering", "runs tpl:Run", "templates tpl:Edition", "templates tpl:Template"]);
  for (const n of nodes) {
    const allowed = aspectKeys(n.aspect, n.type);
    for (const [, k] of n.body.matchAll(/data-attr="([^"]+)"/g)) assert.ok(allowed.has(k), `${k} is a key of the aspect ${n.aspect}`);
    for (const [, k] of n.body.matchAll(/<tpl-state attr="([^"]+)"/g)) assert.ok(allowed.has(k), `${k} is a key of the aspect ${n.aspect}`);
  }
  const renderings = nodes.find((x) => x.aspect === "renderings").body;
  for (const k of ["requested", "worker", "rejected", "template", "edition"]) assert.match(renderings, new RegExp(`data-attr="${k}"`));
  assert.doesNotMatch(renderings, /data-attr="(requestedAt|errorId|rejectedWith)"/);
});

test("typecat check reports no page.* and no ui.* issue", (t) => {
  const kernel = path.join(root, ".i3cm-kernel");
  const typecat = path.join(kernel, "tools/typecat/typecat.mjs");
  if (!existsSync(typecat) || !existsSync(path.join(kernel, "tools/typecat/node_modules"))) {
    // in a CI run the check must run: a missing checkout fails there instead of being skipped
    if (process.env.CI || process.env.GITHUB_ACTIONS) assert.fail("no kernel checkout with typecat in .i3cm-kernel");
    t.skip("no kernel checkout with typecat in .i3cm-kernel");
    return;
  }
  // the packages of the required modules: as the CI names them, else those fetched into .deps
  const deps = [];
  const args = process.env.RUNNER_TEMP ? path.join(process.env.RUNNER_TEMP, "module-args") : null;
  if (args && existsSync(args)) deps.push(...readFileSync(args, "utf8").split("\n").filter(Boolean));
  else if (existsSync(path.join(root, ".deps"))) deps.push(...readdirSync(path.join(root, ".deps")).filter((f) => f.endsWith(".tar.gz")).map((f) => path.join(root, ".deps", f)));
  let out;
  try {
    out = execFileSync("node", [typecat, "check", path.join(kernel, "types"), "--module", root, ...deps.flatMap((d) => ["--module", d]), "--server", "none"], { encoding: "utf8" });
  } catch (e) {
    out = e.stdout;
  }
  const issues = JSON.parse(out).issues ?? [];
  const found = issues.filter((i) => /^(page|ui)\./.test(i.error_id)).map((i) => `${i.error_id}: ${i.description}`);
  assert.deepEqual(found, []);
});

/** The hooks of module.ts as written, one line each. */
function hookLines() {
  const code = stripComments(moduleTs);
  const m = /^export\s+const\s+hooks\b[\s\S]*?\n\];/m.exec(code);
  assert.ok(m, "module.ts declares hooks");
  return [...m[0].matchAll(/\{\s*type:[^\n]*?op:\s*"(\w+)"\s*\}/g)].map((x) => ({ line: x[0].replace(/\s+/g, " "), op: x[1] }));
}

test("hooks: no phase commit, no freeze guard, the checks at the end of the transaction, every hook operation hookOnly", () => {
  const hooks = hookLines();
  assert.ok(hooks.length > 0);
  assert.ok(hooks.every((h) => !h.line.includes('phase: "commit"')), "no hook of phase commit");
  const ops = new Set(hooks.map((h) => h.op));
  assert.ok(!ops.has("guardFreeze"), "no guardFreeze");
  // the kernel lets a frozen object be deleted as a whole (0.13.0-alpha.2): the module guards
  // published editions and proofs itself
  for (const [type, op] of [["tpl:Edition", "guardEditionDelete"], ["tpl:Template", "guardTemplateDelete"]])
    assert.ok(hooks.some((h) => h.op === op && h.line.includes(`type: "${type}"`) && h.line.includes('on: "delete"') && h.line.includes('phase: "before"')), `${op} before deleting ${type}`);
  assert.ok(hooks.some((h) => h.op === "guardEditionDelete" && h.line.includes('type: "tpl:Edition"') && h.line.includes('on: "hide"') && h.line.includes('phase: "before"')), "guardEditionDelete before hiding an edition");
  // the kernel deletes an asset with its edition without its hooks: no series, edition, run or
  // rendering becomes an asset, before the write (a delete in the same order skips the end checks)
  for (const on of ['on: "attach"', 'on: "link", end: "edition"', 'on: "link", end: "template"'])
    assert.ok(hooks.some((h) => h.op === "guardAsset" && h.line.includes('type: "tpl:Asset"') && h.line.includes(on) && h.line.includes('phase: "before"')), `guardAsset before ${on} of tpl:Asset`);
  for (const [type, op] of [["tpl:Rendering", "checkRendering"], ["tpl:Edition", "checkEdition"], ["tpl:Template", "checkTemplate"], ["tpl:Edition", "checkTemplate"], ["tpl:Run", "checkRun"], ["tpl:Asset", "checkAsset"]]) {
    assert.ok(hooks.some((h) => h.op === op && h.line.includes(`type: "${type}"`) && h.line.includes('phase: "transaction"')), `${op} on ${type} at the end of the transaction`);
  }
  const code = stripComments(moduleTs);
  for (const op of ops) assert.ok(code.includes(`{ name: "${op}", hookOnly: true, impersonates: ["system"] }`), `operation ${op} runs only as a hook`);
  // the operations of 0.4 that are gone
  assert.ok(!code.includes('{ name: "fail"'), "no operation fail");
  assert.doesNotMatch(code, /placements/, "no placement rule");
  assert.doesNotMatch(code, /"tpl\/active"/, "no room tpl/active");
});

test("only the keeper deletes tpl:Rendering or freezes tpl:Edition; runner and producer as declared", () => {
  const all = profiles();
  for (const p of all.filter((x) => x.name !== "keeper")) {
    for (const r of p.rows) {
      const del = /"delete"/.test(r) && /"tpl:Rendering"/.test(r);
      const freeze = /"freeze"/.test(r) && /"tpl:Edition"/.test(r);
      assert.ok(!del && !freeze, `${p.name}: ${r}`);
    }
  }
  const by = (n) => all.find((p) => p.name === n);
  assert.equal(by("runner").assign, "person");
  assert.equal(by("producer").assign, "account");
  assert.deepEqual(by("user").rows, ['{ sign: "+", art: ["read"], types: ["tpl:Template", "tpl:Edition", "tpl:Asset", "tpl:Retired"], room: "tpl" }']);
});

test("the drone profiles hold no write right and lock through their marker type", () => {
  const code = stripComments(moduleTs);
  const all = profiles();
  const by = (n) => all.find((p) => p.name === n);
  for (const name of ["renderer", "producer"]) {
    for (const r of by(name).rows) assert.doesNotMatch(r, /"write"/, `${name}: ${r}`);
  }
  assert.ok(by("renderer").rows.some((r) => /"create"/.test(r) && /"tpl:Attempt"/.test(r)));
  assert.ok(by("producer").rows.some((r) => /"create"/.test(r) && /"tpl:RunAttempt"/.test(r)));
  assert.doesNotMatch(code, /guardRenderingWrite/);
  assert.match(code, /\{ type: "tpl:RunAttempt", on: "create", phase: "before", op: "guardMarker" \}/);
});
