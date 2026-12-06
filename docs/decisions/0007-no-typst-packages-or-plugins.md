# 0007 — No Typst packages or plugins in tenant templates

- Status: accepted (implemented on `main`)
- Recorded: 2026-12-05

## Context

Tenants write templates. Typst can import packages from a registry and call WebAssembly plugins.
A template from a tenant must not run code of its own choosing or fetch anything.

## Decision

1. The Typst engine's world serves only the template, the data, the helper module and the assets
   passed in. A package import (`@preview/…`) fails.
2. `plugin` is removed from the standard library; as a second layer, assets that are WebAssembly
   are refused and files ending in `.wasm` cannot be read.

## Alternatives considered

- **Allow vetted packages:** needs a registry, review and updates; deferred. Delivering base
  templates as packages from modules is an idea, not part of this decision.

## Consequences

Templates are self-contained. Anything a template needs comes as an asset. Templates written for
public Typst packages need rewriting.
