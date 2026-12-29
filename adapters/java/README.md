# rulebearing-junit5

Each Rulebearing architecture rule as a test in a JUnit run. A test fails with the rule's `fix` and its first violations. Source, documentation and releases: https://github.com/benbahrenburg/rulebearing

```java
class ArchitectureTest {
  @TestFactory
  @RulebearingRules("rulebearing.yaml")
  Stream<DynamicTest> rules(Stream<DynamicTest> rules) {
    return rules;
  }
}
```

Add the adapter and the binary for the platform the tests run on ([the classifiers](../../wrappers/maven/README.md#the-binary)). A `rulebearing` on `PATH` or `RULEBEARING_BINARY` works in place of the second dependency.

```xml
<dependency>
  <groupId>io.github.benbahrenburg</groupId>
  <artifactId>rulebearing-junit5</artifactId>
  <version>VERSION</version>
  <scope>test</scope>
</dependency>
<dependency>
  <groupId>io.github.benbahrenburg</groupId>
  <artifactId>rulebearing</artifactId>
  <version>VERSION</version>
  <classifier>linux-x64</classifier>
  <scope>test</scope>
</dependency>
```

```kotlin
testImplementation("io.github.benbahrenburg:rulebearing-junit5:VERSION")
testRuntimeOnly("io.github.benbahrenburg:rulebearing:VERSION:linux-x64")
```

It needs Java 11 or later and uses the JUnit Jupiter version of the test project; it is tested with 5.14.

## What a test reports

| Result of the rule | Test |
| --- | --- |
| no error-severity violation | passes; warn, info and known findings are printed |
| error-severity violations | fails with the text the `junit` reporter writes: the `fix`, the first five violations, then how many more there are |
| vacuous, expired, or a ratchet without a budget | fails with the reason ([ADR-0007](../../docs/adr/0007-vacuous-rules-fail-by-default.md)) |

A run the binary cannot trust and an invalid configuration ([ADR-0008](../../docs/adr/0008-exit-code-contract.md)) are a `RulebearingException` with the binary's message, never a pass. The adapter evaluates nothing: it reads what `rulebearing cruise --output-type junit` prints ([ADR-0044](../../docs/adr/0044-maven-central-coordinates.md), item 6).

## Options

`@RulebearingRules` takes the configuration and, by name:

| Element | Meaning |
| --- | --- |
| `graph` | a graph document to evaluate instead of extracting (`--graph`) |
| `binary` | the binary; otherwise `RULEBEARING_BINARY`, the platform jar on the class path, then `PATH` |
| `directory` | where to run, when it is not the configuration's directory |
| `arguments` | more `cruise` arguments, such as `{"--liveness", "warn"}` |

A relative path is looked up in the working directory of the tests and in each directory above it, so `"rulebearing.yaml"` finds the file at the root of the repository from any module. The binary runs once for each distinct set of options in a test run.

The parameter can also be a `List<RuleResult>`, and `RulebearingRun.load(RulebearingOptions.of("rulebearing.yaml"))` returns the same list without the annotation.

## Developing

```sh
adapters/java/test.sh   # the adapter against the built binary and adapters/fixture, at the 70% line floor (docs/adr/0018)
```

The adapter is a module of the build in [`wrappers/maven`](../../wrappers/maven/README.md#developing-these-packages), which also packs and publishes it. The tests run the [shared fixture](../fixture/README.md) that every adapter runs.
