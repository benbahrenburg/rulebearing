# ADR-0087: Layers by name, slices by annotation, and a graph narrowed by type

- **Status:** Accepted
- **Date:** 2026-12-28
- **Derives from:** [ADR-0005](0005-native-config-superset-and-compat.md), [ADR-0007](0007-vacuous-rules-fail-by-default.md), [ADR-0034](0034-slices-group-types-or-modules-and-segments.md), [ADR-0038](0038-a-rule-narrows-the-graph-it-sees.md), [ADR-0043](0043-archunit-vocabulary-in-the-graph-and-the-rules.md)
- **Constrains:** `crates/rb-config/src/shorthands/`, `crates/rb-config/src/slices.rs`, `crates/rb-rules/src/slices/`, `crates/rb-rules/src/plantuml.rs`, `crates/rb-rules/src/graph/types.rs`, the `rules.layers`, `rules.onion`, `rules.slices` and `rules.diagrams` schema

## Context

[Plan 0006, Step 6](../plans/pending/0006-java-archunit.md#step-6-layered-onion-modules-plantuml-considering-the-coding-rules-preset-6c) brings ArchUnit's library API into the configuration: `layeredArchitecture()`, `onionArchitecture()`, `slices()`, `modules()` and `PlantUmlArchCondition` ([FR-RULE-12](../prd.md#fr-rule-12)). The plan fixed the shape of the keys and left four questions that reading ArchUnit 1.5.1's source raised.

1. ArchUnit ignores a dependency between two *classes*. A `layers` entry expands to `forbidden` rules over *modules*, and one edge between modules may stand for many dependencies between classes.
2. ArchUnit fails a layered architecture with an empty layer, whichever constraints are written. A `forbidden` rule only notices an empty layer that one of its sides selects.
3. `considering` in ArchUnit defaults to nothing: the call must say it. `onionArchitecture()` alone has a default, every dependency.
4. ArchUnit and ArchUnitNET read the same slice pattern and the same diagram stereotype differently.

## Decision

### Layers and onions

1. **Two forms under one key.** `rules.layers[].layers` is a list of path patterns, as before and unchanged, or a list of named layers. A named layer is given by exactly one of `package` (package identifiers, `com.shop.web..`), `packages` (regular expressions over the namespace) and `path`.
2. **Names of the expanded rules.** `<entry>:<layer>-accessed-by-<other>` and `<entry>:<layer>-accesses-<other>`, one per pair that a constraint forbids. Where the entry considers more than the dependencies between layers, `…-accessed-by-others` and `…-accesses-others` cover what is in no layer, so `others` cannot name a layer.
3. **`considering` defaults to `layers`**, the dependencies between two named layers, for `rules.layers`, and to `all` for `rules.onion`, as `onionArchitecture()` does. No narrowing is needed for `layers`: each rule names both of its ends.
4. **An empty layer fails the run** unless it is `optional`. When no expanded rule selects the layer, an element rule `<entry>:<layer>-is-not-empty` does, so the failure is the vacuous rule of [ADR-0007](0007-vacuous-rules-fail-by-default.md) and exits 2.
5. **`complete`** expands to an element rule, `<entry>:every-type-is-in-a-layer` (`every-module-…` for layers by path), and `completeIgnoring` names what it leaves out.
6. **`rules.onion`** is a `layers` entry in another spelling and expands to the same rules. A ring that is not written takes no part. Each adapter is a layer `adapter-<name>`.
7. **A fleet** evaluates module graphs only, so it refuses a `layers` entry whose expansion holds an element rule: a layer that must not be empty and that no rule selects, or `complete`.

### A graph narrowed by package and by type

8. **`graph.packages`** keeps only the edges whose two ends are in a package that one of the package identifiers names. `considering: { packages: … }` expands to it.
9. **`graph.ignoreTypes`** takes `{ from, to }` entries, regular expressions over type full names. An edge between modules goes when *every* dependency between types behind it is excepted, and stays while one is not. `ignoreDependency` expands to it, or to `graph.ignore` when every layer is given by path, since such a run may have no code layer.
10. An entry that matches no dependency is vacuous, reported as the side `graph.ignoreTypes[<n>]`, as an entry of `graph.ignore` is.
11. Both keys belong to direct dependency rules. A reachability rule and a slice rule refuse them.

### Slices

12. **`definedBy: { annotation, name }`** makes every type with the annotation the root of a slice, which holds the type's package and every package below it; the element `name` of the annotation (default `name`) names it. **`definedBy: { rootClasses: <selector> }`** selects the roots, and the slice's name is the package. Two roots whose packages overlap, and two slices with one name, are configuration errors (exit 3), as in ArchUnit.
13. An element of an annotation is read as it is written on the type. A class file holds no element that is left at its default, so a list left at its default reads as empty. When the annotation is itself analysed, an element it does not declare is an error.
14. **`respectAllowedDependencies`** takes a map from a slice to the slices it may depend on, or `{ fromAnnotation: <element> }`. A slice that is not a key may depend on none. A name that is no slice is vacuous, as the side `respectAllowedDependencies.<name>`, because a misspelled slice would otherwise be allowed nothing and allow nothing without a word.
15. **`considering`** says which dependencies on what is in no slice that condition reports: none (`slices`, the default), every one (`all`), or those on types in packages. It is refused on a rule without the condition, which would ignore it.
16. **`onlyDependThrough`** takes a selector, `{ packages: … }`, or `{ annotation, packages: <element> }`, where the element of the *target* slice's annotation lists package identifiers.
17. **`ignoreDependency`** takes dependencies between types out before any condition sees them; an entry that matches none is vacuous.
18. A violation of the two new conditions is one pair of slices with every dependency behind it in `via`, or a slice and a type that is in none. The condition's key is part of the violation's id.

### Patterns over namespaces

19. **Each language keeps its own reading** ([ADR-0043](0043-archunit-vocabulary-in-the-graph-and-the-rules.md) item 8), in one table, `namespace_pattern` in `rb-config`. Over Java types a slice's `matching` is a package identifier and the slice is every group it captures, joined by `:`; a diagram's stereotype is a package identifier matched against the package. Everywhere else both keep ArchUnitNET's reading.

### Diagrams

20. **`considering: all | diagram | { packages: … }`** and **`ignoreDependencies`** are `PlantUmlArchCondition.Configuration` and `ignoreDependencies`. Under a rule that writes `considering`, and for every Java type, a type that needs its component and lies in none, or in two, is a violation, as ArchUnit reports it. Without the key, a .NET type in that position is an error, as ArchUnitNET throws. A Java rule without the key considers the dependencies in the diagram.

## Consequences

- An existing configuration means what it meant: the list form of `layers`, a slice rule's `matching` outside Java and a diagram rule without `considering` are unchanged, and the ported ArchUnitNET cases prove it.
- `config expand` prints what a layered architecture or an onion stands for, one rule per forbidden pair, so its violations have the names of rules a reader can see.
- `graph.ignoreTypes` needs the code layer, which only the .NET and Java extractors fill with dependencies between types. Over a module that has none, no edge is ever taken out, and the entry is reported as vacuous.
- A jar is one module with every package it holds. A rule that asks whether such a module is in a package answers for any of them, so `considering: { packages: … }` over edges to jars can keep an edge whose type is in another package of the same jar. Element, slice and diagram rules judge the type itself and have no such imprecision.
- Reading an annotation's default would need the annotation type's own class file. Item 13 leaves it out, so a module annotation whose list has a non-empty default must be written out, or the rule given a map.

## Alternatives considered

- **A fifth rule kind for layers, evaluated as ArchUnit does.** Rejected: [ADR-0005](0005-native-config-superset-and-compat.md) makes a shorthand a spelling of rules that exist, and a reader of `config expand` should see the whole meaning.
- **Ignoring an edge when any type behind it is excepted.** Rejected: one exception would hide every other dependency between the same two files.
- **Leaving an empty layer to the rules that name it.** Rejected: a layer nothing constrains could be misspelled for years, and ArchUnit fails it.
- **Reading Java patterns as ArchUnitNET does.** Rejected: `import archunit` would have to translate `(*)` to something that does not exist in ArchUnitNET's grammar, and a pasted ArchUnit pattern would silently mean another slicing.
