# no-orphans

No module that imports nothing and that nothing imports. Entry points and configuration files are orphans by design, so the rule excludes them by path.

- Plan: [plan 0005, Step 2](../../../docs/plans/implemented/0005-guard-catalogue.md#step-2-the-code-quality-recipes-5a)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-01](../../../docs/prd.md#fr-rule-01)

## What the graph holds

| Modules | Edges | Expected |
| --- | --- | --- |
| `src/orders/old-total.ts` | none | one violation |
| `src/app/orders/page.tsx`, `vite.config.ts` | none | none: each matches an entry of `pathNot` |
| `src/main.ts`, `src/orders/total.ts` | the first imports the second | none |

The graph was extracted by `rb-extract-ts` from a small TypeScript tree with `tsPreCompilationDeps: true`. Each edge's `circular` is `false` and each `dependents` list is empty, so the engine derives both itself. `summary.violations` holds the findings, as a graph `cruise` saved does. `config lint --graph` reads them there, and without them it advises raising a `warn` rule to `error` because it has no violations. `cruise` replaces them.

## Your layout

Add your own entry points to `from.pathNot`. The bundled `rulebearing:dotnet` and `rulebearing:python` presets list the ones for .NET and Python.

## The examples

There is only an `allowed` example. `rulebearing test` builds each example as one plain edge between two local modules, and an edge is what an orphan does not have, so no example can make the rule fire. `expected.json` proves that it does.

`rulebearing:recommended` carries a rule of this name. A rule you write with the same name replaces the attributes it sets.

## Differences from the cookbook

None in the pattern. `examples` is added.
