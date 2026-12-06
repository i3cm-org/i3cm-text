# 0003 — DOCX tag language: a subset of docxtpl, block tags lifted automatically

- Status: accepted (implemented on `main`)
- Recorded: 2026-12-05

## Context

Authors write DOCX templates in Word. They need placeholders, conditions, loops over paragraphs
and over table rows, without learning a new syntax. docxtpl (Python) is a widely known convention
for Jinja tags in Word documents. Word splits tags over runs and replaces quotes as people type.

## Decision

1. The tag language is Jinja (evaluated by MiniJinja) following a subset of docxtpl:
   `{{ … }}`, `{% … %}`, `{%p … %}` for a whole paragraph and `{%tr … %}` for a whole table row.
2. A paragraph or table row whose only text is a single `{% … %}` tag is treated as if it were
   written with `p` or `tr`, so `{% for i in items %}` alone in a row works.
3. Tags split over runs are joined; typographic quotes and no-break spaces inside tags are read
   as plain ones.

## Alternatives considered

- **A syntax of our own:** more to learn, no existing templates to reuse.
- **Word content controls or merge fields:** tied to Word's own mechanics and hard to check.

## Consequences

Templates written for docxtpl mostly work. `{%tc %}`, `{%r %}`, Jinja comments, block `set` and
macros for output are not supported. Lifting has fixed rules (never the only paragraph of a
cell) that are tested.
