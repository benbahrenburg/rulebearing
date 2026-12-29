# ADR-0043: ArchUnit's vocabulary in the graph document and in the rules

- **Status:** Accepted (2026-12-28)
- **Date:** 2026-12-28
- **Derives from:** [ADR-0041](0041-java-is-the-fourth-language.md), [ADR-0004](0004-graph-document-is-cruise-result-superset.md), [ADR-0014](0014-no-invented-cross-language-edges.md); [ArchUnit 1.5.1 coverage](../artifacts/archunit-1.5.1-coverage.md)
- **Constrains:** `crates/rb-model/src/vocab.rs`, `crates/rb-model/src/code.rs`, `crates/rb-config/src/elements.rs`, `crates/rb-config/src/capability.rs`, `schema/`
- **Requirements:** [FR-EXT-JV-03](../prd.md#fr-ext-jv-03), [FR-RULE-11](../prd.md#fr-rule-11)

## Context

Java facts need places in the graph document, and ArchUnit's extra keys need places in the rule language. Both are public contracts: a name chosen here cannot be taken back.

## Decision

1. **Every addition to the document is optional and absent when it does not apply.** `--strict-schema` removes them.

| Where | Addition |
| --- | --- |
| `language`, `moduleSystem` | `java`, `jvm` |
| `dependencyTypes` | `jdk`. Java uses `local`, `project`, `package`, `jdk`, `test-only`, `signature-only`, `unresolved` |
| `attribution` | `sourcefile` |
| `code.types[]` | `nestingKind` (`member`, `local`, `anonymous`), `permittedSubclasses[]`, `modifiers[]`; `visibility: packagePrivate`; `kind: annotation` |
| `code.members[]` | `modifiers[]`, `throws[]`; `kind: staticInitializer` |
| `code.attributes[]` | `meta`, on an annotation of an annotation type |
| `code.calls[]` | `declared`, the member an inherited call reaches; `reference`, for a method reference |
| `code.accesses[]` | `from`, `to`, `mode` (`get`, `set`), `declared`, and a location |

2. **`dependencyKind` gains nothing.** What ArchUnit's `Dependency` says in words is in `member`. A call and a field access are `body` edges, as they are for .NET, so that one rule on `dependencyKind: body` means one thing in every language.
3. **There is no nesting kind `inner`.** In Java an inner class is a nested class that is not static, and a local or anonymous class is one too. `areInnerClasses` is answered from `nestedIn` and `static`.
4. **Java's dependencies are ArchUnit's.** A cast, an array creation and a bare `new` are not dependencies there, so they are not here. The constructor call beside a `new` is one.
5. **An external target is a module.** A JDK target is named by its package (`java.util`), a jar by its Maven coordinates (`com.google.guava:guava`), and a class found nowhere by its package, marked `unresolved`. `namespaces[]` holds the packages, so a rule can match on them whatever the jar is called.
6. **What the compiler adds has no row.** A synthetic or bridge member is not in `members[]`, and a synthetic class is not in `types[]` (`package-info` is, because its annotations are written by hand). What they do still counts: the body of a lambda and of an `access$N` method belongs to the member that uses it, and the types a bridge names are dependencies of its class, as in ArchUnit. The lookup table of a `switch` over an enum is dropped, because nobody wrote it.
7. **The set of rule keys is the coverage tab.** A key is added only with an answer for Java, .NET, TypeScript and Python and a ported test. Python's extractor reads neither bodies nor annotations of types, so the keys that need them are refused there.
8. **Where ArchUnit and ArchUnitNET read one spelling two ways, each language keeps its own.** The capability table says which, so the engine still has no `match language`. Over Java, `matching` in a slice rule is ArchUnit's package identifier, in which `(*)` is one segment; over .NET it stays the rest of the namespace. Over Java, names are compared with their case; over .NET they stay case-insensitive.
9. **`kind: codeUnit` selects methods, constructors and static initialisers.** `kind: member` leaves static initialisers out, as ArchUnit's `members()` does, because nobody declares one with a name, a visibility or an annotation.
10. **Over Java, an `only…` condition judges the JDK and the libraries too**, as ArchUnit's does: `onlyDependOn` with the run's own packages fails on `java.util.List` until `java..` is allowed. Over the other languages it judges what the run defines, as ArchUnitNET's does. This is item 8's rule applied to targets.
11. **A member outside the run is known by its owner, its name, its parameters and whether it is a constructor or a field.** A nested selector can choose a JDK or library member on these over Java. For anything else about it, such as an annotation or a modifier, neither the predicate nor its negation holds. ArchUnit reads the class path and would know; the graph document would have to hold every library to do the same.

## Consequences

- A rule written for one language and run on another is answered or refused, never silently passed.
- Reports that print `dependencyTypes` show a new word, `jdk`.

## Alternatives considered

- **`stdlib` or `framework` for the JDK.** Each language uses its own word ([ADR-0014](0014-no-invented-cross-language-edges.md)). Rejected.
- **`call` as a dependency kind for Java.** The value exists and no extractor writes it. Using it for one language would make the same rule mean two things. Rejected.
- **Naming a jar by its file.** The file name holds the version, so a rule would break at each upgrade. Used only for a jar given by path. Rejected otherwise.
