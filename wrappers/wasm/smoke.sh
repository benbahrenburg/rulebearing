#!/usr/bin/env bash
# Installs a packed `rulebearing-wasm` tarball into an empty project and holds it to the command
# line's committed output: smoke.mjs, with the repository's playground fixtures.
# Decision: docs/adr/0089-the-wasm-module-is-published-as-rulebearing-wasm.md.
# Usage: wrappers/wasm/smoke.sh <tarball>
set -euo pipefail

if [ "$#" -ne 1 ]; then echo "usage: wrappers/wasm/smoke.sh <tarball>" >&2; exit 2; fi
tarball="$(cd "$(dirname "$1")" && pwd -P)/$(basename "$1")"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
project="$(mktemp -d)"
trap 'rm -rf "$project"' EXIT
cp "$here/smoke.mjs" "$project/"
cd "$project"
npm init -y > /dev/null
npm install --no-audit --no-fund --silent "$tarball"
node smoke.mjs "$here/../../crates/rb-wasm/tests/fixtures"
