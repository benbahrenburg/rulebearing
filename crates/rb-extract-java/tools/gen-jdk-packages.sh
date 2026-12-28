#!/usr/bin/env bash
# Regenerates the JDK snapshots in src/jdk from installed JDKs: the packages of each, and the
# public java.* and javax.* types of the newest.
#
#   tools/gen-jdk-packages.sh <version>=<JAVA_HOME>...     # 8=/opt/jdk8 11=/opt/jdk11 ...
#
# Version 8 must be among them: its javac builds the one class file that runs on them all.
# Plan 0006, Step 2; docs/adr/0042-the-java-class-file-reader-is-hand-written.md.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
out="$here/../src/jdk"
build=$(mktemp -d)
trap 'rm -rf "$build"' EXIT

declare -a versions=()
eight="" newest=0 newest_home=""
for pair in "$@"; do
  version=${pair%%=*} home=${pair#*=}
  [[ -x "$home/bin/java" ]] || { echo "no $home/bin/java" >&2; exit 2; }
  versions+=("$pair")
  if [[ "$version" == 8 ]]; then eight=$home; fi
  if ((version > newest)); then newest=$version newest_home=$home; fi
done
[[ -n "$eight" ]] || { echo "usage: $0 8=<JAVA_HOME> [<version>=<JAVA_HOME>...]" >&2; exit 2; }

"$eight/bin/javac" -d "$build" "$here/JdkSnapshot.java"
for pair in "${versions[@]}"; do
  LC_ALL=C "${pair#*=}/bin/java" -cp "$build" JdkSnapshot packages > "$out/${pair%%=*}.txt"
done
LC_ALL=C "$newest_home/bin/java" -cp "$build" JdkSnapshot types > "$out/types.txt"
wc -l "$out"/*.txt
