# 0019 — The e-invoice (Factur-X) stays in the module

- Status: accepted, not yet built
- Date: 2026-12-05

## Context

The module already produces Factur-X invoices (PDF/A-3b with embedded XML, profiles EN16931 and BASIC).

## Decision

1. Factur-X stays a function of the module and is kept up to date.
2. The module offers it; it does not decide whether an invoice must carry one.

## Consequences

- The module that owns invoices decides when to request an e-invoice.
- Further payment helpers are ideas, not part of the next milestone.
