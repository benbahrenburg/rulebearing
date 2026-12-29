# ADR-0041: Java is the fourth language, and ArchUnit's test suite is the third conformance gate

- **Status:** Accepted (2026-12-28, by the owner's instruction to implement plan 0006, whose § 1.7 fixed this decision)
- **Date:** 2026-12-28
- **Derives from:** [design § What each extractor has to get right](../artifacts/design.md#what-each-extractor-has-to-get-right); [ArchUnit 1.5.1 coverage](../artifacts/archunit-1.5.1-coverage.md); [ADR-0001](0001-record-architecture-decisions.md) decision 3 (a change of intent is an ADR and a new export); [ADR-0010](0010-crate-layout-and-extractor-boundary.md), which put off the question of a plugin interface until a fourth language was proposed
- **Constrains:** [architecture § Crate layout](../architecture.md#crate-layout), [§ Extractors](../architecture.md#extractors), [§ Verification strategy](../architecture.md#verification-strategy), `crates/rb-extract-java/`, `conformance/archunit/`
- **Requirements:** [FR-CORE-01](../prd.md#fr-core-01), [FR-EXT-JV-01](../prd.md#fr-ext-jv-01), [FR-EXT-JV-02](../prd.md#fr-ext-jv-02), [FR-EXT-JV-03](../prd.md#fr-ext-jv-03), [NFR-CONF-04](../prd.md#nfr-conf-04)
- **Implemented by:** [plan 0006](../plans/pending/0006-java-archunit.md)

## Context

The design names three languages and three incumbent tools. One of the three, ArchUnitNET, is a port of ArchUnit, the Java library. ArchUnit has the larger vocabulary: field access with get and set, transitive dependencies, meta-annotations, `throws` clauses, layered and onion architectures, modules. Several test beds are also part Java, and Rulebearing reads only their other parts.

[ADR-0010](0010-crate-layout-and-extractor-boundary.md) chose Cargo features for three extractors and said a plugin interface would be looked at again if a fourth language were proposed.

## Decision

1. **Java is the fourth language.** `rb-extract-java` depends on `rb-model` only and writes the same graph document. It is the Cargo feature `extract-java` of `rb-cli`, on by default.
2. **Features stay; there is no plugin interface.** The boundary is the same for four extractors as for three, and the self-check names them. A fifth language raises the question again.
3. **The extractor reads compiled classes**, as the .NET one does ([ADR-0011](0011-read-dotnet-assemblies-not-source.md)). The binary never starts a JVM, Maven or Gradle.
4. **ArchUnit's test suite is conformance gate 3**, pinned at 1.5.1, under the rules of [ADR-0009](0009-conformance-suites-as-specification.md): a coverage row is Parity only when the gate says so, and the unported count may only fall.
5. **ArchUnit's additions are answered for every language.** Each new key has a cell for Java, .NET, TypeScript and Python. A language that cannot answer is exit 3 ([ADR-0014](0014-no-invented-cross-language-edges.md)).
6. **The scope is Java.** A class whose `SourceFile` is not a `.java` file is skipped and counted in the receipt. Kotlin is the named follow-on, in a plan of its own.

## Consequences

- The binary grows by one extractor. A build that does not want it leaves the feature out.
- CI needs a JDK for the wrapper, the plugin, the adapter and the oracles. The Rust workspace does not.
- A .NET, TypeScript or Python repository gains the ArchUnit keys its language can answer.
- Reading compiled output means a Java repository must be built before it is cruised. A build with no classes is exit 2 with the command to run.

## Alternatives considered

- **A plugin interface for extractors.** It would add a versioned binary contract and code loading to a tool whose security position is that it runs nothing. Four features cost less. Rejected.
- **Read Java source with a parser.** Quick to start and needs no build, but types, overloads and inherited members would be guessed, and ArchUnit's tests could not be the specification. A source mode for the inner loop remains possible later. Rejected as the gate.
- **All JVM languages at once.** The class files parse, but Kotlin's properties, companions and `internal` do not fit the Java code layer. Rejected for this plan.
