#!/usr/bin/env bash
# Conformance gate 3: every committed fixture is present and matches its hash, no class file or
# source is committed without one, ArchUnit's licence and notice are beside them, ported.json
# counts the cases in ported/*.yaml, and unported.json holds only the three reasons the plan
# allows, each entry with the upstream test it comes from.
#
# Plan: docs/plans/pending/0006-java-archunit.md, Step 7 (the `conformance-gate-3` job).
# Decisions: docs/adr/0009-conformance-suites-as-specification.md, docs/adr/0019-mit-licence.md.
# The cases run in crates/rb-rules/tests/gate3.rs; the graphs are held to the fixtures by
# crates/rb-extract-java/tests/gate3_graphs.rs.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)/conformance/archunit"

fail() { echo "gate3: $*" >&2; exit 1; }

for file in PIN ported.json unported.json fixtures/LICENSE fixtures/NOTICE fixtures/PROVENANCE.md fixtures/SHA256SUMS graphs/archunit.json graphs/jdk.json \
  examples/LICENSE examples/NOTICE examples/SHA256SUMS examples/expected.json; do
  [ -f "$file" ] || fail "missing $file; run conformance/archunit/scripts/port.sh"
done
grep -q "$(cat PIN)" fixtures/PROVENANCE.md || fail "fixtures/PROVENANCE.md does not name the version in PIN"
for folder in fixtures examples; do
  grep -q "Apache License" "$folder/LICENSE" || fail "$folder/LICENSE is not the Apache-2.0 licence"
  grep -q "ArchUnit" "$folder/NOTICE" || fail "$folder/NOTICE is not ArchUnit's"
  (cd "$folder" && shasum -a 256 --check --status SHA256SUMS) || fail "$folder: the files do not match SHA256SUMS"
  diff <(cd "$folder" && find . -type f \( -name '*.class' -o -name '*.java' -o -name '*.puml' -o -path './tests/*' \) | cut -c3- | LC_ALL=C sort) \
    <(cut -c67- "$folder/SHA256SUMS" | LC_ALL=C sort) >&2 \
    || fail "$folder/SHA256SUMS does not list exactly the files of ArchUnit's under $folder"
done

python3 -I - <<'PY' || fail "ported.json, unported.json or ported/*.yaml is invalid; rerun conformance/archunit/tools/port_archunit.py"
import glob, json, re, sys
pin = open("PIN").read().strip()
data = json.load(open("ported.json"))
unported = json.load(open("unported.json"))
for name, file in (("ported.json", data), ("unported.json", unported), ("examples/expected.json", json.load(open("examples/expected.json")))):
    if file.get("pin") != pin:
        sys.exit(f"{name}: pin does not match PIN")
reasons = {"custom-predicate": 0, "custom-condition": 0, "api-only": 0}
for index, entry in enumerate(unported["entries"]):
    where = f"unported.json entries[{index}]"
    if set(entry) != {"source", "test", "rule", "reason"} or not all(isinstance(v, str) for v in entry.values()):
        sys.exit(f"{where} must have exactly source, test, rule and reason")
    if not entry["test"]:
        sys.exit(f"{where}: test must name the upstream test")
    if not re.fullmatch(r"archunit/src/test/java/com/tngtech/archunit/(lang|library)/[\w/]+\.java", entry["source"]):
        sys.exit(f"{where}: source must be a lang or library test of ArchUnit")
    if entry["reason"] not in reasons:
        sys.exit(f"{where}: reason must be one of {', '.join(reasons)}")
    reasons[entry["reason"]] += 1
# One case per `"id":` line, the tool's fixed layout.
cases = sum(len(re.findall(r'^   "id": "', open(p, encoding="utf-8").read(), re.MULTILINE)) for p in glob.glob("ported/*.yaml"))
if data["ported"] != cases:
    sys.exit(f"ported is {data['ported']}, but ported/*.yaml holds {cases} cases")
if data["total"] != cases + len(unported["entries"]):
    sys.exit(f"total is {data['total']}, but there are {cases} cases and {len(unported['entries'])} unported entries")
print(f"gate3: ArchUnit {pin} verified; ported={cases} total={data['total']} unported=" + " ".join(f"{k}:{v}" for k, v in reasons.items()))
PY
