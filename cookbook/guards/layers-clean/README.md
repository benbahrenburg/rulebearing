# layers-clean

Three layers, listed highest to lowest. A lower layer never depends on a higher one.

- Plan: [plan 0005, Step 3](../../../docs/plans/implemented/0005-guard-catalogue.md#step-3-the-convention-recipes-5a)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-07](../../../docs/prd.md#fr-rule-07)

## What the graph holds

| Modules | Edges | Expected |
| --- | --- | --- |
| `src/application/create-order.ts` | imports `src/web/session.ts` | one violation, `clean:2-to-1` |
| `src/domain/order.ts` | imports `src/application/clock.ts` | one violation, `clean:3-to-2` |
| `src/web/order-page.ts` | imports the application and the domain layers | none: a layer may skip one downward |

The graph was extracted by `rb-extract-ts` from a small TypeScript tree with `tsPreCompilationDeps: true`. Each edge's `circular` is `false` and each `dependents` list is empty, so the engine derives both itself. `expanded.yaml` shows the three rules the entry becomes. Each is named `clean:<lower>-to-<higher>` with the layer's number in the list, and carries the entry's `fix`.

## Your layout

Change the three patterns. A .NET solution lists project folders, such as `^src/Shop.Web/`.

## The examples

The `layers` family has no `examples` key, so `test` runs nothing for it.

## Differences from the cookbook

The cookbook says the rules are named after the folders, `clean:domain-to-web`. The engine numbers them, `clean:3-to-1`.
