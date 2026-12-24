# Documentation

This repository makes documents from data with templates. It holds a Rust library with four
engines (Typst, DOCX, ODT, LaTeX), three worker components that run the library in drones, and
the i3cm module `tpl`, which keeps templates as objects, creates each document in the tenant at
the request and has a drone fill in its content.

The pages here are the reference. Four files at the top of the repository go deeper into single
subjects and are linked where they matter:

- [README.md](../README.md): the library, the engines, the tag languages, e-invoices, the
  workers' tasks;
- [MODULE.md](../MODULE.md): the module `tpl` as the code implements it, parameter by parameter;
- [SECURITY.md](../SECURITY.md): the threat model, every protection with the test that covers it,
  and what the host must add;
- [CHANGELOG.md](../CHANGELOG.md): what changed in each version of the module.

| You want to | Read |
|---|---|
| Understand how the parts fit together | [architecture.md](architecture.md), then [decisions/](decisions/README.md) for why |
| Write or check a template | [developer/template-language.md](developer/template-language.md) |
| Call the module from a program or an agent | [developer/operations.md](developer/operations.md), [developer/interfaces.md](developer/interfaces.md) |
| Write a drone or run a worker | [developer/interfaces.md](developer/interfaces.md#the-contract-for-drones) |
| Look up an error id | [developer/interfaces.md](developer/interfaces.md#error-ids) |
| Build and test the code | [developer/building-and-testing.md](developer/building-and-testing.md) |
| Change the pages and browser components | [developer/pages.md](developer/pages.md) |
| Install the module and the workers, run drones | [operator/README.md](operator/README.md), [operator/workers-and-drones.md](operator/workers-and-drones.md) |
| Know what the deployment must provide for security | [operator/security.md](operator/security.md) |
| Set the module up in a tenant | [tenant-admin/README.md](tenant-admin/README.md), [tenant-admin/templates.md](tenant-admin/templates.md) |
| See what comes next | [next-milestone.md](next-milestone.md) (planned, not built) |

## Map

```
docs/
  README.md                       this page
  architecture.md                 library, module, workers, drones, boundaries
  next-milestone.md               the planned mandatory module `text` and its open questions
  developer/
    types.md                      the types of the module
    operations.md                 request, startRun, state, runState, retry, discard,
                                  renderInput, store, fail, upgradeStock; hooks
    interfaces.md                 worker interface, contract for callers, contract for
                                  drones, data model, Idempotency-Key, error ids
    template-language.md          Typst, DOCX/ODT tags, LaTeX tags, formatting
    building-and-testing.md       build, pack, test, CI
    pages.md                      the pages and browser components
  operator/
    README.md                     install and upgrade
    workers-and-drones.md         the three workers, drones, tools, limits,
                                  Factur-X validation
    security.md                   the duties of the deployment
  tenant-admin/
    README.md                     activate, profiles, configuration, drone accounts
    templates.md                  templates, assets, base templates, everyday tasks
  decisions/                      decision records (context, decision, consequences)
```

## State of this documentation

The documentation describes what is built: the module `tpl` 0.4.0-alpha.1, built against the
kernel tag `v0.12.7` of [i3cm-base](https://github.com/i3cm-org/i3cm-base) (module interface
`i3cm:module@0.11.0`) and the modules `dms` 0.6.0-alpha.2 and `tasks` 0.7.0-alpha.11. The next
milestone, the mandatory module `text` for kernel 0.12, is specified but not built; it is
described only in [next-milestone.md](next-milestone.md) and always marked as planned.

i3cm is young. Interfaces, data formats and module contracts will change until 1.0. Pin exact
versions.
