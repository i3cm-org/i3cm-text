# 0010 — Jobs record a template hash, not the object version

- Status: superseded by [0034](0034-the-requester-names-the-edition.md) in `tpl` 0.5.0-alpha.1
- Recorded: 2026-12-05

## Context

A job is rendered later by a drone. The template may change in between. A document must be made
from the template as it was requested, or not at all. The kernel moves an object's version also
when a job is linked to it, so the version would change with every request.

## Decision

1. A job records `templateHash`: the SHA-256 of a fixed text listing the checksum of the template
   file, the attributes that decide rendering (`engine`, `output`, `pdfRoute`, `pdfStandard`,
   `locale`, and `eInvoice` when set) and each asset's name and checksum.
2. `jobInput` and `store` recompute it; a difference gives `tpl.template_changed` and the job
   fails.
3. Unset attributes count as their defaults, and the text has a version line, so the hash is
   stable across equivalent spellings and attribute additions.

## Alternatives considered

- **The object version:** changes on every link.
- **A copy of the template per job:** more storage for every job; not needed to guarantee the
  outcome.

## Consequences

Renaming, retiring or editing texts, title pattern or data rule does not fail open jobs. A real
change does, and the document must be asked for again. The hash is also recorded on
`tpl:Generated`, so a document shows which template state made it.

Since 0.3: the hash is recorded in `tpl:Rendering` on the document instead of on a job, and
`renderInput` (the former `jobInput`) and `store` recompute it. `retry` takes the template as it
is then and records its new hash. See
[0023](0023-part-type-on-the-document-instead-of-a-job-queue.md).

Since 0.5: a document names the edition it is made from, and editions are frozen
([0033](0033-a-template-is-a-series-with-frozen-editions.md),
[0034](0034-the-requester-names-the-edition.md)). The hash stays only as `legacyHash` on edition 1
of a series brought over by `upgradeStock`, so that documents of 0.4 find their edition.
