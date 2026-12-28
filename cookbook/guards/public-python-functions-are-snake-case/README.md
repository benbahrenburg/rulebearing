# public-python-functions-are-snake-case

A public function of the Python API has a snake case name.

- Plan: [plan 0005, Step 8](../../../docs/plans/implemented/0005-guard-catalogue.md#step-8-the-element-slice-and-diagram-recipes-5d-after-wave-2s-engine)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-03](../../../docs/prd.md#fr-rule-03)

## What the graph holds

| Object | What it is | Expected |
| --- | --- | --- |
| `svc.api.orders.getOrder` | public | one violation |
| `svc.api.orders.list_orders` | public | none |
| `svc.api.orders._parseNumber` | a leading underscore, so private | none: `arePublic` |
| `svc.store.loadArchive` | public, outside `svc.api` | none |

`rb-extract-python` read the graph from [`_python-svc/`](../_python-svc/README.md). An element rule has no `examples`, so `expected.json` is the proof that it fires.

## Your code

Change the module pattern. In TypeScript `arePublic` reads `export`, and the name pattern would be `^[a-z][A-Za-z0-9]*$`.

## Negative case

| Case | What differs | Exit | Why |
| --- | --- | --- | --- |
| `unanswerable-predicate` | the rule asks `areSealed` of Python classes | 3 | Python cannot forbid subclassing, so the predicate has no answer; the output names the rule and the predicate ([ADR-0014](../../../docs/adr/0014-no-invented-cross-language-edges.md)) |

## Differences from the cookbook

None.
