#!/usr/bin/env bash
# Packs the Java packages at one version into a Maven repository directory: the launcher and its
# platform jars (`rulebearing`), `rulebearing-maven-plugin` and `rulebearing-junit5`, each with its
# pom, sources, javadoc and checksums (docs/release.md; docs/adr/0044-maven-central-coordinates.md).
# smoke.sh installs from that directory and publish.sh sends the same files to Maven Central.
# Plan: docs/plans/pending/0006-java-archunit.md, Step 10 (6F).
#
# Usage:
#   wrappers/maven/pack.sh <dist-dir> <version> <out-dir>
#       the release: every platform jar, from the six archives rulebearing-<target>.tar.gz.
#   wrappers/maven/pack.sh --binary <path> <version> <out-dir>
#       this machine's platform jar alone, from one local binary, for the smoke test.
# Needs JAVA_HOME at JDK 21 or later. Prints the repository directory.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
root="$(cd "$here/../.." && pwd -P)"

# The classifier for each release target: the matrix of .github/workflows/release.yml, and
# Platform.java.
targets=(
  "linux-x64 x86_64-unknown-linux-gnu"
  "linux-x64-musl x86_64-unknown-linux-musl"
  "linux-arm64 aarch64-unknown-linux-gnu"
  "macos-arm64 aarch64-apple-darwin"
  "macos-x64 x86_64-apple-darwin"
  "windows-x64 x86_64-pc-windows-msvc"
)

binary=""
if [ "${1:-}" = "--binary" ]; then
  binary="${2:?--binary needs a path}"
  shift 2
fi
if { [ -n "$binary" ] && [ $# -ne 2 ]; } || { [ -z "$binary" ] && [ $# -ne 3 ]; }; then
  sed -n '/^# Usage:/,/^# Needs/p' "$0" >&2
  exit 2
fi
archives=""
if [ -z "$binary" ]; then
  archives="$(cd "$1" && pwd -P)"
  shift
fi
version="$1"
mkdir -p "$2"
out="$(cd "$2" && pwd -P)"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# stage <classifier> <binary>: one platform jar's content.
stage() {
  local jar="$work/binaries/$1" name=rulebearing
  [ "$1" = windows-x64 ] && name=rulebearing.exe
  mkdir -p "$jar/rulebearing/$1" "$jar/META-INF"
  cp "$2" "$jar/rulebearing/$1/$name"
  cp "$root/LICENSE" "$jar/META-INF/LICENSE"
}

if [ -n "$binary" ]; then
  case "$(uname -s)-$(uname -m)" in
    Darwin-arm64) classifier=macos-arm64 ;;
    Darwin-x86_64) classifier=macos-x64 ;;
    Linux-x86_64)
      classifier=linux-x64
      if [ -e /lib/ld-musl-x86_64.so.1 ]; then classifier=linux-x64-musl; fi
      ;;
    Linux-aarch64 | Linux-arm64) classifier=linux-arm64 ;;
    MINGW*-x86_64 | MSYS*-x86_64 | CYGWIN*-x86_64) classifier=windows-x64 ;;
    *) echo "pack.sh: no release target for $(uname -s) $(uname -m)" >&2; exit 2 ;;
  esac
  stage "$classifier" "$binary"
else
  for entry in "${targets[@]}"; do
    read -r classifier target <<<"$entry"
    archive="$archives/rulebearing-$target.tar.gz"
    if [ ! -f "$archive" ]; then
      echo "pack.sh: $archive is missing; a release needs every target" >&2
      exit 1
    fi
    mkdir -p "$work/$target"
    tar -xzf "$archive" -C "$work/$target"
    name=rulebearing
    [ "$classifier" = windows-x64 ] && name=rulebearing.exe
    stage "$classifier" "$work/$target/$name"
  done
fi

# Java on Windows reads C:/..., not the shell's /c/...
native() { if command -v cygpath >/dev/null; then cygpath -m "$1"; else printf '%s\n' "$1"; fi; }
"$here/mvnw" -B -ntp -q -f "$(native "$here/pom.xml")" clean deploy -DskipTests \
  "-Drevision=$version" \
  "-Drulebearing.binaries=$(native "$work/binaries")" \
  "-DaltDeploymentRepository=packed::file://$(native "$out" | sed 's|^\([A-Za-z]:\)|/\1|')" >&2

group="$out/io/github/benbahrenburg"
wanted=("rulebearing-maven-plugin/$version/rulebearing-maven-plugin-$version.jar"
  "rulebearing-junit5/$version/rulebearing-junit5-$version.jar"
  "rulebearing/$version/rulebearing-$version.jar")
for jar in "$work"/binaries/*; do
  wanted+=("rulebearing/$version/rulebearing-$version-$(basename "$jar").jar")
done
for file in "${wanted[@]}"; do
  if [ ! -f "$group/$file" ]; then
    echo "pack.sh: the build did not write $group/$file" >&2
    exit 1
  fi
done
echo "$out"
