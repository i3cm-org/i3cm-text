# 0034 — The requester names the edition, and a hook checks it

- Status: accepted (`tpl` 0.5.0-alpha.1); supersedes [0010](0010-template-hash.md)
- Date: 2026-12-24

## Context

Since 0.4 the caller creates the document it asks for with its own rights
([0031](0031-documents-created-with-the-callers-rights.md)), and other modules may create it in an
order of their own. Up to 0.4 a document recorded a template hash, and the drone's operations
compared it with the template as it was then
([0010](0010-template-hash.md)). With frozen editions
([0033](0033-a-template-is-a-series-with-frozen-editions.md)) the state a document is made from has
an id of its own.

## Decision

1. `tpl:Rendering` links the **edition** it is made from. `request` and `startRun` take the edition
   in force; whoever creates a document past them sets `edition` to it.
2. The transaction hook `checkRendering` checks every new rendering at the end of the order: the
   series is brought over, not retired and has an edition in force, and the edition named is that
   one (`tpl.edition_not_current`); worker, requester and data as before.
3. Any later change to a waiting document is checked only on its invariants: one series, one
   frozen edition of that series. A new edition or a retired series never breaks a waiting
   document or a later, unrelated order on it.
4. `renderInput` and `store` read the edition by its id; `tpl:Generated` links it. The template
   hash goes; `tpl.template_changed` remains only for documents of 0.4.

## Alternatives considered

- **The module sets the edition after the caller's order:** a second order of the carrier for every
  request, and a window in which the document names none.
- **Check only in `renderInput`, as with the hash:** the error would show at the drone, after the
  document was created.
- **Keep the hash next to the edition:** a second answer to the same question.

## Consequences

- A request that races a publication is refused with `tpl.edition_not_current`; asking again takes
  the new edition.
- A rendering is made from exactly what was in force at the request; `retry` can choose `same`,
  `current` or another published edition.
