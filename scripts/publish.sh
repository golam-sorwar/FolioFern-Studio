#!/usr/bin/env bash
# Publishes the draft of this version. Run by release.yml when the owner asked for it. Changes nothing
# unless all tests passed on the same commit and the draft holds exactly the installers of this build.
# publish.sh <folder with the installers and SHA256SUMS.txt>
set -euo pipefail
stop() { echo "::error::$*"; exit 1; }
files=$(cd "$1" && pwd)
tag="v$(jq -r .version apps/desktop/package.json)"
[ "$GITHUB_REF" = refs/heads/main ] || stop "Only the main branch is published."
grep -q "releases/download/$tag/" docs/release-notes.md || stop "The release page does not lead to $tag."

passed=$(gh api "repos/$GITHUB_REPOSITORY/actions/workflows/ci.yml/runs?head_sha=$GITHUB_SHA&branch=main&event=push" \
  --jq '.workflow_runs[0].conclusion // "not finished"')
[ "$passed" = success ] || stop "The tests of this commit have the state: $passed. The draft stays. When they passed, run this job again."

draft=$(gh release view "$tag" --json isDraft,targetCommitish,assets)
[ "$(jq -r .isDraft <<< "$draft")" = true ] || stop "$tag is already published."
[ "$(jq -r .targetCommitish <<< "$draft")" = "$GITHUB_SHA" ] || stop "The draft belongs to another commit."
diff <(cd "$files" && ls) <(jq -r '.assets[].name' <<< "$draft" | LC_ALL=C sort) || stop "The draft holds other files than this build."
got=$(mktemp -d)
gh release download "$tag" --dir "$got"
cmp "$files/SHA256SUMS.txt" "$got/SHA256SUMS.txt" || stop "The checksums are not those of this build."
(cd "$got" && sha256sum --check --quiet SHA256SUMS.txt) || stop "A file of the draft is damaged."

gh release edit "$tag" --draft=false --latest
echo "Published $tag."
