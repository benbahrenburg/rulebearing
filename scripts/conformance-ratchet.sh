#!/usr/bin/env bash
# The ratchet of the ported gates: compared with the base branch, a suite's unported.json may not
# grow, and once the plan that ports the suite has moved to docs/plans/implemented/ no entry may
# still be `not-yet`.
#
#   gate 2: conformance/archunitnet and conformance/netarchtest, plan 0002
#   gate 3: conformance/archunit, plan 0006
#
# Plans: docs/plans/implemented/0002-wave-2-dotnet-python-element-rules.md, Step 7 (the
# `gate2-ratchet` check); docs/plans/pending/0006-java-archunit.md, Step 7 (`gate3-ratchet`).
# Decision: docs/adr/0009-conformance-suites-as-specification.md.
# Usage: scripts/conformance-ratchet.sh <2|3> [base-ref]
#        (default base: origin/$GITHUB_BASE_REF, else origin/main)
#
# As in scripts/ratchets.sh, counts are compared only when the base was recorded at the same pin.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
case "${1:-}" in
  2) suites=(archunitnet netarchtest) plan=0002 ;;
  3) suites=(archunit) plan=0006 ;;
  *) echo "usage: scripts/conformance-ratchet.sh <2|3> [base-ref]" >&2; exit 2 ;;
esac
name="gate$1-ratchet"
base="${2:-origin/${GITHUB_BASE_REF:-main}}"
implemented=0
if compgen -G "docs/plans/implemented/$plan-*.md" > /dev/null; then
  implemented=1
fi

status=0
for suite in "${suites[@]}"; do
  file="conformance/$suite/unported.json"
  now="$(python3 -c 'import json, sys; print(len(json.load(open(sys.argv[1]))["entries"]))' "$file")"
  was="$(git show "$base:$file" 2>/dev/null | python3 -c '
import json, sys
base = json.loads(sys.stdin.read())
now = json.load(open(sys.argv[1]))
if base.get("pin") == now.get("pin"):
    print(len(base["entries"]))
' "$file" 2>/dev/null || true)"
  if [ -z "$was" ]; then
    echo "$name: $base has no $file at this pin; this change sets the starting count ($now)"
  elif [ "$now" -gt "$was" ]; then
    echo "::error::$file grew from $was to $now entries; it may only shrink (ADR-0009)"
    status=1
  fi
  echo "$name: $suite unported base=${was:-none} now=$now"
  if [ "$implemented" = 1 ]; then
    left="$(python3 -c '
import json, sys
for e in json.load(open(sys.argv[1]))["entries"]:
    if e["reason"].startswith("not-yet"):
        print(e["source"], e["test"] + ":", e["reason"])
' "$file")"
    if [ -n "$left" ]; then
      echo "::error::plan $plan is implemented but $file still has not-yet entries:"
      echo "$left"
      status=1
    fi
  fi
done
exit "$status"
