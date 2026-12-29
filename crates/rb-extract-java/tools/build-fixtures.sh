#!/usr/bin/env bash
# Rebuilds the compiled fixtures of rb-extract-java. The class files are committed, because no
# test may need a JDK; the javap listings beside them are what the class-file reader is checked
# against.
#
#   tools/build-fixtures.sh <version>=<JAVA_HOME>...    # each builds Forms; 21 builds the shop,
#                                                       # 21 and 25 the coding-rules preset's fixture
#
# Plan 0006, Steps 2, 3 and 6.
set -euo pipefail

fixtures=$(cd "$(dirname "$0")/../tests/fixtures" && pwd)
shop="$fixtures/shop"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

home=""
newest=""
for pair in "$@"; do
  version=${pair%%=*}
  java=${pair#*=}
  if [[ "$version" == 21 ]]; then home=$java; fi
  if [[ "$version" == 25 ]]; then newest=$java; fi
  out="$fixtures/forms/$version"
  mkdir -p "$out"
  "$java/bin/javac" -g:source,lines -d "$out" "$fixtures/Forms.java"
  "$java/bin/javap" -c -p -s -cp "$out" Forms "Forms\$Reader" > "$out/Forms.javap"
done
[[ -n "$home" && -n "$newest" ]] || { echo "usage: $0 21=<JAVA_HOME> 25=<JAVA_HOME> [<version>=<JAVA_HOME>...]" >&2; exit 2; }

compile() { # <out> <class path> <flags> <source folder>
  local out=$1 path=$2 flags=$3 source=$4
  rm -rf "$out"
  mkdir -p "$out"
  local files=()
  while IFS= read -r file; do files+=("$file"); done < <(find "$source" -name '*.java' | sort)
  "$home/bin/javac" --release 17 -proc:none "$flags" -cp "$path" -d "$out" "${files[@]}"
}
compile "$work/kit" "" -g "$shop/vendor/kit"
compile "$work/absent" "" -g "$shop/vendor/absent"
"$home/bin/jar" --create --no-compress --date=2026-01-01T00:00:00Z --no-manifest \
  --file "$shop/m2/com/vendor/kit/1.0/kit-1.0.jar" -C "$work/kit" .
compile "$shop/core/out/classes" "$work/kit" -g "$shop/core/src/main/java"
compile "$shop/web/out/classes" "$work/kit:$work/absent:$shop/core/out/classes" -g "$shop/web/src/main/java"
compile "$shop/web/out/test-classes" "$work/kit:$shop/core/out/classes:$shop/web/out/classes" -g "$shop/web/src/test/java"

# Two Java modules in layers, which init, place and the module-info edges are tested on.
layers="$fixtures/layers"
compile "$layers/core/out/classes" "" -g "$layers/core/src/main/java"
rm -rf "$layers/web/out"
mkdir -p "$layers/web/out/classes"
find "$layers/web/src/main/java" -name '*.java' | sort > "$work/web-sources"
"$home/bin/javac" --release 17 -proc:none -g --module-path "$layers/core/out/classes" \
  -d "$layers/web/out/classes" "@$work/web-sources"

compile "$work/plain" "" -g "$shop/plain/src/main/java"
compile "$shop/plain/out/classes" "" -g:none "$shop/plain/src/main/java"
python3 -I - "$work/plain/com/shop/plain/Greeter.class" "$shop/plain/out/classes/com/shop/plain/Greeter.class" <<'PY'
import sys

source, target = sys.argv[1:]
java, kotlin = b"\x00\x0cGreeter.java", b"\x00\x0aGreeter.kt"
data = open(source, "rb").read()
assert data.count(java) == 1
open(target, "wb").write(data.replace(java, kotlin))
PY

# The preset rulebearing:java-coding-rules (crates/rb-cli/tests/java_coding_rules.rs).
rules="$fixtures/../../../rb-cli/tests/fixtures/java-coding-rules"
compile "$work/annotations" "" -g "$rules/vendor"
compile "$rules/out/classes" "$work/annotations" -g "$rules/src/main/java"
"$newest/bin/javac" --release 25 -proc:none -g -d "$rules/out/classes" \
  "$rules/src/main/java25/com/shop/streams/PrintsWithIo.java"
