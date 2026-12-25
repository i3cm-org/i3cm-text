# Pages and browser components

The module's browser code lives in `i3cm/ui/`. The kernel's `typecat` translates each file into
an ES module of the package (`ui/tpl/*.js`); the frame loads `tpl.js` and the template file
`tpl.html`. What the pages offer is described in [MODULE.md, Pages](../../MODULE.md#pages).

## Files

| File | Content |
|---|---|
| `tpl.ts` | the entry; the only file that calls `customElements.define` |
| `tpl.html` | the templates of the pages `main`, `renderings` and `config` and of the nodes of the aspects `templates`, `renderings` and `runs` |
| `template-list.ts` | `<tpl-template-list>`, the page "Maintain templates": the series with their status and the number of the edition in force |
| `template-files.ts` | `<tpl-template-files>`, the file, texts and assets of an edition in its node (writable while it is a draft) |
| `failed-list.ts` | `<tpl-failed-list>`, the page "Handle failed documents" |
| `resolve.ts` | `<tpl-resolve>`, retry and discard of one document (through the kernel's failure list when the kernel holds its failure) |
| `run-progress.ts` | `<tpl-run-progress>`, the count of a run |
| `state.ts` | `<tpl-state>`, a state with its signal |
| `config.ts` | `<tpl-config>`, the transitional page "Template settings" |
| `signals.ts` | the signal classes, in one place |
| `common.ts` | calls with an idempotency key, error and result views, `locate`, the question, the download |

Each component is an exported class in a file of its own, so that tests import the classes
without defining tags twice. Components extend `I3cmElement` and import only `@i3cm/ui` and
their own files, with the extension `.ts`. Output goes through `el()` and text, never
`innerHTML`: names of templates come from users.

## Rules

- **Node addresses are not built by the module.** A node id is opaque. The node of an object in
  an aspect comes from `POST /v1/aspects/{aspect}/locate`, the last entry of the chain, and goes
  unchanged into `#a=<aspect>&n=<node>` or into `pageHref`. Where `locate` answers `null` or fails,
  `objectHref(id)` is the fallback. `locate` runs when the node is needed (a click, a row opened),
  never for a whole list in advance.
- **`context.node` is an object.** A component in a node template takes the node id from its
  field `node`; without it, it calls `locate` with `context.id`.
- **Node templates use the keys of the aspect**, not the attribute names of the type: in the
  aspect `renderings` `requested`, `worker`, `rejected`, `template`, `edition`; in `templates`
  at a series `name`, `kind`, `forType`, `purpose`, `current`, at an edition `number`, `engine`,
  `output`, `locale` and more. `context.attrs` carries the same keys.
- **The status of a series is derived**, not stored: `retired` when it carries `tpl:Retired`,
  `active` when it names an edition in force (`current`), else `draft`. A template of 0.4 not
  brought over yet shows its stored status.
- **Failed documents** come from the named filter `failedRenderings` (`failedAt` of the kernel's
  `tpl:RenderingFailure`); error id (the front of the failure's message) and attempts come from
  that failure. Such a document is retried or discarded through the kernel's failure list
  (`POST /v1/failures/{id}/tpl:Rendering/retry` or `discard`), which needs `delete` on the failure
  type at the root room; the module's `retry` and `discard` answer `tpl.kernel_resolves` for it.
  Documents of 0.4 failed before the update go through the module's operations as before.
- **Series commands are not buttons yet:** draft, check, publish, discard a draft, retire, revive,
  proof and copy as a new series are operations of the module (see
  [operations.md](operations.md)); the page lists the series and opens their nodes.
- **Files are read through `api()`** as a blob and handed to the browser; a plain link would not
  carry the token.
- **Messages stand in the page:** loading, empty and failure states, failures with
  `description` and `hint`. A question is an element in the page with "Yes" and "No", never
  `window.confirm`.
- While a call runs, the buttons that started it are locked. After a write a component calls
  `this.changed()`; the lists read again on `i3cm-changed`.
- **Signals:** `signals.ts` maps type, attribute and value to a signal class (`failed` →
  `error`, `draft` → `draft`, `retired` → `neutral`; the calm normal case has none).
  `<tpl-state>` and the group headings write `<base-signal key="<class>">text</base-signal>`;
  until the frame defines that element, the text inside shows.
- **Writing the template file** goes through an upload token and the order operation `content`
  (with `filename`, `mediaType`, `ticket` and `expectVersions`), the same way any client attaches
  content; `api()` passes the header `Authorization: Upload <token>` to the upload address.
- **The steward's list** pages the named filter with `after` until an empty page (the server
  leaves out unreadable objects after paging, so a short page is not the end) and reads the
  objects with `references: true` in batches of 50, the kernel's limit.

## What changes with later kernels

As the kernel's frame offers more:

- when the kernel checks a right at any room, the page `renderings` becomes visible through that
  right instead of the profile;
- when `@i3cm/ui` offers a message bar and a versioned save, messages go to the bar instead of
  the page, and `<tpl-config>` writes with that save;
- signals declared at the attributes (`<tpl-state>` and `signals.ts` go) and the task row that
  opens the steward's page follow as the kernel offers them. (The `work` pages carry icons from
  `i3cm/ui/icons/` since kernel 0.13.0-alpha.2 asks for them.)

With kernel 0.13:

- the page "Maintain templates" becomes the frame's tree of the aspect `templates`;
  `<tpl-template-list>` goes, the node template and `<tpl-template-files>` stay;
- links to templates open the object page;
- the page "Template settings" goes when the shared settings page shows a module's configuration
  to whoever may write it;
- a tab on `dms:Document` shows how far a document is.

The steward's list stays: the tree offers no selection of several objects.

## Tests

`test/module.test.mjs` and `test/ui/*.test.mjs`; see
[building-and-testing.md](building-and-testing.md#pages-and-browser-components).
