# 0001 — LaTeX in production only with a runner that isolates each task

- Status: accepted
- Date: 2026-12-02

## Context

The worker `templates-latex` fills a LaTeX template inside its WebAssembly component and then has
pdfLaTeX typeset it in a tool container. TeX is a full programming language. The worker turns off
shell escape, limits writing to the working directory, stops helper programs and bounds the time
of each pass. A run against a real TeX Live showed that reading is not limited: `openin_any=p` has
no effect in current TeX Live, so a template can read every file its process can read (by
absolute path, with `\input` or `\openin`) and print it into the PDF. That includes other tasks'
files and the runner's environment, unless something outside TeX prevents it.

## Decision

1. LaTeX is offered for production only with a runner that isolates each task: each task gets its
   own user id and its own directory with mode 700, and the runner runs as root inside the
   container to arrange that.
2. Without such a runner an operating rule applies instead: one TeX container per drone, the
   drone works on one job at a time, serves one tenant, and the container holds no secrets.
3. The worker cannot check which runner it gets; providing an isolating one is the deployment's
   duty and is documented as such.

## Alternatives considered

- **Rely on TeX's own settings (`openin_any`):** shown not to work.
- **Parse or restrict the LaTeX of a template:** TeX can build any command at run time; a static
  check cannot be complete.
- **No LaTeX at all:** LaTeX templates exist and are wanted; with isolation the risk is contained.

## Consequences

A retest with an isolating runner showed that reading the runner's environment and spool is
refused and error texts no longer show file content. Public files of the image stay readable by
every template; the image must hold no secrets. Operators who cannot provide isolation must
follow the operating rule or not offer LaTeX.
