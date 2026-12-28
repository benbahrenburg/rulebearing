#!/usr/bin/env bash
# Regenerates conformance gate 3 from ArchUnit at the pin: its own `lang` and `library` tests run
# with a recorder in `ArchRule`, and what they evaluated becomes the fixtures, the graphs and the
# cases. Its integration test runs the example rules the same way, for examples/expected.json.
#
# Plan: docs/plans/pending/0006-java-archunit.md, Step 7.
# Decision: docs/adr/0009-conformance-suites-as-specification.md.
#
# Run it on a PIN bump, or after a change to conformance/archunit/tools/; CI only checks what is
# committed (scripts/gate3-check.sh, crates/rb-rules/tests/gate3.rs). It needs git, patch, curl and
# python3, JAVA_HOME at a JDK 21 (graphs/jdk.json is that release's types) and network access to
# GitHub and Maven Central. The jars of the test class path are checked against
# tools/recorder/classpath.sha256, those of the example against tools/recorder/examples.sha256.
#
# RB_ARCHUNIT=<checkout> uses a checkout at the pin that is already built (the `gradlew` line
# below), which ArchUnit 1.5.1 does with a JDK 25 it finds through Gradle's toolchains.
# RB_RECORDED=<folder> uses the rules.jsonl and examples.jsonl an earlier run recorded.
# Usage: conformance/archunit/scripts/port.sh [work-dir]
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
root="$(cd "$here/../.." && pwd -P)"
pin="$(cat "$here/PIN")"
work="${1:-$(mktemp -d "${TMPDIR:-/tmp}/rb-gate3.XXXXXX")}"
mkdir -p "$work/jars" "$work/example-jars" "$work/tmp" "$work/recorded"
work="$(cd "$work" && pwd -P)"
: "${JAVA_HOME:?set JAVA_HOME to a JDK 21}"
"$JAVA_HOME/bin/java" -version 2>&1 | grep -q 'version "21' || { echo "port: JAVA_HOME is not a JDK 21" >&2; exit 2; }

checkout="${RB_ARCHUNIT:-$work/ArchUnit}"
if [ -z "${RB_ARCHUNIT:-}" ] && [ ! -d "$checkout" ]; then
  git -c advice.detachedHead=false clone --quiet --depth 1 --branch "v$pin" \
    https://github.com/TNG/ArchUnit.git "$checkout"
  (cd "$checkout" && ./gradlew --no-daemon --quiet :archunit:testClasses :archunit-integration-test:junit5:testClasses)
fi
build="$checkout/archunit/build"
[ -d "$build/classes/java/test" ] || { echo "port: $checkout is not built" >&2; exit 2; }

# Fetches the jars a list names into a folder and checks their hashes.
jars() { # list, folder
  while read -r hash path; do
    jar="$2/$(basename "$path")"
    [ -f "$jar" ] || curl -fsSL -o "$jar" "https://repo1.maven.org/maven2/$path"
    echo "$hash  $jar" | shasum -a 256 --check --status || { echo "port: $path has another hash" >&2; exit 1; }
  done < "$1"
}

# Runs tests with the recorder; the class path is the last argument but the test selection.
record() { # output, working folder, class path, selection...
  local out="$1" folder="$2" path="$3"
  shift 3
  : > "$out"
  (cd "$folder" && "$JAVA_HOME/bin/java" -Xmx2g -Djava.io.tmpdir="$work/tmp" -Drecorder.out="$out" \
    -cp "$path" org.junit.platform.console.ConsoleLauncher execute "$@" --details=summary) > "$out.log" 2>&1 \
    || { tail -40 "$out.log" >&2; exit 1; }
  grep -E "tests (found|successful|failed)" "$out.log"
}

recorded="${RB_RECORDED:-$work/recorded}"
if [ -z "${RB_RECORDED:-}" ]; then
  jars "$here/tools/recorder/classpath.sha256" "$work/jars"
  jars "$here/tools/recorder/examples.sha256" "$work/example-jars"

  # The recorder and the two classes that call it, compiled apart and put first on the class path.
  lang=archunit/src/main/java/com/tngtech/archunit
  mkdir -p "$work/patched/$lang/lang" "$work/patched/$lang/library" "$work/overlay"
  cp "$checkout/$lang/lang/ArchRule.java" "$work/patched/$lang/lang/"
  cp "$checkout/$lang/library/Architectures.java" "$work/patched/$lang/library/"
  cp "$here/tools/recorder/Recorder.java" "$work/patched/$lang/lang/"
  (cd "$work/patched" && patch --quiet -p1 < "$here/tools/recorder/recorder.patch")
  main="$build/classes/java/main:$build/resources/main"
  jars="$(printf '%s:' "$work"/jars/*.jar)"
  "$JAVA_HOME/bin/javac" -nowarn --release 8 -d "$work/overlay" -cp "$main:$jars" \
    "$work/patched/$lang"/*/*.java

  # The tests read their own folders and the temporary one, nothing of this repository.
  record "$recorded/rules.jsonl" "$work" \
    "$work/overlay:$main:$build/classes/java/test:$build/resources/test:$jars" \
    -p com.tngtech.archunit.lang -p com.tngtech.archunit.library

  # The example's rules, run by the test that knows what they find. It looks for the violation
  # store of the frozen rules beside itself, and may write to it.
  integration="$checkout/archunit-integration-test"
  example="$checkout/archunit-example"
  junit="$checkout/archunit-junit"
  resources=archunit-example/example-plain/src/test/resources
  mkdir -p "$work/run/archunit-integration-test/junit5" "$work/run/$resources"
  cp -R "$checkout/$resources/frozen" "$work/run/$resources/"
  path="$work/overlay"
  for folder in "$integration/junit5/build/classes/java/test" "$integration/junit5/build/resources/test" \
    "$integration/shared/build/classes/java/main" \
    "$example/example-plain/build/classes/java/main" "$example/example-plain/build/classes/java/test" \
    "$example/example-plain/build/resources/test" \
    "$example/example-junit5/build/classes/java/test" "$example/example-junit5/build/resources/test" \
    "$junit/build/classes/java/main" "$junit/build/classes/java/archJunitApi" "$junit/build/resources/main" \
    "$junit"/junit5/*/build/classes/java/main "$junit"/junit5/*/build/resources/main; do
    path="$path:$folder"
  done
  record "$recorded/examples.jsonl" "$work/run/archunit-integration-test/junit5" \
    "$path:$main:$build/classes/java/test:$jars$(printf '%s:' "$work"/example-jars/*.jar)" \
    -c com.tngtech.archunit.integration.ExamplesJUnit5IntegrationTest
fi

if [ ! -d "$work/jimage" ]; then
  "$JAVA_HOME/bin/jimage" extract --dir "$work/jimage" --include 'regex:/java\.base/java/.*' "$JAVA_HOME/lib/modules"
fi
python3 -I "$here/tools/fixtures.py" "$checkout" "$recorded/rules.jsonl" "$work/jimage" "$work/jdk"
cp "$checkout/LICENSE" "$checkout/NOTICE" "$here/fixtures/"
cp "$checkout/LICENSE" "$checkout/NOTICE" "$here/examples/"

cd "$root"
RB_UPDATE_SNAPSHOTS=1 cargo test --quiet -p rb-extract-java --test gate3_graphs
cat > "$work/jdk/rulebearing.yaml" <<'YAML'
languages:
  java: { classes: [classes], sourceRoots: [src], mavenRepository: none, gradleCache: none }
rules:
  dependencies:
    forbidden: [{ name: none, comment: "only the graph is wanted", from: { path: "^$" }, to: {}, allowEmpty: true }]
YAML
cargo build --quiet -p rb-cli
(cd "$work/jdk" && "$root/target/debug/rulebearing" cruise --no-progress --no-cache -T json . \
  | python3 -c 'import json, sys; d = json.load(sys.stdin); print(json.dumps({"modules": d["modules"], "summary": {"violations": [], "error": 0, "warn": 0, "info": 0, "totalCruised": 0, "optionsUsed": {}}, "code": d["code"]}, separators=(",", ":")))') \
  > "$here/graphs/jdk.json"
python3 -I "$here/tools/port_archunit.py" "$recorded/rules.jsonl"
python3 -I "$here/tools/examples.py" "$recorded/examples.jsonl"
"$root/scripts/gate3-check.sh"
echo "port: $work holds the checkout, the jars and the record; delete it when done"
