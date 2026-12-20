# 0026 — Configuration type replaces settings

- Status: accepted (implemented on `main`, `tpl` 0.3.0-alpha.1)
- Date: 2026-12-20

## Context

In 0.2 the tenant's allow-list of data operations was the attribute `dataOperations` of
`tpl:Settings`. A tenant could have several settings objects, and the module joined their lists.
The kernel now knows a module's configuration by a type that extends `base:ModuleConfig`: one
object per tenant, which the kernel serves and which a generic administration view of a later
kernel will edit. The kernel does not change the supertype of a type that has objects.

## Decision

1. The new type `tpl:Config` extends `base:ModuleConfig` and has the attribute `dataOperations`.
   One object per tenant, in the room `tpl`, kept by the profile `tpl:admin`.
2. The module declares no key for it: the kernel derives the configuration type from the
   supertype.
3. `tpl:Settings` stays declared until 0.4 and is only read. The step `config` of `upgradeStock`
   writes the union of all settings lists, in a stable order and without duplicates, into the one
   `tpl:Config` (creating it or updating it) and deletes the settings objects, in one order.
4. Until that step has run, `request` and `startRun` read the allowed data operations from
   `tpl:Config` and from the remaining `tpl:Settings`. No permission is lost between the install
   and the upgrade of the stock.
5. Whoever may create `tpl:Config` in the room `tpl` may call `upgradeStock`.

## Alternatives considered

- **Make `tpl:Settings` itself the configuration type:** the kernel refuses a changed supertype
  for a type with objects.
- **Keep both for good:** two places for one list.
- **Move the settings in a lifecycle hook:** holds the new version back in the tenant until it is
  done ([0022](0022-the-stock-moves-by-an-operation.md)).

## Consequences

- In a new tenant there is no `tpl:Config` until an administrator creates it; without it no data
  operation is allowed, as before without settings.
- If two calls of `upgradeStock` create the configuration at the same moment, the second fails
  with the kernel's `config.exists` and writes nothing. Repeated, it finds the object.
- Assignments of `tpl:admin` stay valid; the profile now names `tpl:Config`.
