# not-to-unresolvable

No import that resolves to nothing.

- Plan: [plan 0005, Step 2](../../../docs/plans/implemented/0005-guard-catalogue.md#step-2-the-code-quality-recipes-5a)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-01](../../../docs/prd.md#fr-rule-01)

## What the graph holds

| Modules | Edges | Expected |
| --- | --- | --- |
| `src/main.ts` | imports `./orders/discount`, which does not exist | one violation |
| `src/main.ts`, `src/orders/total.ts` | the first imports the second | none |

The graph was extracted by `rb-extract-ts` from a small TypeScript tree with `tsPreCompilationDeps: true`. Each edge's `circular` is `false` and each `dependents` list is empty, so the engine derives both itself. `couldNotResolve: true` is what the extractor writes for the missing file.

## Your layout

The rule reads no path, so it applies to any layout.

## The examples

There is only an `allowed` example. `rulebearing test` builds each example as one plain edge between two local modules, and both ends of it exist, so no example can make the rule fire. `expected.json` proves that it does.

`rulebearing:recommended` carries a rule of this name.

## Differences from the cookbook

None in the pattern. `examples` is added.
