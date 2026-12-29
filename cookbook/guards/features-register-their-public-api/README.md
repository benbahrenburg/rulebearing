# features-register-their-public-api

A feature's `register.ts`, the file the app loads, imports the feature's own `index.ts`.

- Plan: [plan 0005, Step 3](../../../docs/plans/implemented/0005-guard-catalogue.md#step-3-the-convention-recipes-5a)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-01](../../../docs/prd.md#fr-rule-01)

## What the graph holds

| Modules | Edges | Expected |
| --- | --- | --- |
| `features/cart/register.ts` | imports `features/cart/index.ts` | none |
| `features/orders/register.ts` | imports `orders.ts`; the feature has no index | one violation |

The graph was extracted by `rb-extract-ts` from a small TypeScript tree with `tsPreCompilationDeps: true`. Each edge's `circular` is `false` and each `dependents` list is empty, so the engine derives both itself.

## Your layout

Name the file your app loads in place of `register.ts`, and the file that is your public API in place of `index.ts`. The `$1` capture keeps the two in one feature.

## Differences from the cookbook

The cookbook selects every file of a feature and requires each to reach the feature's index. An index imports its files, not the reverse, so that rule flags every file of a feature that has an index. The corrected rule selects the one file that ought to import the index.

A feature that has neither file is not selected, so this rule does not find it.
