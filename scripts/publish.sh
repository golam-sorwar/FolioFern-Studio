#!/usr/bin/env bash
# Publishes the draft of this version. Run by release.yml when the owner asked for it. Changes nothing
# unless a manual full CI run passed on the exact same main commit (with every mandatory job succeeding)
# and the draft holds exactly the installers of this build.
# publish.sh --check-draft | --check-publish | <folder with the installers and SHA256SUMS.txt>
set -euo pipefail
stop() { echo "::error::$*"; exit 1; }
export LC_ALL=C
version=$(jq -er .version apps/desktop/package.json)
tag="v$version"
grep -Fq "releases/download/$tag/" docs/release-notes.md || stop "The release page does not lead to $tag."
grep -Fxq "## New in $version" docs/release-notes.md || stop "Add release notes for $tag."

if [[ "$1" == --check-draft || "$1" == --check-publish ]]; then
  releases=$(gh release list --limit 100 --json tagName,isDraft)
  if jq -e --arg tag "$tag" 'any(.[]; .tagName == $tag and .isDraft == false)' <<< "$releases" >/dev/null; then
    stop "$tag is already public. Choose a new version and update the release notes, or run a trial."
  fi
  [[ "$1" != --check-draft ]] || exit 0
fi
[ "$GITHUB_REF" = refs/heads/main ] || stop "Only the main branch is published."

required_jobs=(
  "CI result"
  "preflight"
  "lint (ubuntu-24.04, --features ff-worker/heif)"
  "lint (windows-2022)"
  "test (ubuntu-24.04, true, linux-x64)"
  "test (macos-15, false, macos-apple-silicon)"
  "test (windows-2022, false)"
)

# Never substitute a green run from another commit or an untrusted trigger.
for ((attempt=0; ; attempt++)); do
  runs=$(gh api "repos/$GITHUB_REPOSITORY/actions/workflows/ci.yml/runs?head_sha=$GITHUB_SHA&branch=main&event=workflow_dispatch")
  state=$(jq -er 'if .total_count == 0 then "missing" else .workflow_runs[0].conclusion // "pending" end' <<< "$runs")
  case "$state" in
    success)
      run_id=$(jq -er '.workflow_runs[0].id' <<< "$runs")
      jobs=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$run_id/jobs?per_page=100")
      for job_name in "${required_jobs[@]}"; do
        job_state=$(jq -er --arg name "$job_name" '([.jobs[] | select(.name == $name)] | .[0].conclusion) // "missing"' <<< "$jobs")
        if [[ "$job_state" != success ]]; then
          stop "Mandatory CI job '$job_name' on $GITHUB_SHA is $job_state. Run full manual CI on main before publishing."
        fi
      done
      break ;;
    missing) stop "No manual CI run (workflow_dispatch) for $GITHUB_SHA on main. Run ci.yml manually on main before publishing." ;;
    pending)
      [[ "$1" != --check-publish ]] || exit 0
      (( attempt < 60 )) || stop "CI is still running. The draft stays private. Re-run the failed publish job after CI passes."
      echo "Waiting for CI on $GITHUB_SHA."
      sleep 30 ;;
    *) stop "CI on $GITHUB_SHA ended with $state. Fix or rerun CI before publishing." ;;
  esac
done
[[ "$1" != --check-publish ]] || exit 0
files=$(cd "$1" && pwd)

draft=$(gh release view "$tag" --json isDraft,targetCommitish,assets)
[ "$(jq -r .isDraft <<< "$draft")" = true ] || stop "$tag is already published."
[ "$(jq -r .targetCommitish <<< "$draft")" = "$GITHUB_SHA" ] || stop "The draft belongs to another commit."
diff <(cd "$files" && ls) <(jq -r '.assets[].name' <<< "$draft" | LC_ALL=C sort) || stop "The draft holds other files than this build."
got=$(mktemp -d)
trap 'rm -rf "$got"' EXIT
gh release download "$tag" --dir "$got"
cmp "$files/SHA256SUMS.txt" "$got/SHA256SUMS.txt" || stop "The checksums are not those of this build."
(cd "$got" && sha256sum --check --quiet SHA256SUMS.txt) || stop "A file of the draft is damaged."

gh release edit "$tag" --draft=false --latest
echo "Published $tag."
