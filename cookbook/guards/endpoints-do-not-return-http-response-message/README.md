# endpoints-do-not-return-http-response-message

No public endpoint method returns `HttpResponseMessage`.

- Plan: [plan 0005, Step 8](../../../docs/plans/implemented/0005-guard-catalogue.md#step-8-the-element-slice-and-diagram-recipes-5d-after-wave-2s-engine)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-03](../../../docs/prd.md#fr-rule-03)

## What the graph holds

| Object | What it is | Expected |
| --- | --- | --- |
| `OrderEndpoints.Proxy` | public, returns `HttpResponseMessage` | one violation |
| `OrderEndpoints.List` | public, returns `string` | none |
| `OrderEndpoints.Forward` | private, returns `HttpResponseMessage` | none: `arePublic` |
| `WarehouseClient.Ping` | public, returns it, in another namespace | none: `declaredInTypesThat` |

`rb-extract-dotnet` read the graph from the built `Shop.Api` of [the sample solution](../_dotnet-shop/README.md). An element rule has no `examples`, so `expected.json` is the proof that it fires.

## Your code

List every return type you refuse. The names are full names, so a method that returns `Task<HttpResponseMessage>` needs an entry of its own or a `haveReturnType` selector.

## Differences from the cookbook

The cookbook writes `declaredInTypesThat: { resideInNamespaceMatching: ... }`. The key takes a selector, `{ kind, where }`, and the short form exits 3. The namespace is `Shop.Api.Endpoints`.
