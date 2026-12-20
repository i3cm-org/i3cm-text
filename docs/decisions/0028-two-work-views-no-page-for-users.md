# 0028 — Two work views, no page for users

- Status: accepted (`tpl` 0.3.0-alpha.2)
- Date: 2026-12-20

## Context

The module had no pages. Authors kept templates through the object API and the generic tree; a
steward worked with a named filter and the operations. The frame (kernel 0.12.1 and later) lists
the pages a module declares, by level, for the callers its `requires` admits. Its building blocks
for pages (tree, kind list, signals, message bar) are planned, not built.

## Decision

1. Two pages at the level `work`: `main`, "Maintain templates", for whoever may write
   `tpl:Template` in the room `tpl`; `renderings`, "Handle failed documents", for holders of
   `tpl:steward`. The page for authors is `main`, which the link to the module opens.
2. The steward's page is listed through `requires: { profiles: ["steward"] }`, not `may`: the
   rights of `tpl:steward` name no room and act where it is assigned, and `may` checks one fixed
   room. `profiles` is visibility only; the list shows only what the caller reads, and guardians
   and tenant administrators see the page too, possibly empty. When the kernel checks a right at
   any room, the page changes to that.
3. No page for users and for whoever asked for a document. They follow their documents in the
   lists of `dms` and through `tpl:state`; a tab on the document comes with the kernel's object
   tabs.
4. The pages use components of the module until the frame's building blocks exist: a list of
   templates by status, a list of failed documents with a selection of several and the
   operations `retry` and `discard` in pieces of 50, a component for the files of a template.
   The steward's list keeps its own component afterwards, as the tree offers no selection of
   several objects.
5. The steward's list shows only attributes of `tpl:Rendering`, never a display name or title
   of the document, and offers no `request`, which would read the data again with the
   steward's rights.

## Alternatives considered

- **Only the generic tree and filters:** an author could not give a template a file in the
  browser, and a steward could not end many documents at once.
- **`may` with a fixed room for the steward's page:** it would hold for nobody whose profile
  is assigned at a room of documents.
- **A page for users:** it would duplicate what `dms` lists, and the object tab is the place for
  the state of one document.

## Consequences

- The module has browser code and Node tests; `typecat` checks the code.
- Pages are visibility, not rights: every call is checked by the server.
- Guardians and tenant administrators see the steward's page until the kernel checks rights at
  any room.
