# diagram-components

The code has only the dependencies that the reviewed component diagram draws.

- Plan: [plan 0005, Step 8](../../../docs/plans/implemented/0005-guard-catalogue.md#step-8-the-element-slice-and-diagram-recipes-5d-after-wave-2s-engine)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-05](../../../docs/prd.md#fr-rule-05)

## What the graph holds

| Object | What it is | Expected |
| --- | --- | --- |
| `Shop.Billing.Refund` | uses `Shop.Orders.PlaceOrder`; the diagram draws no arrow from Billing to Orders | one violation |
| `Shop.Orders.PlaceOrder` | uses `Shop.Billing.Tariff`; the diagram draws it | none |
| Orders, Billing, Shipping | use the shared kernel; the diagram draws all three | none |

`rb-extract-dotnet` read the graph from the built `Shop.Modules` of [the sample solution](../_dotnet-shop/README.md). An element rule has no `examples`, so `expected.json` is the proof that it fires. The same graph is in [`slices-bounded-contexts`](../slices-bounded-contexts/README.md). [`docs/components.puml`](docs/components.puml) is the diagram; a component's stereotype is the pattern of the namespaces it stands for.

## Your code

`adhereTo` resolves against the working directory. The `plantuml` reporter can draw a first diagram from the code.

## Differences from the cookbook

The diagram is `docs/components.puml`.
