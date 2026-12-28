# slices-web-features

Features of a TypeScript front end do not depend on each other, written as slices of a path.

- Plan: [plan 0005, Step 8](../../../docs/plans/implemented/0005-guard-catalogue.md#step-8-the-element-slice-and-diagram-recipes-5d-after-wave-2s-engine)
- Source: the guard cookbook ([docs/artifacts/guard-cookbook.html](../../../docs/artifacts/guard-cookbook.html))
- Requirement: [FR-RULE-04](../../../docs/prd.md#fr-rule-04)

## What the graph holds

| Object | What it is | Expected |
| --- | --- | --- |
| `features/cart/cart.ts` | imports `features/orders/orders.ts` | one violation: cart depends on orders |
| `features/users/users.ts` | imports `features/users/name.ts` | none: the same slice |
| `cart`, `orders` | import `packages/money` | none: it is in no slice |

The graph was extracted by `rb-extract-ts` from a small TypeScript tree with `tsPreCompilationDeps: true`. A slice rule has no `examples`, so `expected.json` is the proof that it fires.

## Your code

Change the path before `(*)`. [`independence-features`](../independence-features/README.md) says the same as a dependency rule, which also converts to dependency-cruiser.

## Differences from the cookbook

The recipe adds `segments: 1`. `(*)` captures everything after the prefix, as ArchUnitNET does, so without it each file is a slice and two files of one feature are a violation ([ADR-0034](../../../docs/adr/0034-slices-group-types-or-modules-and-segments.md)).
