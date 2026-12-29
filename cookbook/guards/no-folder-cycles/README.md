# no-folder-cycles

No cycles between folders, including the ones no single file shows.

- Plan: [plan 0005, Step 2](../../../docs/plans/implemented/0005-guard-catalogue.md#step-2-the-code-quality-recipes-5a)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-01](../../../docs/prd.md#fr-rule-01)

## What the graph holds

| Modules | Edges | Expected |
| --- | --- | --- |
| `src/orders/api.ts`, `src/users/names.ts` | the first imports the second | `src/orders` depends on `src/users` |
| `src/users/history.ts`, `src/orders/totals.ts` | the first imports the second | `src/users` depends on `src/orders`, so there are two violations, one from each folder |
| `src/main.ts` | imports a file of each | none |

The graph was extracted by `rb-extract-ts` from a small TypeScript tree with `tsPreCompilationDeps: true`. Each edge's `circular` is `false` and each `dependents` list is empty, so the engine derives both itself. No file is on a cycle, so [`no-circular`](../no-circular/README.md) passes this graph. `summary.violations` holds the findings, as a graph `cruise` saved does. `config lint --graph` reads them there, and without them it advises raising a `warn` rule to `error` because it has no violations. `cruise` replaces them.

## Your layout

Change `^src/` to the folders you reason about: `^(apps|packages)/[^/]+/src/` for a monorepo, or a project folder for a .NET solution.

## The examples

There is only an `allowed` example. `rulebearing test` builds each example as one plain edge between two local modules, and a cycle needs at least two, so no example can make the rule fire. `expected.json` proves that it does.

## Differences from the cookbook

None in the pattern. `examples` is added.
