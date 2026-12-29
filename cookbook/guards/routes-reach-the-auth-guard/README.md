# routes-reach-the-auth-guard

Every API route reaches the authentication guard, through any chain of imports.

- Plan: [plan 0005, Step 3](../../../docs/plans/implemented/0005-guard-catalogue.md#step-3-the-convention-recipes-5a)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-01](../../../docs/prd.md#fr-rule-01)

## What the graph holds

| Modules | Edges | Expected |
| --- | --- | --- |
| `api/orders/route.ts` | imports `server/middleware.ts`, which imports `server/auth/guard.ts` | none: it reaches the guard |
| `api/users/route.ts` | imports `server/users.ts` only | one violation |
| `api/health/route.ts` | none | none: `pathNot` excludes it |

The graph was extracted by `rb-extract-ts` from a small TypeScript tree with `tsPreCompilationDeps: true`. Each edge's `circular` is `false` and each `dependents` list is empty, so the engine derives both itself. The rule proves that the route imports the guard, not that it calls it.

## Your layout

Change the route pattern and the guard file. A .NET solution selects the endpoints folder and the policy class.

## Differences from the cookbook

The rule gains `severity: error`. `examples` is added.
