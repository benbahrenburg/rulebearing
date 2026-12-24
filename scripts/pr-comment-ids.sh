#!/usr/bin/env bash
# Prints `ids=<id>[,<id>...]`: the comments on a pull request of this repository that carry the
# marker of `rulebearing pr-comment`. Used by .github/workflows/pr-comment.yml.
# Plan: docs/plans/pending/0004-wave-4-reach.md, Step 7. Usage: scripts/pr-comment-ids.sh <number>
set -euo pipefail
number="${1:?usage: scripts/pr-comment-ids.sh <pull request number>}"
ids="$(gh api --paginate "repos/${GITHUB_REPOSITORY:?}/issues/$number/comments" \
  --jq '.[] | select(.body | startswith("<!-- rulebearing:pr-comment v1 -->")) | .id')"
echo "ids=$(paste -sd, - <<< "$ids")"
