# Rulebearing for Java

Architecture rules in a Maven or Gradle build: which packages may depend on which, how classes are named and annotated, no cycles. Rulebearing reads the compiled classes, so the rules see what the bytecode does. Source, documentation and releases: https://github.com/benbahrenburg/rulebearing

These packages are built and tested here. They reach Maven Central with the first release after the namespace is registered ([docs/release.md](../../docs/release.md#maven-central-from-plan-0006)).

## In a Maven build

```xml
<plugin>
  <groupId>io.github.benbahrenburg</groupId>
  <artifactId>rulebearing-maven-plugin</artifactId>
  <version>VERSION</version>
  <executions>
    <execution>
      <goals>
        <goal>check</goal>
      </goals>
    </execution>
  </executions>
</plugin>
```

`mvn verify` then runs `rulebearing cruise` in the project's directory and fails when it exits with anything but 0. The report is printed as the binary writes it.

| Parameter | Property | Meaning |
| --- | --- | --- |
| `config` | `rulebearing.config` | the configuration file; Rulebearing finds one in the working directory when unset |
| `arguments` | `rulebearing.arguments` | more `cruise` arguments, separated by commas on the command line, such as `--output-type,github` |
| `workingDirectory` | `rulebearing.workingDirectory` | where to run; the project's directory |
| `binary` | `rulebearing.binary` | a binary to run instead of the platform jar's; `RULEBEARING_BINARY` names one too |
| `skip` | `rulebearing.skip` | skips the check |

In a build with several modules, the rules need every module compiled. Run the goal after the build, from the root:

```sh
mvn verify io.github.benbahrenburg:rulebearing-maven-plugin:VERSION:check
```

To see each rule as a test instead, use [`rulebearing-junit5`](../../adapters/java/README.md), which works with Gradle too.

## The binary

`io.github.benbahrenburg:rulebearing` is a launcher. The binary for each platform is the same artifact with a classifier:

| Classifier | Release target |
| --- | --- |
| `linux-x64` | `x86_64-unknown-linux-gnu` |
| `linux-x64-musl` | `x86_64-unknown-linux-musl` |
| `linux-arm64` | `aarch64-unknown-linux-gnu` |
| `macos-arm64` | `aarch64-apple-darwin` |
| `macos-x64` | `x86_64-apple-darwin` |
| `windows-x64` | `x86_64-pc-windows-msvc` |

The plugin resolves the one it needs from the repositories the build takes its plugins from, so a mirror works. The binary is copied to `.cache/rulebearing/bin/<sha-256>/` in the home directory and compared with the jar before each run.

With both jars on the class path, `io.github.benbahrenburg.rulebearing.Main` runs the binary with its arguments unchanged and exits with its code. With no binary for the machine it prints the fix and exits 2, as the other launchers do ([ADR-0008](../../docs/adr/0008-exit-code-contract.md)). None of the packages evaluates a rule.

## Developing these packages

One Maven build covers the launcher, the plugin and the adapter in [`adapters/java`](../../adapters/java/README.md). It needs JDK 21 or later in `JAVA_HOME`; Maven comes with `mvnw`, pinned by checksum. Decisions: [ADR-0044](../../docs/adr/0044-maven-central-coordinates.md). Plan: [0006, Step 10](../../docs/plans/pending/0006-java-archunit.md).

```sh
wrappers/maven/mvnw -f wrappers/maven/pom.xml verify           # tests, Error Prone, the 70% line floor (docs/adr/0018)
wrappers/maven/mvnw -f wrappers/maven/pom.xml spotless:apply   # format; cargo lint-fix does it too
wrappers/maven/smoke.sh                                        # pack for this machine, then check a small project with only those files
wrappers/maven/pack.sh <dist-dir> <version> <out-dir>          # the release: all six platforms into a Maven repository directory
python3 -m pytest wrappers/maven                               # publish.sh against a stand-in for Central (needs gpg and jq)
```
