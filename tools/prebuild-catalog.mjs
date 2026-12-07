// Writes the catalog the stateful test host reads (ops/logic/src/tests/fixtures/catalog-prebuild.json)
// from i3cm/module.ts, in the shape the kernel's typecat writes for a module, limited to the
// fields the test host reads. Used only until the kernel's typecat knows placement rules; then
// typecat writes the catalog and this script goes.
//
//   node --experimental-strip-types tools/prebuild-catalog.mjs          write the file
//   node --experimental-strip-types tools/prebuild-catalog.mjs --check  fail if the file differs
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const out = join(root, "ops/logic/src/tests/fixtures/catalog-prebuild.json");
const m = await import(join(root, "i3cm/module.ts"));

const ns = m.module.name;
const q = (name) => (name.includes(":") ? name : `${ns}:${name}`);
const operations = m.operations ?? [];

const catalog = {
  format: "prebuild",
  modules: [
    {
      name: ns,
      version: m.module.version,
      requires: m.module.requires ?? [],
      rooms: m.rooms ?? [],
      profiles: (m.profiles ?? []).map((p) => ({
        name: q(p.name),
        includes: (p.includes ?? []).map(q),
        rights: p.rights.map((r) => {
          const row = { sign: r.sign, art: r.art, types: r.types, room: r.room };
          if (r.when !== undefined) row.when = r.when;
          return row;
        }),
      })),
      carriers: (m.carriers ?? []).map((c) => ({ name: q(c.name), profiles: c.profiles.map(q) })),
      operations: operations.map((o) => {
        const op = { name: o.name, impersonates: (o.impersonates ?? []).map(q) };
        if (o.hookOnly) op.hookOnly = true;
        return op;
      }),
      hooks: (m.hooks ?? []).map((h) => {
        const hook = {};
        if (h.type !== undefined) hook.type = h.type;
        hook.on = h.on;
        hook.phase = h.phase ?? "after";
        hook.op = h.op;
        return hook;
      }),
      placements: m.placements ?? [],
      filters: Object.fromEntries(
        Object.entries(m.filters ?? {}).map(([k, f]) => [q(k), { type: f.type, where: f.where }]),
      ),
    },
  ],
};

const text = JSON.stringify(catalog, null, 2) + "\n";
if (process.argv.includes("--check")) {
  let current = "";
  try {
    current = readFileSync(out, "utf8");
  } catch {
    // missing file: differs
  }
  if (current !== text) {
    console.error(
      "catalog-prebuild.json is out of date with i3cm/module.ts: run node --experimental-strip-types tools/prebuild-catalog.mjs",
    );
    process.exit(1);
  }
  console.log("catalog-prebuild.json is up to date");
} else {
  writeFileSync(out, text);
  console.log(`wrote ${out}`);
}
