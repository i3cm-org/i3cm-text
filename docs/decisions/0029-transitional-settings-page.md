# 0029 — A transitional settings page for the module's configuration

- Status: accepted (`tpl` 0.3.0-alpha.2), until the kernel's shared settings page shows a
  module's configuration to whoever may write it
- Date: 2026-12-20

## Context

`tpl:Config` (`extends base:ModuleConfig`) holds the data operations templates may call. The
kernel plans a shared settings page for each module's configuration, at the level
`tenantadmin`, which a module administrator without tenant administration would not reach. It is
not built. Without a page the configuration is kept through the object API.

## Decision

1. Until the shared page exists for whoever may write a configuration, the module brings its
   own page `config`, "Template settings", at the level `moduleadmin`, listed for whoever may
   write `tpl:Config` in the room `tpl`.
2. The page edits `dataOperations`, one operation `ns:name` per line, with the warning that a data
   operation runs with the rights of whoever asks for a document.
3. It writes with its own order: an `update` against the version read, or a `create` of
   `tpl:Config` (only that type; `base:ModuleConfig` follows from `extends`) in the room `tpl`.
   When someone else wrote meanwhile (`version.changed`, `config.exists`), it shows that state
   and keeps the input.
4. The changelog marks the page as transitional; it goes when the shared page shows a module's
   configuration to whoever may write it.

## Alternatives considered

- **Wait for the shared page:** the configuration would stay an API matter for module
  administrators for at least one more kernel version.
- **A page at the level `tenantadmin`:** it would shut out `tpl:admin`.

## Consequences

- One more page to drop later; its removal is noted in the changelog.
- No new right: the page uses the rights `tpl:admin` has.
