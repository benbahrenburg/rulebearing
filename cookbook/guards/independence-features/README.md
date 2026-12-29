# independence-features

Features do not import each other, and neither do apps. The shorthand covers the features. The longhand covers the apps, because it needs an exception list.

- Plan: [plan 0005, Step 3](../../../docs/plans/implemented/0005-guard-catalogue.md#step-3-the-convention-recipes-5a)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-07](../../../docs/prd.md#fr-rule-07)

## What the graph holds

| Modules | Edges | Expected |
| --- | --- | --- |
| `apps/web/src/features/cart/cart.ts` | imports the `orders` feature | one violation, `features-are-independent` |
| `apps/admin/src/report.ts` | imports a file of `apps/web` | one violation, `no-app-to-app` |
| `apps/intranet/src/legacy.ts` | imports the same file | none: `intranet` is in `eng/legacy-apps.json` |
| both features | import `packages/money` | none |

The graph was extracted by `rb-extract-ts` from a small TypeScript tree with `tsPreCompilationDeps: true`. Each edge's `circular` is `false` and each `dependents` list is empty, so the engine derives both itself. `expanded.yaml` shows the shorthand as one `$1` rule, and `${legacyApps}` as `intranet|kiosk`.

## Your layout

The shorthand takes one pattern with one capturing group that names the unit. For .NET projects use `^src/Shop\.([^/]+)/`.

## The examples

The `independence` family has no `examples` key. The longhand has both kinds.

## Differences from the cookbook

The entry gains `severity: error`, so the file says what it does.
