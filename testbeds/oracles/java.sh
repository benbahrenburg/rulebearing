#!/usr/bin/env bash
# The Java oracle harness: a repository's own ArchUnit tests under its own build against the same
# tests imported into Rulebearing, test by test, on one pinned repository.
#
# Plan: docs/plans/pending/0006-java-archunit.md, Step 9 (the Java oracle harness) and section
# 1.4.6. Requirement: docs/prd.md#nfr-conf-03. Design: docs/artifacts/design.md, "Test beds", item 1.
# Usage: testbeds/oracles/java.sh <owner/repo> [out-dir]   (default out-dir: testbeds/out)
#
# For a manifest row whose tool is archunit and which has a `test` command:
#   1. clone at the SHA; `dir` is the module whose classes the tests judge, default the root (a
#      repository whose modules declare the same classes has to be read one module at a time);
#   2. the row's `build`, on the JDK its `jdk` names ($JAVA_HOME_<jdk>_X64 or _ARM64 when set, as
#      actions/setup-java sets them, else $JAVA_HOME);
#   3. the row's `test`: the repository's own runner with a filter on its architecture tests. Its
#      exit status is not used, because an oracle's tests may fail; the JUnit XML it writes
#      (Surefire's target/surefire-reports, Gradle's build/test-results) is copied to <out>/reports;
#   4. `rulebearing import archunit <tests>` in `dir`, then `rulebearing cruise -T junit`
#      with the imported configuration over the classes the build wrote. Unlike dotnet.sh there is
#      no second import with `--graph`: a Java import statement gives a type's full name;
#   5. compare.py joins each test in the XML with the rules imported from its field or method.
# A test the importer writes commented out is recorded as `stays` (the test's own Java) or
# `not-imported` with the importer's reason; it is never counted as a disagreement.
#
# Writes testbeds/results/<owner>__<repo>.json (or under $RB_ORACLE_RESULTS), which
# testbeds/oracles/table.py renders, and keeps every intermediate file in <out-dir>/<owner>__<repo>.
# Exit 0 when every compared test agrees, 1 when one disagrees, 2 when the row could not be
# compared, 3 when nothing was compared.
set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
# shellcheck source-path=SCRIPTDIR source=lib.sh
. "$here/lib.sh"
repo="${1:?usage: testbeds/oracles/java.sh <owner/repo> [out-dir]}"
slug="${repo//\//__}"
out="${2:-$here/../out}/$slug"
results="${RB_ORACLE_RESULTS:-$here/../results}"
checkouts="${RB_TESTBED_CHECKOUTS:-${RUNNER_TEMP:-${TMPDIR:-/tmp}}/rulebearing-testbeds}"
bin="${RULEBEARING_BIN:-$here/../../target/release/rulebearing}"
manifest="$here/../manifest.yaml"
mkdir -p "$out" "$results" "$checkouts"
out="$(cd "$out" && pwd -P)"
checkout="$(cd "$checkouts" && pwd -P)/$slug"
result="$results/$slug.json"
[ -x "$bin" ] || { echo "java-oracle: no binary at $bin; cargo build --release -p rb-cli" >&2; exit 2; }
bin="$(cd "$(dirname "$bin")" && pwd -P)/$(basename "$bin")"
sha="$(oracle_field "$manifest" "$repo" sha)" || { echo "java-oracle: $repo is not in the manifest" >&2; exit 2; }
tool="$(oracle_field "$manifest" "$repo" tool)"
dir="$(oracle_field "$manifest" "$repo" dir)"
test_command="$(oracle_field "$manifest" "$repo" test)"
if [ "$tool" != archunit ] || [ -z "$test_command" ]; then
  echo "java-oracle: $repo is not an archunit row with a test command" >&2
  exit 2
fi
build_command="$(oracle_field "$manifest" "$repo" build)"
tests="$(oracle_field "$manifest" "$repo" tests)"
tests="${tests:-src/test/java}"
jdk="$(oracle_field "$manifest" "$repo" jdk)"
for home in "JAVA_HOME_${jdk}_X64" "JAVA_HOME_${jdk}_ARM64"; do
  [ -n "${!home:-}" ] && export JAVA_HOME="${!home}"
done

oracle_clone "$repo" "$sha" "$checkout" "$out/clone.log" ||
  { oracle_error "$result" "$repo" "$sha" "$tool" "clone failed at $sha"; exit 2; }

if ! (cd "$checkout" && bash -c "$build_command") > "$out/build.log" 2>&1; then
  oracle_error "$result" "$repo" "$sha" "$tool" "the build failed on JDK $jdk (see build.log)"
  exit 2
fi

# reports: the JUnit XML files under the checkout, one path per line.
reports() {
  find "$checkout" -name 'TEST-*.xml' \( -path '*/surefire-reports/*' -o -path '*/test-results/*' \)
}
reports | while IFS= read -r file; do rm -f "$file"; done
(cd "$checkout" && bash -c "$test_command") > "$out/incumbent.log" 2>&1
test_status=$?
rm -rf "$out/reports" && mkdir -p "$out/reports"
# Two modules may each test a class of one name, so a report keeps its folders in its file name.
reports | while IFS= read -r file; do
  name="${file#"$checkout"/}"
  cp "$file" "$out/reports/${name//\//__}"
done
if [ -z "$(ls "$out/reports")" ]; then
  oracle_error "$result" "$repo" "$sha" "$tool" "the tests wrote no JUnit XML (exit $test_status, see incumbent.log)"
  exit 2
fi

module="$checkout${dir:+/$dir}"
if ! (cd "$module" && "$bin" import archunit "$tests" --out "$out/imported.yaml") 2> "$out/import.err"; then
  oracle_error "$result" "$repo" "$sha" "$tool" "rulebearing import archunit failed: $(head -c 300 "$out/import.err")"
  exit 2
fi
rm -f "$out/rulebearing.xml"
# Without an active rule there is nothing to cruise and no report: compare.py then gives every test
# `stays` or `not-imported`, and the row the status `nothing-compared` (exit 3), never agreement.
if grep -q '^ *- name:' "$out/imported.yaml"; then
  (cd "$module" && "$bin" cruise --config "$out/imported.yaml" -T junit --no-progress .) > "$out/rulebearing.xml" 2> "$out/rulebearing.err"
  cruise_status=$?
  if ! grep -q '<testsuites' "$out/rulebearing.xml"; then
    oracle_error "$result" "$repo" "$sha" "$tool" "rulebearing cruise exited $cruise_status with no JUnit report: $(grep -v '^warning' "$out/rulebearing.err" | head -c 300)"
    exit 2
  fi
fi

python3 "$here/compare.py" java --reports "$out/reports" --imported "$out/imported.yaml" \
  --junit "$out/rulebearing.xml" --tests-dir "$module/$tests" --tests-shown "${dir:+$dir/}$tests" \
  --cwd "$module" --repo "$repo" --sha "$sha" --tool "$tool" --out "$result"
