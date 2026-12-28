#!/usr/bin/env bash
# The share of the Java oracles' classes that are attributed to a source file, and how much of it
# rests on the class file's own `SourceFile` attribute rather than on the class's name.
#
# Plan: docs/plans/pending/0006-java-archunit.md, Step 3 (99% or above is the exit criterion of 6B).
# Decision: docs/adr/0042-the-java-class-file-reader-is-hand-written.md.
#
# For every testbeds/manifest.yaml row whose tool is archunit: clone at the pinned SHA (outside this
# repository), run the row's `build`, cruise the checkout and write the receipt's counts to
# conformance/archunit/attribution/<owner>__<repo>.json. A repository that fails to clone or build
# is written with its error, left out of the pooled figure, and makes the script exit 1. Classes of another JVM language are
# counted in `skipped` and are not part of the figure: only Java is read (ADR-0041). Prints:
#   attribution: repos=N built=B error=E classes=C sourcefile=S inferred=I none=Z share=P sourcefile_only=Q
# and exits 1 when share is below 0.99 or a repository was not measured.
#
# RB_JAVA_CONTAINER=1 runs each build in an eclipse-temurin container of the row's `jdk` instead of
# with the JDK on the path, so nothing of the repository's build runs on this machine. Run one
# instance at a time over one checkout folder: Gradle locks its home.
# Usage: conformance/archunit/scripts/attribution.sh [owner/repo ...]
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
root="$(cd "$here/../.." && pwd -P)"
out="$here/attribution"
checkouts="${RB_TESTBED_CHECKOUTS:-${RUNNER_TEMP:-${TMPDIR:-/tmp}}/rulebearing-testbeds}"
mkdir -p "$out" "$checkouts"
checkouts="$(cd "$checkouts" && pwd -P)"

(cd "$root" && cargo build --quiet --release -p rb-cli) || exit 2
bin="$root/target/release/rulebearing"

rows() {
  python3 -c '
import sys, yaml
rows = yaml.safe_load(open(sys.argv[1]))["rows"]
wanted = set(sys.argv[2:])
for r in rows:
    if r["tool"] == "archunit" and (not wanted or r["repo"] in wanted):
        print(r["repo"], r["sha"], r["jdk"], r["build"], sep="\t")
' "$root/testbeds/manifest.yaml" "$@"
}

build() { # checkout, jdk, command
  if [ "${RB_JAVA_CONTAINER:-}" = "1" ]; then
    mkdir -p "$checkouts/.java-home"
    docker run --rm -e HOME=/home/build -e GRADLE_USER_HOME=/home/build/.gradle \
      -v "$checkouts/.java-home:/home/build" -v "$1:/work" -w /work \
      "eclipse-temurin:$2" bash -c "export MAVEN_OPTS=-Duser.home=/home/build; $3" < /dev/null
  else
    (cd "$1" && bash -c "$3" < /dev/null)
  fi
}

write_error() { # file, repo, sha, reason
  python3 -c 'import json, sys; json.dump({"repo": sys.argv[2], "sha": sys.argv[3], "error": sys.argv[4]}, open(sys.argv[1], "w"), indent=2)' "$@"
  echo >> "$1"
}

config="$(mktemp -d)"
trap 'rm -rf "$config"' EXIT
home="${HOME}"
if [ "${RB_JAVA_CONTAINER:-}" = "1" ]; then home="$checkouts/.java-home"; fi
printf 'languages:\n  java:\n    mavenRepository: "%s/.m2/repository"\n    gradleCache: "%s/.gradle/caches/modules-2/files-2.1"\noptions:\n  exclude: { path: "(^|/)node_modules/" }\nrules:\n  dependencies:\n    forbidden: []\n' \
  "$home" "$home" > "$config/rulebearing.yaml"

while IFS=$'\t' read -r repo sha jdk command; do
  slug="${repo//\//__}"
  checkout="$checkouts/$slug"
  file="$out/$slug.json"
  log="$checkouts/$slug.log"
  echo "attribution: $repo"
  if [ ! -d "$checkout/.git" ] || [ "$(git -C "$checkout" rev-parse HEAD 2>/dev/null)" != "$sha" ]; then
    rm -rf "$checkout" && mkdir -p "$checkout"
    if ! { git -C "$checkout" init --quiet &&
           git -C "$checkout" remote add origin "https://github.com/$repo.git" &&
           git -C "$checkout" fetch --quiet --depth 1 origin "$sha" &&
           git -C "$checkout" -c advice.detachedHead=false checkout --quiet FETCH_HEAD; } > "$log" 2>&1; then
      write_error "$file" "$repo" "$sha" "clone failed"
      continue
    fi
  fi
  if ! build "$checkout" "$jdk" "$command" > "$log" 2>&1; then
    write_error "$file" "$repo" "$sha" "the build failed"
    tail -n 20 "$log"
    continue
  fi
  # Extraction only: the configuration has no rule.
  if ! (cd "$checkout" && "$bin" cruise --no-progress --config "$config/rulebearing.yaml" -T json) \
      > "$log.json" 2>> "$log"; then
    write_error "$file" "$repo" "$sha" "the cruise failed"
    tail -n 20 "$log"
    continue
  fi
  python3 -I - "$log.json" "$file" "$repo" "$sha" <<'PY'
import json, sys
receipt = json.load(open(sys.argv[1]))["summary"]["inspected"]["java"]
keep = ("discovery", "projects", "jdkVersion", "classFiles", "jars", "files", "attribution", "skipped")
row = {"repo": sys.argv[3], "sha": sys.argv[4], **{k: receipt[k] for k in keep if k in receipt}}
with open(sys.argv[2], "w") as out:
    json.dump(row, out, indent=2)
    out.write("\n")
PY
done < <(rows "$@")

python3 -I - "$out" <<'PY'
import glob, json, os, sys
repos = built = errors = 0
total = dict(sourcefile=0, inferred=0, none=0)
for path in sorted(glob.glob(os.path.join(sys.argv[1], "*.json"))):
    row = json.load(open(path))
    repos += 1
    if "error" in row:
        errors += 1
        continue
    built += 1
    for key in total:
        total[key] += row["attribution"].get(key, 0)
classes = sum(total.values())
share = (total["sourcefile"] + total["inferred"]) / classes if classes else 0
only = total["sourcefile"] / classes if classes else 0
print(f"attribution: repos={repos} built={built} error={errors} classes={classes} "
      f"sourcefile={total['sourcefile']} inferred={total['inferred']} none={total['none']} "
      f"share={share:.4f} sourcefile_only={only:.4f}")
sys.exit(0 if share >= 0.99 and not errors else 1)
PY
