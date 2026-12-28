# ADR-0088: an element rule can select by the path of the source file

- **Status:** Accepted
- **Date:** 2026-12-28
- **Derives from:** [ADR-0004](0004-graph-document-is-cruise-result-superset.md); [ADR-0014](0014-no-invented-cross-language-edges.md); [ADR-0043](0043-archunit-vocabulary-in-the-graph-and-the-rules.md); [plan 0006, Step 9](../plans/pending/0006-java-archunit.md)
- **Constrains:** `crates/rb-config/src/elements.rs`, `crates/rb-config/src/capability.rs`, `crates/rb-rules/src/elements/concepts.rs`, `crates/rb-cli/src/cmd/import/java/extent.rs`
- **Requirements:** [FR-RULE-03](../prd.md#fr-rule-03), [FR-CLI-04](../prd.md#fr-cli-04), [NFR-CONF-03](../prd.md#nfr-conf-03)

## Context

An ArchUnit test says for itself whether it reads test classes (`ImportOption.DoNotIncludeTests`). Rulebearing says it once for the whole run, with `languages.java.includeTests`. A project whose tests differ in this is ordinary: in jhipster-lite, `AnnotationArchTest` checks that test classes carry an annotation, and `HexagonalArchTest` leaves test classes out. Both cannot be right under one setting, and the Java oracle harness showed it: three of the nine rules imported from jhipster-lite failed on test classes their tests never see.

A dependency rule can tell test code apart with `from.pathNot`. An element rule could not: its vocabulary has names, namespaces and assemblies, and in Java a test class is in the same package as the class it tests.

## Decision

1. **`resideInPathMatching` is a predicate and a condition over every kind.** Its value is a regular expression, matched against the path of the source file the object is declared in, as the document records it: relative, with forward slashes, the string `from.path` matches. Its denials are formed as every other key's are (`doNotResideInPathMatching`, `notResideInPathMatching`).
2. **What the run only references has no file, so no path matches it.** That is an answer, not a gap: a JDK class is in no source folder. A declaration whose file could not be found is treated the same way, and the receipt already counts those.
3. **Every language answers it.** Each extractor records the file already, so the document does not change.
4. **`import archunit` uses it for Java** when a test's choice of test classes differs from the run's: `doNotResideInPathMatching: "(^|/)src/test/"`, or `resideInPathMatching` for `OnlyIncludeTests`. A rule whose test reads what the run reads gets no such line. `slices`, `layers` and `onion` have no selection to narrow, so the header still names those rules.

## Consequences

- An element rule in any language can be scoped to a folder, which until now needed a namespace that happened to follow it.
- The pattern the importer writes is the source side of the output folders ArchUnit's option names, `target/test-classes` and `build/classes/*/test`. A project that keeps its tests elsewhere has to change it.
- The key is Rulebearing's own. Neither ArchUnit nor ArchUnitNET has it, so it proves no row of a coverage tab.

## Alternatives considered

- **Leaving the difference to the header comment.** Rejected: the imported rules then fail on code the test never judged, which makes the migration wrong on the most common Java layout.
- **A `tests: false` key on a rule.** Rejected: it needs a definition of a test class in the engine, which would be a language fact there ([ADR-0010](0010-crate-layout-and-extractor-boundary.md)).
- **One configuration per setting.** Rejected: a project would run and gate two files for one set of tests.
