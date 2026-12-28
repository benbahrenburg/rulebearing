#!/usr/bin/env bash
# Regenerates the graphs of the element, slice and diagram recipes from the two sample sources
# beside them, with the extractors a user runs:
#
#   _dotnet-shop/   built with the .NET SDK, then read from its assemblies and PDBs
#   _python-svc/    read as it is
#
# Each graph keeps `modules` and `code`, with an empty summary: the recorded options hold this
# machine's paths, and `cruise --graph` writes its own. Run cookbook/guards/run.sh afterwards.
#
#   cookbook/guards/extract.sh
#
# The binary is $RB, or target/release/rulebearing. Needs jq and the .NET SDK 10.
# Plan: docs/plans/implemented/0005-guard-catalogue.md, Step 8. Requirements:
# docs/prd.md#fr-rule-03, docs/prd.md#fr-rule-04, docs/prd.md#fr-rule-05.
# Decision: docs/adr/0011-read-dotnet-assemblies-not-source.md.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
rb="${RB:-$here/../../target/release/rulebearing}"
rb="$(cd "$(dirname "$rb")" && pwd -P)/$(basename "$rb")"
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT

# extract <folder> <configuration> <slug>...: one graph, written to each fixture.
extract() {
    local folder="$1" config="$2"
    shift 2
    printf '%s\n' "$config" > "$scratch/extract.yaml"
    (cd "$folder" && "$rb" cruise --config "$scratch/extract.yaml" -T json .) > "$scratch/graph.json"
    local slug
    for slug in "$@"; do
        jq '{modules, summary: {violations: [], error: 0, warn: 0, info: 0, ignore: 0,
                totalCruised: .summary.totalCruised,
                totalDependenciesCruised: .summary.totalDependenciesCruised,
                optionsUsed: {}}, code}' "$scratch/graph.json" > "$here/$slug/graph.json"
        echo "wrote $slug/graph.json"
    done
}

cp -R "$here/_dotnet-shop" "$here/_python-svc" "$scratch/"
shop="$scratch/_dotnet-shop"
dotnet() { command dotnet "$@" --nologo --verbosity quiet; }

# assembly <name> <slug>...
assembly() {
    local name="$1"
    shift
    dotnet build "$shop/src/$name/$name.csproj" --configuration Release
    extract "$shop" "languages: { dotnet: { assemblies: [\"src/$name/bin/Release/net10.0/$name.dll\"] } }" "$@"
}

assembly Shop.Application handlers-are-internal-and-sealed
assembly Shop.Web controllers-are-named-and-placed
assembly Shop.Api endpoints-do-not-return-http-response-message
assembly Shop.Domain domain-entities-are-immutable
assembly Shop.Modules slices-bounded-contexts diagram-components
extract "$scratch/_python-svc" 'languages: { python: {} }' public-python-functions-are-snake-case
