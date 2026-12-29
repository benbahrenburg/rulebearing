# production-never-uses-dev-dependencies

Production code never imports a package that only `devDependencies` lists.

- Plan: [plan 0005, Step 2](../../../docs/plans/implemented/0005-guard-catalogue.md#step-2-the-code-quality-recipes-5a)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-01](../../../docs/prd.md#fr-rule-01)

## What the graph holds

| Modules | Edges | Expected |
| --- | --- | --- |
| `src/orders/service.ts` | imports `fast-check`, a dev dependency | one violation |
| `src/orders/service.ts` | imports `vitest`, a dev dependency, with `import type` | none: the import is gone after compilation |
| `src/orders/service.ts` | imports `zod`, a dependency | none |
| `src/orders/service.test.ts` | imports `vitest` | none: a test may |

The graph was extracted by `rb-extract-ts` from a small TypeScript tree with `tsPreCompilationDeps: true`. Each edge's `circular` is `false` and each `dependents` list is empty, so the engine derives both itself. `npm-dev` comes from reading `package.json` beside the source.

## Your layout

Change `^src/` to `^(apps|packages)/[^/]+/src/` for a monorepo. `npm-dev` is an npm dependency type, so the rule applies to TypeScript and JavaScript.

## The examples

There is only an `allowed` example. `rulebearing test` builds each example as one plain edge between two local modules, and that edge is to a local module, not to a package, so no example can make the rule fire. `expected.json` proves that it does.

## Differences from the cookbook

None in the pattern. `examples` is added.
