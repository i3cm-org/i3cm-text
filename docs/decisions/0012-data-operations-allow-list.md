# 0012 — Data operations only from a tenant allow-list

- Status: accepted (recorded from the implementation)
- Recorded: 2026-12-05

## Context

A template's data rule can call an operation of another module to compute the data (an invoice
with its lines and totals). That operation runs with the rights of the person who asks for the
document, and the template's author chooses it. The module cannot tell what an operation does.

## Decision

1. A data rule may name only operations of other modules whose names end in `Data` (`ns:…Data`).
2. The operation must be listed in `dataOperations` of the tenant's `tpl:Settings`, kept by the
   profile `tpl:admin`. Without settings no data operation is allowed.
3. The list is read at each request by the module's carrier.

## Alternatives considered

- **Any operation:** an author could make requesters run arbitrary operations.
- **A fixed list in the module:** the module does not know other modules' operations.

## Consequences

The tenant decides which operations are fit to run with requesters' rights. The naming rule is a
convention for modules that provide data.

Since 0.3: the list is `dataOperations` of the one `tpl:Config` instead of `tpl:Settings`. See
[0026](0026-configuration-type-replaces-settings.md).
