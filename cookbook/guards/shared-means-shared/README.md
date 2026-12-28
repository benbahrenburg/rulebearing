# shared-means-shared

Code under `shared/` has at least two users.

- Plan: [plan 0005, Step 2](../../../docs/plans/implemented/0005-guard-catalogue.md#step-2-the-code-quality-recipes-5a)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-01](../../../docs/prd.md#fr-rule-01)

## What the graph holds

| Modules | Edges | Expected |
| --- | --- | --- |
| `src/shared/format-money.ts` | one module imports it | one violation |
| `src/shared/format-date.ts` | two modules import it | none |

The graph was extracted by `rb-extract-ts` from a small TypeScript tree with `tsPreCompilationDeps: true`. Each edge's `circular` is `false` and each `dependents` list is empty, so the engine derives both itself. `summary.violations` holds the findings, as a graph `cruise` saved does. `config lint --graph` reads them there, and without them it advises raising a `warn` rule to `error` because it has no violations. `cruise` replaces them.

## Your layout

Name your shared folder in `module.path`: `^packages/shared/src/` for a monorepo.

## The examples

The forbidden example is an edge that starts at a shared module, which then has no dependents.

## Differences from the cookbook

`examples` is added. `from: {}` is added: dependency-cruiser's configuration schema requires it beside `module`, so the converted file loads there.
