# no-copyleft-in-product

No package under a copyleft licence in what you ship.

- Plan: [plan 0005, Step 2](../../../docs/plans/implemented/0005-guard-catalogue.md#step-2-the-code-quality-recipes-5a)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-01](../../../docs/prd.md#fr-rule-01)

## What the graph holds

| Modules | Edges | Expected |
| --- | --- | --- |
| `apps/web/src/chart.ts` | imports `copyleft-chart`, licence `GPL-3.0` | one violation |
| `packages/tooling/src/report.ts` | imports the same package | none: tooling is not shipped |
| `apps/web/src/chart.ts` | imports `permissive-chart`, licence `MIT` | none |

The graph was extracted by `rb-extract-ts` from a small TypeScript tree with `tsPreCompilationDeps: true`. Each edge's `circular` is `false` and each `dependents` list is empty, so the engine derives both itself. `license` comes from each package's own `package.json`. As in dependency-cruiser, the extractor reads it only when a rule names `license`.

## Your layout

Name the folders you ship in `from.path`. `license` reads npm, NuGet and Python licences alike ([docs/rules.md](../../../docs/rules.md#keys-across-languages)).

## The examples

There is only an `allowed` example. `rulebearing test` builds each example as one plain edge between two local modules, and that edge is to a local module, which has no licence, so no example can make the rule fire. `expected.json` proves that it does.

The pattern `(GPL|AGPL|LGPL|SSPL)` also matches an expression that offers a choice, such as `MIT OR GPL-2.0`. Add such a package to `to.pathNot` after you have read its licence.

## Differences from the cookbook

None in the pattern. `examples` is added.
