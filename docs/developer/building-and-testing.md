# Building and testing

The repository holds four Cargo projects with their own lock files and a module definition:

| Directory | Crate | Target |
|---|---|---|
| `.` | `i3cm-templates` (library, examples, tests) | native |
| `worker/` | worker `templates` | `wasm32-wasip2` |
| `worker-office/` | worker `templates-office` | `wasm32-wasip2` |
| `worker-latex/` | worker `templates-latex` | `wasm32-wasip2` |
| `ops/` | workspace: `tpl-logic` (logic, native tests), `tpl-ops` (component) | `wasm32-wasip2` for `tpl-ops` |
| `i3cm/` | types, profiles, filters, aspects, pages, display texts (TypeScript); browser code in `i3cm/ui/` | compiled by the kernel's `typecat` |
| `test/` | Node tests of the declaration and of the browser components | Node 22.6 or later |
| `tools/worker-bench/` | runs a worker under wasmtime with a memory cap and measures | native |
| `tools/einvoice-check/` | validates Factur-X XML against XSD and Schematron (Python) | — |

Requirements: Rust stable with the target `wasm32-wasip2` (`rustup target add wasm32-wasip2`), and
for packing and type checks Node 22 and a checkout of
[i3cm-base](https://github.com/i3cm-org/i3cm-base) at the tag the module is built against
(`v0.13.0-beta.5`, the module's `minKernel`; its `kernelFeatures` are `failures`,
`module-transactions`, `blockers`, `clone` and `query-room`; the component's copy of the module interface is in
`ops/wit/`, the kernel's of `v0.13.0-beta.1`, a subset of the one at `v0.13.0-beta.5`), and the published packages of the modules it
requires: `dms` 0.7.0-alpha.15 (`dms-0.7.0-alpha.15.tar.gz` from the releases of i3cm-dms) and
`tasks` 0.8.0-alpha.3 (`tasks-0.8.0-alpha.3.tar.gz` from the releases of i3cm-tasks).

## Library

```sh
cargo test
cargo run --release --example render -- \
  examples/typst/invoice.typ examples/data/invoice.json /tmp/out.pdf examples/assets/logo.png
cargo run --release --features docx-pdf --example render -- \
  examples/docx/invoice.docx examples/data/invoice.json /tmp/out.pdf examples/assets/logo.png
```

Features: `bundled-fonts` (default; Typst's fonts compiled in) and `docx-pdf` (off; DOCX to PDF
through `office2pdf`). The DOCX examples are generated with
`cargo run --example build_docx_templates` so that they stay reproducible.

Tests by engine: `tests/typst.rs`, `tests/docx.rs`, `tests/odt.rs`, `tests/latex.rs`,
`tests/einvoice.rs`. [SECURITY.md](../../SECURITY.md) names the test behind every protection.

## Workers

```sh
cd worker && cargo build --release --target wasm32-wasip2
# target/wasm32-wasip2/release/i3cm_worker_templates.wasm
cd worker-office && cargo build --release --target wasm32-wasip2 && cargo test
cd worker-latex && cargo build --release --target wasm32-wasip2 && cargo test
```

| Build of `templates` | Flags | Size | gzip |
|---|---|---|---|
| default, with bundled fonts | none | 37 MB | 15 MB |
| without bundled fonts | `--no-default-features` | 28 MB | 9 MB |
| with DOCX to PDF | `--features docx-pdf` | 47 MB | 18.5 MB |

The office and LaTeX workers use the library without default features. Their tests run natively
against a fake tool host; no test in this repository runs LibreOffice or TeX.

Pack a worker with the kernel's packer (sign with `--key` for production):

```sh
node <kernel checkout>/tools/typecat/pack.mjs worker worker-office \
  --wasm worker-office/target/wasm32-wasip2/release/i3cm_worker_templates_office.wasm \
  --out <dir>
```

## Module

```sh
cd ops
cargo build --release --target wasm32-wasip2 -p tpl-ops
# target/wasm32-wasip2/release/tpl_ops.wasm
cd ..
node <kernel checkout>/tools/typecat/typecat.mjs <kernel checkout>/types \
  --module dms-0.7.0-alpha.15.tar.gz --module tasks-0.8.0-alpha.3.tar.gz --module . \
  --out /tmp/tpl-catalog.json
cd ops && TPL_CATALOG=/tmp/tpl-catalog.json cargo test -p tpl-logic
```

The tests of `tpl-logic` run without a kernel (`ops/logic/src/tests/`). A fake `Host` serves
prepared objects and records the orders. `World` is a stateful model of the kernel's rooms,
placements, assignments, rights by part, frozen objects, part types and their texts and links,
locks, orders checked on their end state, hooks and transactions without savepoints, explicit
transactions of module code with their pending state and locks, locks by filter; it reads the
module's catalog, as the kernel's `typecat` writes it, from the file `TPL_CATALOG` names and
fails every test that builds it when the variable or the file is missing. Profiles of other
modules come from `fixtures/foreign-profiles.json`. That fixture also carries, in the catalog's
shape, the mark of a requesting module: the part type `fibu:Unsent` (requires `dms:Document`,
reference `fibu:Unsent.recipient`), its filter `fibu:unsentMade`
(`channel.exists() and generatedAt.exists()`), and the test profiles `test:marker` (rights on the
mark) and `test:renderingKeeper` (`write` and `delete` on `tpl:Rendering`; for the tests only:
no real profile but the carrier's may hold `delete` on `tpl:Rendering`).

`World` follows the kernel in these points as well: filters with `exists()` and `empty()` and
attributes of attachable part types by their name (only where the reader may read that part);
`may(room, "create@A+B")` for several types; links and texts on an object created in the same
order need no `write`; attaching a type asks only for `create` on it; frozen objects and
`@noFreeze` (`object.no_freeze`); `hold`; content tickets; hooks of the phases `before`,
`transaction` (at the end of the whole open order of an operation, once per page of changed
objects, with `changed` and `by`) and `after` (on attach and detach); hooks get read-only handles
(a write answers `module.read_only`); views name the identity that created an object
(`created_by`); references protect their target as in kernel 0.13.0-beta.1: links that live
objects outside the deleted set hold to a deleted object refuse the whole operation at its end
with `object.referenced`, and `blockers` answers the same as a trial without failing
(`fail_blockers` prepares an error such as `blockers.unavailable` for an id); with
`deleted_views` on, `get` of an object the running operation deleted answers its view from
before the operation, marked `deleted`, as kernel 0.13.0-beta.2 does; `clone` takes
over types, values, texts, content, the links held and the parts, leaves out what the catalog
marks (`@noClone`, `@notClonable`, facets marked `@noFreeze` or named by a filter), links only the
clone to its source (`clonedFrom`, which `unlink` ends with `write` on the clone; `link` on it is
`reference.kernel_managed`), hangs cloned parts at the clone of their whole without taking
`@partOf` links over, takes over only the texts of the types taken over, counts what the
caller cannot read one by one (a part readable through its whole counts as readable), checks
required values of the cloned objects on the end state (`value.required`), runs the `create`
hooks with `clonedFrom`, and answers `cloned` with `omitted`. Its handles go through `Live`,
as the component wraps the kernel's connections.

**The failure path.** `World::fail` is the kernel's `POST /v1/objects/{id}/fail`: it asks the
reporter for `write` on the processing type, counts the attempt, sets the waiting time and attaches
the failure type (`tpl:RenderingFailure`, `tpl:RunPendingFailure`) at the third attempt or on
`final`; the drones' locks leave out objects with an open failure or in their waiting time.
`World::resolve` is the failure list: retry takes the failure off, discard takes the failure and
the processing type off, each followed by the module's `after` hooks. `World::transaction` runs
several operations in one transaction, as a drone's step does.

Test groups (files in `ops/logic/src/tests/`):

| File | Covers |
|---|---|
| `flow.rs` | the operations against the fake `Host`: data rules, given data, titles, hashes, worker choice, the drone's operations |
| `spec.rs` | documents end to end against `World`: request with the edition in force, drone, the kernel's failure count and the task, the failure list, `state`, `retry`, `discard`, `runState`, freezing, every row of `tpl:keeper` |
| `blocked.rs` | deleting while live references protect their target: the batch split over a scripted `blockers`, `discard` leaving out held documents, the module's own links released in the same order, the kernel's refusal at the end of an order, `discardDraft` refused with `tpl.referenced` |
| `clones.rs` | copies by the kernel's `clone`: `draft`, `proof` and `cloneAsNew` with their assets and the link `clonedFrom`, the source expected as it was read (`unsettled` writes an object after every read), an edition or asset with a task copied part by part, `write` needed to end `clonedFrom`, clones made past the module held to the rules of an edition, types that cannot be cloned, facets a clone of a document leaves out, `tpl.copy_incomplete` |
| `editions.rs` | series and editions: `draft`, `check`, `publish`, `discardDraft`, `retire`, `revive`, `proof`, `cloneAsNew`, and the transaction hooks `checkEdition` and `checkTemplate` against writes made directly through the API |
| `runs.rs` | batch runs: `startRun` (selection over several calls, a lost answer), `stepRun` (phases `check` and `create`, portions, a step repeated), the kernel's count of failed steps, `retryRun`, `cancelRun`, `runState`, the hooks on runs, the mark on every document |
| `own_rights.rs` | the caller's order of `request`, `tpl:issuer`, `room`, `data`, the mark of a requesting module and its filter, the hooks `guardRendering` and `checkRendering`, a rendering attached by hand by an account the tenant gave `write` on it, `discard` with the carrier or the caller |
| `live.rs` | objects deleted earlier in the same order: a view marked `deleted` read as `object.not_found` (404), and with `deleted_views` the hooks of a failure and `retry` and `discard` on a document deleted earlier in the order |
| `failure_state.rs` | the kernel's failure types are read only in `parts.rs` (one test scans the other sources) |
| `rooms.rs` | the target room, the request rooms of 0.4, the declaration of hooks and profiles |
| `upgrade.rs` | `upgradeStock`: every step (also `activeAssignments`, `templates`, `documents`, `openRuns`, `activeRoom`), marks, budgets, the report and the form of `next` |
| `transactions.rs` | the test host's explicit transactions of module code (pending state, errors that leave the open order alone, locks, dry runs, the count of objects, hooks at the end) and `fail` from module code |
| `catalog.rs`, `world.rs`, `world_tx.rs` | the test host: the catalog as `typecat` writes it, and the model of the kernel (`world_tx.rs`: transactions and locks by filter) |

The Node test `test/module.test.mjs` also checks the declaration of the profiles, the hooks and the
pages.

Check the module against the kernel's types and pack it:

```sh
node <kernel checkout>/tools/typecat/typecat.mjs check <kernel checkout>/types \
  --module dms-0.7.0-alpha.15.tar.gz --module tasks-0.8.0-alpha.3.tar.gz --module . --server none
node <kernel checkout>/tools/typecat/pack.mjs <kernel checkout>/types . \
  --wasm ops/target/wasm32-wasip2/release/tpl_ops.wasm \
  --version <x.y.z> --out <dir> \
  --module dms-0.7.0-alpha.15.tar.gz --module tasks-0.8.0-alpha.3.tar.gz
```

## Pages and browser components

`test/` holds the Node tests of the module's browser side; `tests/` holds the Rust tests of the
library. Two kinds:

- `test/module.test.mjs` reads `i3cm/module.ts`, `i3cm/ui/tpl.html`, the aspects and the `.ftl`
  files as text: the declared pages, one template per page, the keys of the node templates, the
  texts. With a kernel checkout in `.i3cm-kernel` (as in the CI) it also runs `typecat check` and
  expects no `page.*` and no `ui.*` issue; without one it skips that check locally and fails in a
  CI run (`CI` or `GITHUB_ACTIONS` set).
- `test/ui/*.test.mjs` test the components against the minimal DOM of the frame
  (`ui/lib/testing.js` of the kernel checkout) and a fake `api`. `test/ui/frame-hook.mjs`
  registers `test/ui/frame-resolve.mjs`, which resolves `@i3cm/ui` to the frame's `ui/` named by
  `I3CM_FRAME_UI`; `test/ui/helpers.mjs` adds what that DOM lacks (events with a target, the text
  of a subtree, focus), and its fake `api` checks every path as the frame's `api` does. Without
  `I3CM_FRAME_UI` the tests fail rather than being skipped.

```sh
node --test test/module.test.mjs
I3CM_FRAME_UI=<kernel checkout>/ui \
  node --experimental-strip-types --import ./test/ui/frame-hook.mjs --test test/ui/*.test.mjs
```

Node 22.6 or later is needed (`--experimental-strip-types`). The components themselves are
checked by `typecat check` (`ui.compile_error`: strict TypeScript against the DOM and the
declarations of `@i3cm/ui`; `ui.import`, `ui.tag_name`). How the pages are built:
[pages.md](pages.md).

## Continuous integration

`.github/workflows/ci.yml` runs on every push (and by hand) through the organisation's shared
workflow pinned to a commit, against the kernel tag `v0.13.0-beta.5`, on GitHub-hosted runners:

1. `cargo fmt --check` in `ops/`, the library and the three workers;
2. `typecat check` of the module against the kernel's types and the packages of `dms`
   0.7.0-alpha.15 and `tasks` 0.8.0-alpha.3 (`module-deps`, each checked by its SHA-256);
3. `cargo clippy -D warnings` and the build of the component for `wasm32-wasip2`;
4. `typecat` writes the catalog, then the Node tests (`test/module.test.mjs`, then
   `test/ui/*.test.mjs` with `I3CM_FRAME_UI` set to the kernel checkout's `ui/`), then
   `cargo test --locked` for `tpl-logic` (with `TPL_CATALOG`), and clippy and tests for the
   library and the three workers.

On a tag `v<x.y.z>` (the version of the `ops` crates must be the same) the workflow packs the
module, unsigned; the job `release` then signs the package with the organisation's key, attaches
it to the tag's release and uploads it to the registry. The workers are not part of the module
package.

## Tests beyond CI

- **External e-invoice validation** (`#[ignore]`): set `I3CM_EINVOICE_CHECK` to a command such as
  `python3 tools/einvoice-check/check.py --xsd-root <dir> --xslt <xslt>` and run
  `cargo test --test einvoice -- --ignored`. It checks nine invoice cases in both profiles.
- **End to end:** the module was tested against a running kernel with drones: Typst to PDF, DOCX,
  DOCX to PDF through LibreOffice, and LaTeX to PDF through TeX Live. The ODT paths are covered by
  native tests only.
- **PDF/A:** sample outputs were checked with Mustang-CLI 2.26.0 (veraPDF and the Factur-X and
  EN 16931 Schematron); see [README.md, Validating the PDF](../../README.md#validating-the-pdf).

## Rules for changes

- Typst, `typst-layout` and `typst-pdf` are pinned to exactly 0.15.1. The e-invoice
  post-processing depends on the PDF layout Typst writes; a change of the pin needs the e-invoice
  tests and a look at the post-processing.
- Every protection in [SECURITY.md](../../SECURITY.md) has a test; a new one gets one.
- Product code depends only on the kernel repository, pinned to a tag or commit.
