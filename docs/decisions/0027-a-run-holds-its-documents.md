# 0027 — A run holds its documents

- Status: accepted (`tpl` 0.3.0-alpha.1); superseded by [0036](0036-batch-runs-created-by-the-carrier.md) for runs of 0.5.0-alpha.1 and later
- Date: 2026-12-20

## Context

A run makes one document per object of a query. In 0.2 each job pointed to its run, and the run's
progress was counted from its jobs, which lay beside it in the requester's room. Without jobs the
documents lie in their target rooms, often rooms the owner of the run reads only in part, and many
of them are frozen once they are made (invoices). A link can be written on a frozen object only
if the end that holds the link lies at the other object.

## Decision

1. The reference `renderedDocuments` is declared on `tpl:Run` (not `documents`: every object has
   an end of that name, as the target of `dms:Document.concerns`); the run holds the link. The
   other end on the document is `templateRun`.
2. `startRun` links each document in the order that creates it, the same order that writes the
   run's `total` and `cursor` anyway. `store` and `fail` never touch the run.
3. The run keeps no counters besides `total`. The operation `runState` counts as the module's
   carrier over the end `renderedDocuments`: `open`, `failed`, `done` and, in the last answer,
   `gone` (documents the run counted that are linked no more). It is for whoever reads the run.
4. In the upgrade, a done job of 0.2 links its document to its run in this direction.

## Alternatives considered

- **An end on the document (`tpl:Generated.run`):** it cannot be written on a frozen document, so
  the upgrade would fail on every frozen result, or skip the link and let the run lose its
  finished invoices.
- **Link at `store`:** documents finishing at the same time would compete for the run's version.
- **Counters on the run, or counted in the aspect from references:** counters must be written at
  every `store` and `fail`; and the owner of the run does not read the renderings of documents in
  other rooms, so an aspect would show zeros.

## Consequences

- Progress is one call, in pages of at most 500 documents; the caller adds the pages up.
- Deleting a document of a run (`discard`) ends the link and gives the run a new version. A
  `startRun` of the same run at that moment answers `version.changed` and is repeated.
- The aspect `runs` shows the documents as a tab and no numbers.
- The end `jobs` of a run stays until 0.4, for the stock of 0.2.

## Since 0.5

Runs of this version are written by the carrier and worked off by the operations drone
([0036](0036-batch-runs-created-by-the-carrier.md)). Their documents point to the run
(`tpl:Rendering.run`, then `tpl:Generated.run`, written while the document is not frozen); the run
counts `created`. `runState` counts over both ends and over `renderedDocuments`, which runs of 0.4
keep.
