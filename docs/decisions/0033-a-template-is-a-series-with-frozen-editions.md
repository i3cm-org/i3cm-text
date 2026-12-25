# 0033 — A template is a series with frozen editions

- Status: accepted (`tpl` 0.5.0-alpha.1, kernel 0.13.0-alpha.1)
- Date: 2026-12-24

## Context

Up to 0.4 a template was one object with a status (`draft`, `active`, `retired`). An author changed
the file or an asset in place, and every document still waiting for that template failed with
`tpl.template_changed`; a steward had to retry it with the new state. Which state of the template
made a document showed only as a hash. The room `tpl/active` and a placement rule existed only to
show users the active templates, and a template placed there by hand stayed readable whatever its
status. Authors could ask for documents from a draft, so a test document and a real one were made
the same way.

The kernel freezes objects: a frozen object and its parts never change again.

## Decision

1. A template is a **series** (`tpl:Template`): what it is for (`name`, `kind`, `purpose`,
   `forType`) and which edition is in force (`current`). It is never frozen.
2. An **edition** (`tpl:Edition`) holds the file, the technique, the data rule, the title pattern
   and, as parts, the assets. A series has at most one draft. Publishing numbers the draft
   (highest number + 1), freezes it and makes it `current`.
3. **Only the module's carrier freezes an edition**, in `publish` (and `proof`), in one order that
   first holds the series. `tpl:author` has no `freeze` right; the transaction hook `checkEdition`
   refuses a freeze by anyone else (`tpl.publish_only`).
4. The status attribute and the room `tpl/active` go. A series that is no longer offered carries
   the part type `tpl:Retired`. `tpl:user` acts where the tenant assigns it, at `tpl` or a room
   below it; its right names `tpl`, so an assignment at the root without a room acts at `tpl`.
5. An author tries a draft with `proof`: a frozen copy of the draft marked as a proof, never
   numbered, and a document made from it.
6. The transaction hooks `checkEdition` and `checkTemplate` hold writes made directly through the
   API to the same rules (one draft, numbers, `current`, `purpose` per room, asset names).

## Alternatives considered

- **Keep one object and version it with the kernel's version list:** a document would have to
  point to a version, which the kernel does not offer as a reference; the version also moves when a
  document is linked.
- **Copy the template onto every document:** storage for every document, and no way to say which
  documents came from the same state.
- **Let authors freeze:** a frozen draft without number or `current` would be a state no rule
  covers.

## Consequences

- A change counts only after publication; a waiting document is made from the edition that was in
  force when it was asked for.
- Users see drafts and retired series of their room; `request` uses only the edition in force.
- The stock moves per template ([0037](0037-the-stock-moves-per-template.md)).
- Editions lie in the room of their series; moving a series does not take them along.
- Two drafts can still arise when two orders create editions directly through the API at the same
  moment; the module's operations hold the series and are safe.
