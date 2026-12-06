# 0006 — Locale formatting from a small built-in table instead of ICU4X

- Status: accepted (implemented on `main`)
- Recorded: 2026-12-05

## Context

Every engine formats numbers, money and dates. The results must be identical in the Rust filters
(DOCX, ODT, LaTeX) and in the Typst helper module, deterministic, and small enough for a
WebAssembly component.

## Decision

1. The engines format by a small table of their own: German, Swiss German, French and English.
2. The same rules are implemented in Rust and in the Typst helper module; a test compares them.

## Alternatives considered

- **ICU4X:** complete and WebAssembly-capable, but large; the way to go once more than four
  languages are needed.

## Consequences

Formatting is small and predictable. Every other locale is formatted as English today; the planned
next milestone intends to refuse unknown locales instead
([next-milestone.md](../next-milestone.md), planned).
