# production-never-imports-tests

Production code never imports a test, a fixture or a mock.

- Plan: [plan 0005, Step 2](../../../docs/plans/implemented/0005-guard-catalogue.md#step-2-the-code-quality-recipes-5a)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-01](../../../docs/prd.md#fr-rule-01)

## What the graph holds

| Modules | Edges | Expected |
| --- | --- | --- |
| `src/orders/service.ts` | imports `src/orders/__tests__/fixtures.ts` | one violation |
| `src/orders/service.test.ts` | imports the same fixture | none: a test may |
| `src/orders/service.ts`, `total.ts` | the first imports the second | none |

The graph was extracted by `rb-extract-ts` from a small TypeScript tree with `tsPreCompilationDeps: true`. Each edge's `circular` is `false` and each `dependents` list is empty, so the engine derives both itself.

## Your layout

Change `^src/` to `^(apps|packages)/[^/]+/src/` for a monorepo. For .NET, forbid a dependency on `^tests/` from outside it.

## Differences from the cookbook

None in the pattern.
