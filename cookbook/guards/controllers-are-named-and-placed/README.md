# controllers-are-named-and-placed

A class that derives from `ControllerBase` ends in `Controller` and lives in the controllers namespace.

- Plan: [plan 0005, Step 8](../../../docs/plans/implemented/0005-guard-catalogue.md#step-8-the-element-slice-and-diagram-recipes-5d-after-wave-2s-engine)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-03](../../../docs/prd.md#fr-rule-03)

## What the graph holds

| Object | What it is | Expected |
| --- | --- | --- |
| `Shop.Web.Controllers.Customers` | a controller without the suffix | one violation |
| `Shop.Web.Admin.ReportsController` | a controller outside the namespace | one violation |
| `Shop.Web.Controllers.OrdersController` | a controller | none |
| `Shop.Web.Admin.ReportFormatter` | not a controller | none: `areAssignableTo` does not select it |

`rb-extract-dotnet` read the graph from the built `Shop.Web` of [the sample solution](../_dotnet-shop/README.md). An element rule has no `examples`, so `expected.json` is the proof that it fires. The base class is in an assembly the graph only references, and `areAssignableTo` matches it by its full name.

## Your code

Name your own base class or interface in `areAssignableTo`.

## Differences from the cookbook

None.
