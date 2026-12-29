# domain-entities-are-immutable

A domain entity cannot change after it is built.

- Plan: [plan 0005, Step 8](../../../docs/plans/implemented/0005-guard-catalogue.md#step-8-the-element-slice-and-diagram-recipes-5d-after-wave-2s-engine)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-03](../../../docs/prd.md#fr-rule-03)

## What the graph holds

| Object | What it is | Expected |
| --- | --- | --- |
| `Customer` | a public setter | one violation |
| `Invoice` | a private setter | one violation |
| `Order` | get-only and init-only properties | none |
| `Shop.Domain.Services.Clock` | a public setter, in another namespace | none |

`rb-extract-dotnet` read the graph from the built `Shop.Domain` of [the sample solution](../_dotnet-shop/README.md). An element rule has no `examples`, so `expected.json` is the proof that it fires.

## Your code

`beImmutable` is ArchUnitNET's: every instance field is `readonly` and every property is get-only or init-only. In TypeScript it reads `readonly` fields and get-only accessors.

## Differences from the cookbook

The cookbook's `fix` offers a private setter as one way out. `Invoice` shows that a private setter still fails, so the corrected `fix` does not offer it.
