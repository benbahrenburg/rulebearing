# Cookbook fixtures

The cookbook is one tree with two halves, and every recipe in either is a fixture run by CI with the same commands a user runs. A recipe that is not run is prose, and prose rules do not hold ([plan 0005 § 1.1](../docs/plans/implemented/0005-guard-catalogue.md#11-purpose-and-business-value)).

| Folder | Holds | Runner | Plan |
| --- | --- | --- | --- |
| `guards/<slug>/` | the guard catalogue: one recipe per guard, over a committed graph | [`guards/run.sh`](guards/run.sh) | [plan 0005](../docs/plans/implemented/0005-guard-catalogue.md) |
| [`questions/<slug>/`](questions/README.md) | one page per architecture question, over a small source repository the docs site's playground loads | [`questions/run.sh`](questions/run.sh) | [plan 0004, Step 5](../docs/plans/pending/0004-wave-4-reach.md#21-steps-for-sub-wave-4a-docs-site-playground-cookbook-live-tables) |

Both runners run in the `guards` CI job; the docs site renders the question pages from their fixtures ([ADR-0074](../docs/adr/0074-the-cookbook-question-pages-are-fixtures-beside-the-guard-catalogue.md)). The rest of this page is the guard catalogue; [questions/README.md](questions/README.md) describes a question fixture.

- Plan: [plan 0005](../docs/plans/implemented/0005-guard-catalogue.md), [Step 1](../docs/plans/implemented/0005-guard-catalogue.md#step-1-fixture-layout-the-runner-and-the-first-recipe-5a)
- Requirements: [FR-RULE-01](../docs/prd.md#fr-rule-01), [FR-CFG-07](../docs/prd.md#fr-cfg-07), [FR-REACH-01](../docs/prd.md#fr-reach-01) (the question pages)
- Decisions: [ADR-0004](../docs/adr/0004-graph-document-is-cruise-result-superset.md) (the graph shape), [ADR-0005](../docs/adr/0005-native-config-superset-and-compat.md) (what conversion drops), [ADR-0007](../docs/adr/0007-vacuous-rules-fail-by-default.md) (no vacuous recipe), [ADR-0021](../docs/adr/0021-agent-surface-cli-first.md) (public commands only), [ADR-0024](../docs/adr/0024-test-quality-gates.md) (a regenerated expectation is explained), [ADR-0074](../docs/adr/0074-the-cookbook-question-pages-are-fixtures-beside-the-guard-catalogue.md) (the question pages)

## A fixture

`guards/<slug>/`, where the slug is kebab-case and names the guard, not the rule:

| File | Required | Holds |
| --- | --- | --- |
| `rulebearing.yaml` | yes | the recipe: each rule with `comment` (ending in a decision token), `fix`, `severity` and `examples`: a `forbidden` and an `allowed` edge, or only `allowed` when the rule reads a fact an example cannot state (below) |
| `graph.json` | yes | a small graph in dependency-cruiser's `cruise-result` shape, holding only the modules the recipe needs, with every module fact as the extractor writes it |
| `expected.json` | yes | `summary.violations` and `summary.vacuousRules` exactly as `cruise -T json` prints them |
| `README.md` | yes | what the graph holds and why, which extractor supplies each fact in a real run, and any difference from the cookbook export |
| `expanded.yaml` | when the recipe uses `defines` or a shorthand | `config expand`'s output |
| `converted/.dependency-cruiser.json`, `converted/dropped.txt` | for a recipe with a dependency-layer rule | `config convert --to dependency-cruiser`'s output and its report of what it dropped |
| `budget.json` | for a ratchet recipe | the budget file |
| `exit-code` | when the recipe's gate is part of its point | the code `cruise --require-comment-token -T err` must exit with |
| `negative/<case>/` | when the recipe has a failure to prove | the files that differ from the fixture, and the control files below |

An example is one plain edge between two paths. It cannot say that a package is a devDependency, what a licence is, how many dependents a module has or that two folders form a cycle, so a recipe about one of those carries only an `allowed` example, and its graph proves that it fires. Element, slice and diagram rules take no `examples`; their graphs prove them.

The graph makes every rule non-vacuous, so `vacuousRules` is empty, except in a recipe whose point is `allowEmpty`.

`expected.json` also holds `summary.ratchets` and `summary.expired` when the run has them. A relative `budget` resolves against the working directory, so the runner runs each command in the fixture's folder.

## The compiled and Python samples

The element, slice and diagram recipes run over what the .NET and Python extractors read, not over a graph written by hand. `guards/_dotnet-shop/` is a small C# solution and `guards/_python-svc/` a small Python package, both written for this catalogue. A folder that starts with `_` is a source, not a recipe, and `run.sh` skips it. [`guards/extract.sh`](guards/extract.sh) builds the sources and writes each recipe's `graph.json` from them. It needs the .NET SDK. CI reads the committed graphs and does not run it.

## A negative case

The runner copies the fixture to a temporary folder, overlays `negative/<case>/` on it, and runs one command there ([ADR-0008](../docs/adr/0008-exit-code-contract.md)). A refusal changes nothing, so the runner also proves every file in the copy is byte-identical afterwards.

| Control file | Required | Holds |
| --- | --- | --- |
| `exit-code` | yes | the code the command must exit with |
| `command` | no | its arguments, one per line. The default is `cruise --config rulebearing.yaml --graph graph.json --require-comment-token -T err` |
| `remove` | no | files to delete from the copy, one per line |
| `names` | no | text the output must contain, one per line, so a case cannot pass by failing for another reason |
| `expected.json` | no | as a fixture's, from `cruise -T json` over the copy |

## Running

```sh
cargo build --release
cookbook/guards/run.sh no-circular     # one fixture
cookbook/guards/run.sh --all           # every fixture, one line each
```

[`guards/run.sh`](guards/run.sh) lists the commands it runs. `RB` names another binary.

## The page

[docs/guards.md](../docs/guards.md) copies the recipes. A fence with the info string `yaml guard=<slug>` is a byte copy of `guards/<slug>/rulebearing.yaml`, and `yaml guard=<slug>#<rule>` is a byte copy of that one rule. The page also has one `yaml skeleton` block, the file every recipe fits into, which [`guard_catalogue.rs`](../crates/rb-cli/tests/guard_catalogue.rs) checks against `schema/config-v1.json`. `cargo xtask lint` and `cargo xtask guards-doc` fail when a block differs from its fixture, names a fixture or rule that does not exist, carries no `guard=`, or is a second skeleton, and when a fixture has no block ([plan 0005, Step 5](../docs/plans/implemented/0005-guard-catalogue.md#step-5-the-guards-doc-check-in-xtask-5b)).

## Adding a recipe

1. Write `rulebearing.yaml`, `graph.json` and `README.md`.
2. Run `RB_UPDATE_SNAPSHOTS=1 cookbook/guards/run.sh <slug>` to write `expected.json`, `expanded.yaml` and `converted/`.
3. Read what it wrote. The violations must be the ones the README says the graph holds, and nothing else.
4. Run `cookbook/guards/run.sh <slug>` without the variable.
5. Copy `rulebearing.yaml` into [docs/guards.md](../docs/guards.md) in a `guard=<slug>` block, and add its row to the page's catalogue table.

A recipe that does not behave as the cookbook says is a finding. Correct the recipe in the fixture and say so in its README; the dated cookbook export in `docs/artifacts/` is not edited. If the engine is wrong rather than the recipe, record the defect in plan 0005's status table against the plan that owns the engine.
