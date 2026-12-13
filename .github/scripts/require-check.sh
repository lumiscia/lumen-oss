#!/usr/bin/env bash
set -euo pipefail

workflow=$1 branch=$2 sha=$3 event=$4
result=$(gh api --method GET "repos/$GITHUB_REPOSITORY/actions/workflows/$workflow/runs" \
  -f branch="$branch" -f head_sha="$sha" -f event="$event" -f per_page=1 \
  --jq '.workflow_runs[0].conclusion // "missing or incomplete"')
if [[ "$result" != success ]]; then
  echo "::error::$workflow on $branch at $sha is $result"
  exit 1
fi
