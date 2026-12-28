# Where the gate 3 fixtures come from

[ArchUnit](https://github.com/TNG/ArchUnit) 1.5.1, tag `v1.5.1`, commit `6c2d659e5681b50541930d236a8c46aed5e44a5c`, Apache-2.0 ([LICENSE](LICENSE), [NOTICE](NOTICE)).

| Path | What |
| --- | --- |
| `classes/` | Class files as ArchUnit's own build compiles them (`./gradlew :archunit:testClasses`, JDK 25 with `--release 8`): the classes its `lang` and `library` tests check rules against, and the test classes those name. Unchanged |
| `src/` | The source files of those classes, from `archunit/src/test/java` and `archunit/src/main/java`. Unchanged |
| `SHA256SUMS` | The hash of every file in both |

[scripts/port.sh](../scripts/port.sh) writes all of it, and [scripts/gate3-check.sh](../../../scripts/gate3-check.sh) holds it to the hashes. [tools/fixtures.py](../tools/fixtures.py) says how the classes are chosen.

Some of the rules name types of the JDK (`java.util.List`, `java.lang.Object`). Those class files are not committed: [graphs/jdk.json](../graphs/jdk.json) is the graph of the 23 the rules ask about, read from Temurin 21.0.13.1.
