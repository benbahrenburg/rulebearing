# packages-entered-through-index

An import into a package goes through the package's `src/index.ts`.

- Plan: [plan 0005, Step 3](../../../docs/plans/implemented/0005-guard-catalogue.md#step-3-the-convention-recipes-5a)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-10](../../../docs/prd.md#fr-rule-10)

## What the graph holds

| Modules | Edges | Expected |
| --- | --- | --- |
| `apps/web/src/form.ts` | imports `packages/ui/src/button/button.ts` | one violation |
| `apps/web/src/page.ts` | imports `packages/ui/src/index.ts` | none: the public entry point |
| `packages/ui/src/index.ts` | imports `button.ts` | none: `$2` is the importing package |

The graph was extracted by `rb-extract-ts` from a small TypeScript tree with `tsPreCompilationDeps: true`. Each edge's `circular` is `false` and each `dependents` list is empty, so the engine derives both itself.

## Your layout

For a single source tree, replace `packages/([^/]+)/src/` with the folder that holds your modules, such as `src/modules/([^/]+)/`. A .NET project uses `internal` for this.

## Negative case

| Case | What differs | Exit | Why |
| --- | --- | --- | --- |
| `lookahead` | the public entry point is excluded with `(?!index\.ts$)` instead of `pathNot` | 3 | the engine is linear-time and refuses lookaround; the output names the rule and the construct ([ADR-0016](../../../docs/adr/0016-linear-time-regex-and-strict-compat.md)) |

## Differences from the cookbook

None in the pattern.
