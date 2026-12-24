# 0030 — The right to request is separate from the right to read generated documents

- Status: accepted (`tpl` 0.4.0-alpha.1)
- Date: 2026-12-24

## Context

Since 0.4 the caller of `request` creates the document with its own rights, so it needs a right
to create `tpl:Rendering` where the document goes. A module that asks for documents (for example
to send them later) must also find its finished ones again: its drone looks for documents that
carry its mark and `tpl:Generated.generatedAt`. A filter can only name an attribute of a part the
reader may read.

The two needs belong to different accounts: whoever asks is a person, an agent or a module's
carrier; whoever looks for finished documents is a module's drone. A right to read
`tpl:Generated` where documents are made also shows template, hashes, engine and time of every
other document made there.

## Decision

1. The profile `tpl:issuer` has one row: `create` on `tpl:Rendering`, without a fixed room. It
   reads nothing. Asking needs it, besides `create` on `dms:Document` and reading the template.
2. The profile `tpl:generatedReader` has one row: `read` on `tpl:Generated`, without a fixed room.
   It is for the drone account of a module that looks for its finished documents.
3. Both act where the tenant assigns them. Neither includes the other, and neither includes
   `tpl:user`. Apart from the module's carrier, only `tpl:generatedReader` names
   `tpl:Generated`.

## Alternatives considered

- **One profile for both:** whoever may ask would read the making of every document in the room;
  a drone that only looks for documents could put new ones into the room.
- **Add the row to `tpl:user`:** every user would ask in every room where they may create a
  document, and taking the right away would take templates away too.
- **Read `tpl:Generated` with `tpl:issuer`:** see the first point; asking needs no read right.

## Consequences

- After the update to 0.4, nobody can ask until `tpl:issuer` is assigned; the upgrade lists the
  rooms where documents wait (`renderingRooms`) to help.
- A module whose drone looks for its documents needs one more assignment per room.
- `tpl:generatedReader` reads `tpl:Generated` of every document where it acts, not only the
  module's own; the data of a document stay out of reach (they end with `store`).
