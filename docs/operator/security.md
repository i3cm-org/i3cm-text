# Security duties of the deployment

Templates, data and assets come from tenants and are untrusted. The library and the workers
enforce what they can inside the WebAssembly sandbox; the rest is the deployment's duty. This
page lists those duties. The reasons, every protection and the residual risks are in
[SECURITY.md](../../SECURITY.md).

## All workers

1. **Limit time.** Run every worker with a deadline per job (wasmtime epoch interruption or
   fuel). This is the only defence against a Typst template that loops forever.
2. **Limit memory** with a store limiter (the kernel and `tools/worker-bench` use 256 MiB).
3. **Use a fresh instance per job.** Never reuse a store between tenants.
4. **Limit input sizes** (number and size of assets, size of the data) before they reach the
   component. The library limits only the template.
5. **Grant nothing to the component:** no preopened directories, no environment variables, no
   network.
6. **Set `today` and `locale` on the host side**; never take limits from tenant input. (The module
   does this: the document date comes from the document.)
7. **Treat every result as tenant content.** Serve PDFs and office files as downloads with the
   right media type; never render them in a privileged context.

When the library is used natively instead of in WebAssembly, items 1 and 2 need a separate process
with operating-system limits.

## LibreOffice (`templates-office`)

8. **No network** for the LibreOffice container. The checks on template packages are static
   allow-lists; a container that cannot reach anything makes a missed reference harmless.
9. **Only the working directory of the run writable**, fresh for each run.
10. **Limit memory and time** of the container beyond the worker's 120 seconds.

LibreOffice parses tenant content (XML parts, pictures, fonts). A bug there is contained by this
container, not by the library.

## pdfLaTeX (`templates-latex`)

A LaTeX template is a program, and TeX does not limit reading.

11. **No network** for the TeX container.
12. **A runner that isolates each task**: its own user id and its own directory with mode 700, the
    runner running as root inside the container. This is required for production use. Without it,
    only the operating rule applies: one TeX container per drone, one job at a time, one tenant,
    no secrets in the container.
13. **Limit memory, CPU and disk** of the container, for example a tmpfs of fixed size as scratch
    space; the worker bounds only the time of each pass.
14. **Only the run's own directory writable.**
15. **No secrets in the image or the container.** Public files of the image (`/etc/passwd`, the TeX
    Live tree) stay readable by every template in any case.

## Module and tenants

- The carrier `tpl:system` reads every type in the tenant, but only inside the module's operations
  and after the caller's own checks ([0002](../decisions/0002-carrier-reads-every-type.md)).
- Whoever asks for a document creates it with their own rights: `create` on `dms:Document` and,
  through the profile `tpl:issuer`, on `tpl:Rendering` in the target room; the module checks
  the target room with that right before it writes
  ([0031](../decisions/0031-documents-created-with-the-callers-rights.md)). The document names the
  edition in force ([0034](../decisions/0034-the-requester-names-the-edition.md)). The carrier writes
  everything else (publication, proofs, runs and their documents, content, tasks, `retry`,
  `discard`, the stock); the kernel counts failures.
- **Only the carrier freezes editions.** `tpl:author` has no `freeze`; the hook `checkEdition`
  refuses a freeze by anyone else (`tpl.publish_only`). Do not give `freeze` on `tpl:Edition` to
  any other profile; a published edition must never change under a waiting document.
- Hooks hold a document made past the module to the same rules: `guardRendering` before the part
  is attached to an existing document, `checkRendering` at the end of every order (series, edition
  in force, worker, requester, data). It leaves out what only the carrier wrote.
- **Never give any profile `delete` on `tpl:Rendering`** (nor `delete` on `*`) except the
  carrier's: with it, the part could be taken off a document the carrier made and attached anew
  past the checks.
- Data operations run with the requester's rights; tenants decide which ones templates may call
  ([0012](../decisions/0012-data-operations-allow-list.md)).
- A document is filed in the room of the first object; data from other rooms land there. Template
  authors scope their data rules accordingly
  ([0009](../decisions/0009-document-in-room-of-source.md)).
- A drone account (`tpl:renderer`) reads the data of every document waiting for its rendering or
  failed in the tenant, wherever the document lies. Give the profile to drone accounts only.
- **What a drone account may write: nothing.** `tpl:renderer` and `tpl:producer` hold no write
  right. They lock their work by filter through the right to create a marker type
  (`tpl:Attempt`, `tpl:RunAttempt`), and the kernel's `fail` accepts their reports under that lock.
  Only the carrier writes renderings and runs; `guardRunWrite` refuses writes to the parts of a run
  past it. An account the tenant gives `write` on `tpl:Rendering` (a tenant administrator) may
  change a rendering; `checkRendering` holds the change to the rules of the part. Do not give
  `write` on `tpl:Rendering` or `tpl:RunPending` to people who do not administer the tenant.
- The operations drone (`tpl:producer`) reads the selected objects of a run with its own rights;
  give it read rights only where runs select objects.
- `tpl:admin` reads the failures of every document in the tenant (the kernel's failure list,
  including messages) and can discard them. Assign it to module administrators only.
- Drone tokens belong in the drone's environment, never in templates, images or tool containers.

## Reporting

Report a suspected vulnerability privately to the maintainers of the repository, not in a public
issue. Include the template, data and assets that reproduce it.
