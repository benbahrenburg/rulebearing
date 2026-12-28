# Which quality guards become a preset

The measurements behind [ADR-0086](../../docs/adr/0086-rulebearing-quality-is-an-opt-in-preset.md). Six quality guards of the catalogue are not in `rulebearing:recommended`. Each was run without its layout-specific paths over the three layer 5 oracles, to see whether it could ship as a bundled rule ([plan 0005, Step 7](../../docs/plans/implemented/0005-guard-catalogue.md#step-7-the-preset-decision-and-if-taken-rulebearingquality-5c)).

A guard qualifies if it is never vacuous on the three oracles and needs no path that only the repository knows.

## The run

Measured on 2026-12-27 at the commits [testbeds/manifest.yaml](../../testbeds/manifest.yaml) pins, with `cruise -T json` and then `rules --json --graph`.

| Oracle | Commit | Folders cruised | Installed packages |
| --- | --- | --- | --- |
| sverweij/dependency-cruiser | `7c228580` | `src bin test configs types tools`, without the test fixtures | yes |
| langfuse/langfuse | `17c3e9d9` | `src` in `web/` | yes |
| microsoft/FluidFramework | `23565455` | `src` in `packages/dds/tree` | no: a sparse clone, as layer 5 uses it |

Each candidate leaves out modules under `node_modules/`. With `from: {}` alone the cruise follows packages, and most findings are inside them: 1,097 folder cycles in langfuse, of which 164 are its own.

## The counts

`from` is the number of modules the rule selects. `to` is the number of dependencies its `to.path` matches, so it is 0 for a rule that has no `to.path`. No rule was vacuous on any oracle.

| Guard | dependency-cruiser: from / to / found | langfuse: from / to / found | FluidFramework: from / to / found | Needs a path only the repository knows |
| --- | --- | --- | --- | --- |
| no-folder-cycles | 494 / 0 / 0 | 6497 / 0 / 164 | 694 / 0 / 2 | no |
| no-hub-modules | 474 / 0 / 3 | 6199 / 0 / 58 | 649 / 0 / 5 | no |
| no-copyleft-in-product | 494 / 0 / 0 | 6497 / 0 / 0 | 694 / 0 / 0 | no, once devDependencies are left out |
| production-never-imports-tests | 324 / 0 / 0 | 6132 / 138 / 10 | 402 / 26 / 0 | yes: which files are tests |
| production-never-uses-dev-dependencies | 324 / 0 / 7 | 6132 / 0 / 428 | 402 / 0 / 0 | yes: which files ship |
| stable-never-depends-on-unstable | 494 / 0 / 50 | 6497 / 0 / 390 | 694 / 0 / 209 | yes: which packages are meant to be stable |

## What the findings were

**production-never-imports-tests.** The candidate knew `.test.`, `.spec.` and the usual test folders. Langfuse names its tests `*.clienttest.ts` and `*.servertest.ts`, so eight of the ten findings are a test or an end-to-end test that imports a fixture. One is a Storybook story. One, a `test-utils` export from a package's `index.ts`, is worth a look.

**production-never-uses-dev-dependencies.** All seven findings in dependency-cruiser are build scripts under `tools/`, which is what a devDependency is for. In langfuse 421 of 428 are tests with names the candidate did not know, and one is a Storybook preview. The other six are real: two production files import `prettier`, a devDependency. The guard is useful once it has the repository's test paths, which is what the recipe asks for.

**stable-never-depends-on-unstable.** Without a path the rule compares every pair of modules, and an ordinary import often points at a less stable one. The recipe is about packages somebody has decided are stable.

**no-hub-modules.** All three findings in dependency-cruiser are Node built-ins (`fs`, `path`, `assert/strict`), and some in the other two are unresolved aliases and package names. The preset's rule selects only source files. That leaves 0, 9 and 1.

**no-copyleft-in-product.** No oracle depends on a package under one of these licences. In FluidFramework there was nothing to read, because its packages are not installed there. The preset's rule leaves out devDependencies and a package that also offers a permissive licence, such as `(MIT OR GPL-3.0-or-later)`. It is named `no-copyleft-dependencies`, because it cannot know what the product is.

## The preset on the oracles

`extends: rulebearing:quality` alone, as [run-layer-5.sh](../../conformance/dependency-cruiser/scripts/run-layer-5.sh) runs it every night. dependency-cruiser's `test/` folder is left out there, because one fixture is CoffeeScript, which needs the Node sidecar.

| Rule | dependency-cruiser | langfuse | FluidFramework |
| --- | --- | --- | --- |
| no-folder-cycles | 0 | 164 | 2 |
| no-hub-modules | 0 | 9 | 1 |
| no-copyleft-dependencies | 0 | 0 | 0 |
| vacuous rules | none | none | none |

## Outcome

The first three guards ship in `rulebearing:quality`, off by default. The other three stay recipes, where the reader fills in the path: [production-never-imports-tests](production-never-imports-tests/README.md), [production-never-uses-dev-dependencies](production-never-uses-dev-dependencies/README.md) and [stable-never-depends-on-unstable](stable-never-depends-on-unstable/README.md).
