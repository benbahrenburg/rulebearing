# no-hub-modules

No module that more than 40 others import.

- Plan: [plan 0005, Step 2](../../../docs/plans/implemented/0005-guard-catalogue.md#step-2-the-code-quality-recipes-5a)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-01](../../../docs/prd.md#fr-rule-01)

## What the graph holds

| Modules | Edges | Expected |
| --- | --- | --- |
| `src/lib/util.ts` | 41 modules import it | one violation |
| `src/lib/index.ts` | the same 41 import it | none: `pathNot` excludes an index |
| `src/features/feature-01.ts` to `feature-41.ts` | each imports both | none |

The graph was extracted by `rb-extract-ts` from a small TypeScript tree with `tsPreCompilationDeps: true`. Each edge's `circular` is `false` and each `dependents` list is empty, so the engine derives both itself. `summary.violations` holds the findings, as a graph `cruise` saved does. `config lint --graph` reads them there, and without them it advises raising a `warn` rule to `error` because it has no violations. `cruise` replaces them.

## Your layout

Set the number from your own graph. `rulebearing cruise --metrics -T metrics` lists the dependents of each module.

## The examples

There is only an `allowed` example. `rulebearing test` builds each example as one plain edge between two local modules, and its target has one dependent, so no example can make the rule fire. `expected.json` proves that it does.

## Differences from the cookbook

The `fix` drops the claim that a barrel file is the usual cause, because the rule excludes `index.ts`. `examples` is added. `from: {}` is added: dependency-cruiser's configuration schema requires it beside `module`, so the converted file loads there.
