#!/usr/bin/env bash
# Runs the rulebearing-junit5 tests against the built binary, held to the 70% line floor of
# docs/adr/0018-test-coverage-threshold.md, with the launcher it depends on.
# Plan: docs/plans/pending/0006-java-archunit.md, Step 10 (6F).
#
# Usage: adapters/java/test.sh
#   RULEBEARING_BINARY  the binary the tests run; default target/release/rulebearing, built with
#                       `cargo build --release -p rb-cli` when it is absent.
#   JAVA_HOME           JDK 21 or later.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)"
if [ -z "${RULEBEARING_BINARY:-}" ]; then
  RULEBEARING_BINARY="$root/target/release/rulebearing"
  if [ ! -x "$RULEBEARING_BINARY" ]; then
    cargo build --release --locked -p rb-cli --manifest-path "$root/Cargo.toml"
  fi
fi
export RULEBEARING_BINARY
echo "== binary: $("$RULEBEARING_BINARY" --version)"
exec "$root/wrappers/maven/mvnw" -B -ntp -f "$root/wrappers/maven/pom.xml" -pl :rulebearing-junit5 -am verify
