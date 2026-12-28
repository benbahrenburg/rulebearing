#!/usr/bin/env bash
# Runs a fuzz target for a time budget, seeded with the committed fixtures.
# Plan: docs/plans/implemented/0000-wave-0-spike.md, Step 9. Workflow: .github/workflows/fuzz.yml.
# Usage: fuzz/run.sh [target] [seconds]   (targets: metadata_reader, ecma335, pdb, config_js, config_data, cache_manifest, plantuml_parser, classfile, jar; default metadata_reader, 600)
# Needs a nightly toolchain and cargo-fuzz (`cargo install cargo-fuzz`).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
target="${1:-metadata_reader}"
seconds="${2:-600}"
mkdir -p "corpus/$target"
case "$target" in
  metadata_reader)
    cp ../conformance/archunitnet/fixtures/TestAssembly.dll ../conformance/archunitnet/fixtures/TestAssembly.pdb "corpus/$target/" ;;
  ecma335)
    cp ../conformance/archunitnet/fixtures/TestAssembly.dll ../crates/rb-extract-dotnet/tests/fixtures/sample/built/Sample.dll ../crates/rb-extract-dotnet/tests/fuzz-regressions/*.bin "corpus/$target/" ;;
  pdb)
    cp ../conformance/archunitnet/fixtures/TestAssembly.pdb ../crates/rb-extract-dotnet/tests/fixtures/sample/built/Sample.pdb "corpus/$target/" ;;
  config_js)
    cp ../presets/dependency-cruiser/*.cjs "corpus/$target/" ;;
  config_data)
    cp ../presets/rulebearing/*.yaml ../crates/rb-config/tests/lint/*.yaml "corpus/$target/" ;;
  plantuml_parser)
    cp ../conformance/archunitnet/diagrams/*.puml ../crates/rb-report/tests/fixtures/plantuml/*.puml "corpus/$target/" ;;
  classfile)
    find ../crates/rb-extract-java/tests/fixtures -name '*.class' -size -8k | while read -r class; do
      cp "$class" "corpus/$target/$(shasum "$class" | cut -c1-16)"
    done ;;
  jar)
    cp ../crates/rb-extract-java/tests/fixtures/shop/m2/com/vendor/kit/1.0/kit-1.0.jar "corpus/$target/" ;;
esac
# The host triple explicitly: a prebuilt cargo-fuzz (as CI installs it) is a musl binary and would
# otherwise default to musl, where the address sanitizer cannot run.
host="$(rustc +nightly -vV | sed -n 's/^host: //p')"
cargo +nightly fuzz run --target "$host" "$target" "corpus/$target" -- -max_total_time="$seconds" -rss_limit_mb=2048
