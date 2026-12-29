#!/usr/bin/env bash
# Packs `rulebearing-wasm` for npm: crates/rb-wasm compiled for wasm32-unknown-unknown, bound with
# `wasm-bindgen --target web`, and staged with the Node entry, the README and the licence at one
# version. Nothing in the source tree is edited: the version is stamped into the staged copy.
# Decision: docs/adr/0089-the-wasm-module-is-published-as-rulebearing-wasm.md. Procedure: docs/release.md.
# Plan: docs/plans/pending/0004-wave-4-reach.md, § 1.12.
#
# Usage: wrappers/wasm/pack.sh <version> <out-dir>
#   <version>  the release version, which must be the workspace's; a leading v is removed
# Writes <out-dir>/rulebearing-wasm-<version>.tgz and prints its path. Needs the
# wasm32-unknown-unknown target, wasm-bindgen 0.2.130 (the version the workspace pins) and npm.
set -euo pipefail

if [ "$#" -ne 2 ]; then echo "usage: wrappers/wasm/pack.sh <version> <out-dir>" >&2; exit 2; fi
version="${1#v}"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
root="$(cd "$here/../.." && pwd -P)"
workspace="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml")"
if [ "$version" != "$workspace" ]; then
  echo "pack.sh: $version is not the workspace version $workspace, which the module's version() prints" >&2
  exit 2
fi
mkdir -p "$2"
out="$(cd "$2" && pwd -P)"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT

target="${CARGO_TARGET_DIR:-$root/target}"
cargo build --manifest-path "$root/Cargo.toml" --release -p rb-wasm --target wasm32-unknown-unknown >&2
wasm-bindgen --target web --out-dir "$stage" "$target/wasm32-unknown-unknown/release/rb_wasm.wasm" >&2
cp "$here/package.json" "$here/node.js" "$here/README.md" "$root/LICENSE" "$stage/"
(cd "$stage" && npm pkg set "version=$version")
npm pack "$stage" --pack-destination "$out" --silent >&2
tarball="$out/rulebearing-wasm-$version.tgz"
[ -f "$tarball" ] || { echo "pack.sh: npm wrote no $tarball" >&2; exit 1; }
echo "$tarball"
