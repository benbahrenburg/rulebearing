# stable-never-depends-on-unstable

A stable package never depends on a less stable one. A module's instability is the outgoing share of its edges.

- Plan: [plan 0005, Step 2](../../../docs/plans/implemented/0005-guard-catalogue.md#step-2-the-code-quality-recipes-5a)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-01](../../../docs/prd.md#fr-rule-01)

## What the graph holds

| Modules | Edges | Expected |
| --- | --- | --- |
| `packages/core/src/order.ts` (0.4) | imports `packages/pricing/src/pricing.ts` (0.75) | one violation |
| `packages/core/src/order.ts` (0.4) | imports `packages/core/src/money.ts` (0) | none: the target is more stable |
| `packages/pricing/src/pricing.ts` | imports `money.ts` with `import type` | none: `from` does not select it |
| three files under `apps/` | import `order.ts` | none: they are what makes it stable |

The graph was extracted by `rb-extract-ts` from a small TypeScript tree with `tsPreCompilationDeps: true`. Each edge's `circular` is `false` and each `dependents` list is empty, so the engine derives both itself. `instability` is what the extractor writes with `--metrics`. In a real run, `moreUnstable` needs no flag. `summary.violations` holds the findings, as a graph `cruise` saved does. `config lint --graph` reads them there, and without them it advises raising a `warn` rule to `error` because it has no violations. `cruise` replaces them.

## Your layout

Name your stable folders in `from.path`: `^src/(core|domain)/` for one source tree, or the Domain project of a .NET solution.

## The examples

There is only an `allowed` example. `rulebearing test` builds each example as one plain edge between two local modules, and on that edge the target is always the more stable end, so no example can make the rule fire. `expected.json` proves that it does.

## Differences from the cookbook

None in the pattern. `examples` is added.
