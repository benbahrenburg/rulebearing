# slices-bounded-contexts

Bounded contexts of a modular monolith do not depend on each other, and form no cycle. The shared kernel is open to all.

- Plan: [plan 0005, Step 8](../../../docs/plans/implemented/0005-guard-catalogue.md#step-8-the-element-slice-and-diagram-recipes-5d-after-wave-2s-engine)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-04](../../../docs/prd.md#fr-rule-04)

## What the graph holds

| Object | What it is | Expected |
| --- | --- | --- |
| `Shop.Billing.Refund` | uses `Shop.Orders.PlaceOrder` | one violation: Billing depends on Orders |
| `Shop.Orders.PlaceOrder` | uses `Shop.Billing.Tariff` | one violation: Orders depends on Billing |
| both together | a cycle between two contexts | one violation, from `beFreeOfCycles` |
| `Shop.Shipping.Label` | uses `Shop.SharedKernel.Money` | none: `ignore` |

`rb-extract-dotnet` read the graph from the built `Shop.Modules` of [the sample solution](../_dotnet-shop/README.md). An element rule has no `examples`, so `expected.json` is the proof that it fires. The same graph is in [`diagram-components`](../diagram-components/README.md).

## Your code

`(*)` captures the slice from the namespace; `(**)` is ArchUnitNET's `MatchingWithPackages`. In Python the pattern is a dotted module name and in TypeScript it is a path ([`slices-web-features`](../slices-web-features/README.md)).

## Differences from the cookbook

The cookbook writes `ignore: ["Shop.SharedKernel"]`. `ignore` takes the name `(*)` captures, `SharedKernel`, and the long form leaves nothing out.
