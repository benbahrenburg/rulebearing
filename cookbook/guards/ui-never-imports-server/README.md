# ui-never-imports-server

Client code never imports the same app's server code, except for its types.

- Plan: [plan 0005, Step 3](../../../docs/plans/implemented/0005-guard-catalogue.md#step-3-the-convention-recipes-5a)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-01](../../../docs/prd.md#fr-rule-01)

## What the graph holds

| Modules | Edges | Expected |
| --- | --- | --- |
| `apps/web/src/components/order-list.tsx` | imports `server/db.ts` | one violation |
| `apps/web/src/app/orders/client/filter.tsx` | imports `server/orders.ts` | one violation |
| `apps/web/src/components/order-list.tsx` | imports `server/orders.ts` with `import type` | none: a type ships no code |
| `apps/web/src/app/orders/page.tsx` | imports `server/orders.ts` | none: a page renders on the server |

The graph was extracted by `rb-extract-ts` from a small TypeScript tree with `tsPreCompilationDeps: true`. Each edge's `circular` is `false` and each `dependents` list is empty, so the engine derives both itself.

## Your layout

For one app at the root, drop `apps/([^/]+)/` and use `^src/server/` in `to`. In a .NET solution, forbid the client project from the server project.

## Differences from the cookbook

None in the pattern. `examples` is added.
