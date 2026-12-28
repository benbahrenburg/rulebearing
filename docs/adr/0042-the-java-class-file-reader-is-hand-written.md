# ADR-0042: The Java class-file reader is hand-written

- **Status:** Accepted (2026-12-28)
- **Date:** 2026-12-28
- **Derives from:** [ADR-0041](0041-java-is-the-fourth-language.md); the rule fixed in advance in [plan 0006 § 1.7](../plans/pending/0006-java-archunit.md#17-decisions-this-plan-must-make)
- **Constrains:** `crates/rb-extract-java/src/classfile/`, `crates/rb-extract-java/src/jar.rs`, `fuzz/`
- **Requirements:** [FR-EXT-JV-02](../prd.md#fr-ext-jv-02), [NFR-SEC-01](../prd.md#nfr-sec-01)

## Context

The plan fixed the test before the choice: use the `cafebabe` crate if it passes `cargo deny`, holds no `unsafe`, parses class files up to Java 25, exposes bytecode with its operands, and survives an hour of fuzzing. If any part fails, write the reader by hand, as the .NET metadata reader was ([ADR-0022](0022-dotnet-reader-in-rust-confirmed.md)).

`cafebabe` 0.9.0 was tested on 2026-12-28:

| Test | Result |
| --- | --- |
| Licence and `unsafe` | pass: 0BSD, `#![forbid(unsafe_code)]` |
| Bytecode with operands | pass |
| No crash on hostile input | **fail**: `read_annotation_element_value` recurses without a limit. A valid-looking 900 KB class file, one annotation holding an array nested 300,000 deep, overflows the stack and aborts the process |

A stack overflow cannot be caught, so one class file in one jar would end the run with no named reason. The rule is exit 2 with the file named ([ADR-0008](0008-exit-code-contract.md)). The fuzzing hour was not run, because the failure was already found by reading the code.

## Decision

1. **`rb-extract-java` reads class files itself**, against chapter 4 of the Java Virtual Machine Specification. Every read is bounds-checked and returns an error naming the structure and the offset. Nesting of annotation values and of generic signatures has a fixed limit, and passing it is an error.
2. **It reads what `ArchUnit` reads and nothing more.** The module documentation lists each structure with what needs it. An attribute it does not know is skipped by its length, so a class file from a newer JDK still parses.
3. **Jars are read with the `zip` crate** (MIT), entries ending in `.class` only, with limits on the size of one entry and of one jar when uncompressed.
4. **The descriptor and `Signature` grammars are hand-written**, with property tests.
5. Fuzz targets for both readers run nightly.

## Consequences

- A build must be compiled before it is read. With no class output the run exits 2 and names the command, when `languages.java` is set or nothing else was read. A build that is only found beside another language that was read is a warning, so a rule set for a front end does not start to need a Java build.
- One dependency fewer, and about a thousand lines to own against a specification that only grows by addition.
- Facts are pulled out as the file is walked, so the constant pool and the bytecode are dropped file by file.
- `cafebabe` may be reconsidered if it gains a nesting limit; that would be a new record.

## Alternatives considered

- **`cafebabe` on a thread with a large stack.** It moves the limit and does not remove it. Rejected.
- **`cafebabe` after a scan that rejects deep nesting.** The scan would need to parse annotations, which is the part that fails. Rejected.
- **A patch to `cafebabe`.** Worth having, but a gate cannot wait on another project's release, and a dependency from a git address needs its own record. Rejected.
