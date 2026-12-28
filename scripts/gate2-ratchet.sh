#!/usr/bin/env bash
# The gate 2 ratchet, by the name it had before gate 3: scripts/conformance-ratchet.sh 2.
#
# Plan: docs/plans/implemented/0002-wave-2-dotnet-python-element-rules.md, Step 7.
# Usage: scripts/gate2-ratchet.sh [base-ref]
set -euo pipefail
exec "$(dirname "${BASH_SOURCE[0]}")/conformance-ratchet.sh" 2 "$@"
