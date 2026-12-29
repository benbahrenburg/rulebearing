# ADR-0086: `rulebearing:quality` is an opt-in preset of three guards that need no layout

- **Status:** Accepted (2026-12-27, by the decision rule plan 0005 § 1.6 fixed in advance; the owner asked for the plan to be implemented in full)
- **Date:** 2026-12-27
- **Derives from:** [ADR-0005](0005-native-config-superset-and-compat.md); [ADR-0007](0007-vacuous-rules-fail-by-default.md); [plan 0005 § 1.6](../plans/implemented/0005-guard-catalogue.md#16-decisions-applied-and-decisions-to-make)
- **Constrains:** `presets/rulebearing/quality.yaml`, `crates/rb-config/src/extends.rs`, `conformance/dependency-cruiser/scripts/run-layer-5.sh`
- **Requirements:** [FR-CFG-06](../prd.md#fr-cfg-06), [FR-REACH-04](../prd.md#fr-reach-04)

## Context

`rulebearing:recommended` holds rules that are never vacuous on a repository that has files. The guard catalogue has six more quality guards: test leakage, dev-dependency leakage, copyleft licences, instability, hub modules and folder cycles. Plan 0005 asks whether any of them should be bundled, and fixed the rule before measuring: a guard qualifies only if it is never vacuous on the three layer 5 oracles and needs no path that only the repository knows.

The plan calls this decision ADR-0033. That number was taken by [another decision](0033-llvm-exception-for-ar-archive-writer.md) before the plan reached this step.

No guard was vacuous on any oracle, so the path decides ([the counts](../../cookbook/guards/PRESET-DECISION.md)):

| Guard | Needs a path only the repository knows | Evidence |
| --- | --- | --- |
| folder cycles | no | 0, 164 and 2 findings, all between the repository's own folders |
| hub modules | no | 0, 9 and 1 findings once only source files are selected |
| copyleft licences | no | no findings; devDependencies can be left out by type |
| test leakage | yes: which files are tests | 9 of langfuse's 10 findings are tests with a name of its own, or a story |
| dev-dependency leakage | yes: which files ship | all 7 of dependency-cruiser's findings are its build scripts, and 421 of langfuse's 428 are tests |
| instability | yes: which packages are meant to be stable | 50, 390 and 209 findings from ordinary imports |

## Decision

**`rulebearing:quality` is a bundled preset with three rules:** `no-folder-cycles` and `no-hub-modules` at `warn`, and `no-copyleft-dependencies` at `error`.

**It is off by default.** No other preset extends it and `init` does not propose it. A configuration that wants it names it after the language presets: `extends: [rulebearing:typescript, rulebearing:recommended, rulebearing:quality]`.

**The other three guards stay recipes.** `rulebearing:recommended` does not change.

**The rules select the repository's own modules.** Modules under `node_modules/` are left out, so the preset gives sensible findings alone, without the language preset that stops the cruise there.

**The nightly layer 5 run extends the preset alone on each oracle** and fails if one of its rules is vacuous.

## Consequences

- A repository gets the three guards with one word. It can replace one by declaring a rule of the same name.
- The hub rule's limit of 40 dependents is a choice, not a measurement. A larger repository will redeclare the rule with its own number.
- The licence rule reads installed packages. With no `node_modules/` it finds nothing, and it is not vacuous then, because its `from` side still selects modules.
- The preset is not in the `rulebearing-rules` packages, which hold the framework presets and `recommended` ([ADR-0071](0071-the-rule-library-ships-from-this-repository.md)).

## Alternatives considered

- **No preset, recipes only.** The rule fixed in advance says that guards which pass it ship. Rejected.
- **All six guards.** Three would report tests, build scripts and ordinary imports as violations in a repository that has done nothing wrong. Rejected.
- **Add the three to `rulebearing:recommended`.** Every repository that extends it would get new findings on upgrade, and the plan forbids it. Rejected.
