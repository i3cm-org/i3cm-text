# 0008 — One tool-free worker component; tools in separate workers

- Status: accepted (implemented on `main`)
- Recorded: 2026-12-05

## Context

The kernel runs workers as WebAssembly components, in drones and, without tools, in its preview.
A component that needs no tools runs anywhere. LibreOffice and pdfLaTeX cannot run inside a
component; they run in tool containers that only drones reach. A worker package may be at most
32 MiB.

## Decision

1. One worker, `templates`, carries everything that runs inside the component without tools:
   Typst with Factur-X, DOCX and ODT filling, and optionally the built-in DOCX to PDF.
2. Work that needs a tool gets a worker of its own: `templates-office` (LibreOffice) and
   `templates-latex` (pdfLaTeX). Both fill the template inside the component first.
3. The module chooses the worker per job and keeps one work filter per worker.

## Alternatives considered

- **Split `templates` further:** worth it only when the package limit presses; then fonts would
  come from assets instead of the component.
- **One worker for everything:** it would need tools and could never run as a preview.

## Consequences

The tool-free worker stays previewable and small enough (15 MB compressed with fonts). Each tool
worker can be deployed only where its tool container exists. A drone runs one worker and one
filter.
