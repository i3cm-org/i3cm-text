# 0032 — The job type of 0.2 goes once no tenant holds a job

- Status: accepted (`tpl` 0.4.0-alpha.1; the removal itself is for a later version)
- Date: 2026-12-24

## Context

Version 0.3 replaced the job queue of 0.2 by a part type on the document
([0023](0023-part-type-on-the-document-instead-of-a-job-queue.md)). The types `tpl:Job` and
`tpl:Settings` stayed declared so that `upgradeStock` could read the stock of 0.2 and take it
apart. The kernel refuses a package that removes a type while objects of it exist. Some jobs
cannot be taken apart by the operation: a frozen job, one locked, one protected by a link of
someone else, one marked as failed.

## Decision

1. `tpl:Job` and `tpl:Settings` stay declared in 0.4.
2. The last answer of `upgradeStock` says whether the tenant still holds jobs: `jobs.left`,
   `jobs.frozen`, `jobs.marked` (counted up to 1000, `jobs.more` beyond) and `jobType`
   (`"free"` when all three are 0, else `"held"`).
3. The mark of a frozen job says in its task's subject that it holds the type `tpl:Job`, so that
   whoever froze it knows why it must be unfrozen.
4. A later version removes the types. An instance updates to it only when every tenant answers
   `jobType: "free"`.

Note (`tpl` 0.5.0-alpha.2): since kernel 0.13.0-alpha.2 a frozen object may be deleted as a whole,
so a frozen job is taken apart like any other and point 3 no longer applies; its mark no longer
names the type. `jobs.frozen` stays in the answer as a part of `jobs.left`.

## Alternatives considered

- **Remove the types in 0.4:** a tenant with a frozen or marked job could not update at all.
- **Delete frozen jobs by force:** module code cannot unfreeze, and freezing is a decision of the
  tenant.
- **Keep the types for good:** they stay in the catalog and in every reader's view without
  purpose.

## Consequences

- Operators read `jobType` of every tenant before the version without `tpl:Job`.
- A tenant on 0.2 goes through 0.3 or 0.4 first; the later version can no longer take jobs apart.
