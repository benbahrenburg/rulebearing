# Conformance gate 3: ArchUnit

ArchUnit's own tests are the specification for the Java element rules, slices, layers and diagrams ([ADR-0009](../../docs/adr/0009-conformance-suites-as-specification.md), [ADR-0041](../../docs/adr/0041-java-is-the-fourth-language.md), [ADR-0043](../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md)). Every rule those tests evaluate becomes a case: the same rule in Rulebearing's language, and the exact objects ArchUnit found wrong. ArchUnit is Apache-2.0, pinned at [1.5.1](PIN).

| Path | What |
| --- | --- |
| [PIN](PIN) | the upstream version |
| [fixtures/](fixtures/PROVENANCE.md) | the class files the rules are checked against, their sources, ArchUnit's LICENSE and NOTICE, `SHA256SUMS` |
| `graphs/archunit.json`, `graphs/jdk.json` | the fixtures extracted, and the 23 JDK types the rules name, so `rb-rules` never reads a class file ([ADR-0010](../../docs/adr/0010-crate-layout-and-extractor-boundary.md)) |
| `ported/<TestClass>.yaml`, `diagrams/` | the cases, one file per upstream test class, and the PlantUML diagrams they name |
| [ported.json](ported.json), [unported.json](unported.json) | the ratchet counts, and every rule with no case, with its reason |
| `examples/` | ArchUnit's example projects compiled, their rules as configurations, and the violations its integration test expects; `examples/tests/` is the tests those rules come from, unchanged |
| [scripts/port.sh](scripts/port.sh) | regenerates all of the above |
| `tools/` | the recorder that runs inside ArchUnit's tests, and the scripts that turn a recording into cases |
| `attribution/` | the measurement of how class files lead back to source files |

## How a case is made

The verdicts are ArchUnit's own. `scripts/port.sh` puts [a recorder](tools/recorder/Recorder.java) into `ArchRule` with [a small patch](tools/recorder/recorder.patch) and runs ArchUnit's `lang` and `library` tests with it. Each time a test evaluates a rule, the recorder writes down the rule's description, the classes it was given and the violations it found. `tools/port_archunit.py` reads the description, writes the element, slice, layer or diagram rule that says the same, and keeps the recorded violations as the expected result. A description it cannot say becomes an entry in `unported.json`.

`crates/rb-rules/tests/gate3.rs` evaluates every case over the committed graphs and fails on any difference.

## What is ported

1365 cases are ported and 80 rules are not. The counts are rules evaluated, not test methods, because one parameterised test evaluates many rules.

| Test class | Ported | Unported |
| --- | --- | --- |
| `ArchRuleTest` | 1 | 7 |
| `ClassesShouldConjunctionTest` | 4 | 0 |
| `ClassesShouldTest` | 73 | 9 |
| `CodeUnitsShouldTest` | 50 | 1 |
| `CompositeArchRuleTest` | 3 | 4 |
| `FieldsShouldTest` | 8 | 1 |
| `FreezingArchRuleTest` | 0 | 19 |
| `GeneralCodingRulesTest` | 9 | 8 |
| `GivenClassShouldTest` | 90 | 0 |
| `GivenClassesThatTest` | 81 | 0 |
| `GivenCodeUnitsTest` | 38 | 1 |
| `GivenFieldsTest` | 9 | 1 |
| `GivenMembersDeclaredInClassesThatTest` | 81 | 0 |
| `GivenMembersTest` | 208 | 1 |
| `GivenMethodsTest` | 6 | 0 |
| `GivenModulesTest` | 0 | 4 |
| `GivenSlicesTest` | 3 | 2 |
| `LayeredArchitectureTest` | 14 | 1 |
| `MembersShouldConjunctionTest` | 2 | 0 |
| `MembersShouldTest` | 231 | 5 |
| `MethodsShouldTest` | 6 | 0 |
| `ModuleRuleTest` | 8 | 2 |
| `ModulesShouldTest` | 2 | 11 |
| `OnionArchitectureTest` | 9 | 1 |
| `PlantUmlArchConditionTest` | 17 | 0 |
| `ProxyRulesTest` | 4 | 0 |
| `ShouldClassesThatTest` | 245 | 0 |
| `ShouldOnlyByClassesThatTest` | 146 | 0 |
| `SliceRuleTest` | 4 | 2 |
| `SlicesShouldTest` | 10 | 0 |
| `ViolationHandlingTest` | 3 | 0 |

| Reason | Rules | What it means |
| --- | --- | --- |
| `custom-predicate` | 38 | the test selects with Java code it wrote itself |
| `custom-condition` | 35 | the test checks with Java code it wrote itself |
| `api-only` | 7 | the test changes ArchUnit's own configuration, which no rule states |

## The example projects

ArchUnit ships example projects with rules that are meant to fail, and an integration test that lists the violations each must give. `examples/*.yaml` holds those rules, `examples/expected.json` the violations, and `crates/rb-cli/tests/gate3_examples.rs` runs the binary over the compiled classes and compares.

72 of the 75 rules are compared. The other three, each named in the test with its reason:

| Rule | Why it is not compared |
| --- | --- |
| `SecurityTest.only_security_infrastructure_should_use_java_security_on_whole_classpath` | it checks the JDK's own classes; the test beside it asks the same of the example |
| `SessionBeanRulesTest.business_interface_implementations_should_be_unique` | `custom-predicate` |
| `SessionBeanRulesTest.stateless_session_beans_should_not_have_state` | `custom-predicate` |

Two violations that ArchUnit reports are not reported here. The test names both, and fails if either starts to appear:

| Rule | Violation | Why |
| --- | --- | --- |
| `FrozenRulesTest.no_classes_should_depend_on_service` | `ServiceType` depends on itself | an enum's array of its own constants is not a dependency on another type |
| `NamingConventionTest.controllers_should_be_suffixed` | `UseCaseOneThreeController$1` | `javac` makes this class for a `switch` over an enum; classes the compiler makes have no row ([ADR-0043](../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md)) |

## The importer

The same recordings hold `rulebearing import archunit` to account, in two ways:

- **The example tests, imported.** `gate3_examples.rs` imports `examples/tests/`, ArchUnit's own Java, runs the rules it gets over the compiled classes and compares the violations with `examples/expected.json`. 64 of the 75 tests are imported and find exactly what ArchUnit finds. The other 11 are refused, and the test lists each with the reason the importer gives.
- **The corpus.** `crates/rb-cli/tests/import_corpus_java.rs` looks for the Java of each ported element rule in ArchUnit's test sources, imports it and compares the result with the ported rule. 1063 of 1289 are found and every one is imported to its ported rule. The other 226 are built by the test in a way that leaves no chain with that description to find.

## Running it

```sh
scripts/gate3-check.sh                                       # hashes, licences and counts
cargo test -p rb-rules --test gate3 -- --nocapture           # every ported case
cargo test -p rb-extract-java --test gate3_graphs            # the graphs are current
cargo test -p rb-cli --test gate3_examples                   # the example projects, ported and imported
cargo test -p rb-cli --test import_corpus_java -- --nocapture # ArchUnit's own tests, imported
scripts/conformance-ratchet.sh 3                             # the unported count did not grow
JAVA_HOME=<a JDK 21> conformance/archunit/scripts/port.sh    # regenerate; on a PIN bump or a change to tools/
```
