# handlers-are-internal-and-sealed

A handler is `internal sealed`, so nothing outside its project can name it or extend it.

- Plan: [plan 0005, Step 8](../../../docs/plans/implemented/0005-guard-catalogue.md#step-8-the-element-slice-and-diagram-recipes-5d-after-wave-2s-engine)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-03](../../../docs/prd.md#fr-rule-03)

## What the graph holds

| Object | What it is | Expected |
| --- | --- | --- |
| `CancelOrderHandler` | public, not sealed | one violation |
| `CreateOrderHandler` | internal sealed | none |
| `OrderHandler` | internal, abstract | none: `not: { areAbstract: true }` leaves a base class out |

`rb-extract-dotnet` read the graph from the built `Shop.Application` of [the sample solution](../_dotnet-shop/README.md). An element rule has no `examples`, so `expected.json` is the proof that it fires.

## Your code

Change the suffix and the namespace pattern. TypeScript and Python have neither `internal` nor `sealed`, and the rule exits 3 over their classes; `select.language: dotnet` scopes it in a mixed repository.

## Differences from the cookbook

The `comment` names a mediator rather than one library. `because` starts in lower case, as the reason in a sentence.
