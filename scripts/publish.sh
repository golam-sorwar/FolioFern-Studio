#!/usr/bin/env bash
# Promotes an already accepted private draft release without rebuilding. Changes nothing unless
# invoked on the exact current main commit for golam-sorwar/QuireHut, the referenced draft workflow
# run and all its artifacts/jobs match and succeeded, a manual full CI run passed on the exact same
# commit, the reconstructed SHA256SUMS.txt digest matches PROMOTE_MANIFEST_SHA256, and the draft
# holds the exact verified 16-file release set. The version tag must not exist yet: GitHub would keep
# it where it is and publish the draft on that commit.
# publish.sh --check-draft | --check-publish | <folder with the 16 release files>
set -euo pipefail
stop() { echo "::error::$*"; exit 1; }
export LC_ALL=C
(( $# == 1 )) || stop "Usage: publish.sh --check-draft | --check-publish | <folder>"
expected_repo="golam-sorwar/QuireHut"
version=$(jq -er .version apps/desktop/package.json)
tag="v$version"
grep -Fq "releases/download/$tag/" docs/release-notes.md || stop "The release page does not lead to $tag."
grep -Fxq "## New in $version" docs/release-notes.md || stop "Add release notes for $tag."

check_unpublished() {
  local releases public drafts stray
  releases=$(gh release list --limit 100 --json tagName,isDraft)
  public=$(jq -r --arg tag "$tag" 'any(.[]; .tagName == $tag and .isDraft == false)' <<< "$releases")
  [ "$public" = false ] || stop "$tag is already public. Choose a new version and update the release notes, or run a trial."
  drafts=$(jq -r --arg tag "$tag" '[.[] | select(.tagName == $tag and .isDraft == true)] | length' <<< "$releases")
  (( drafts <= 1 )) || stop "More than one draft exists for $tag. Remove the extra draft before continuing."
  stray=$(gh api "repos/$expected_repo/git/matching-refs/tags/$tag" | jq -r --arg ref "refs/tags/$tag" 'any(.[]; .ref == $ref)')
  [ "$stray" = false ] || stop "The tag $tag already exists. A draft would be published on its commit. Choose a new version."
}

check_unpublished
[[ "$1" != --check-draft ]] || exit 0

[ "${GITHUB_REPOSITORY:-}" = "$expected_repo" ] || stop "Unexpected repository '${GITHUB_REPOSITORY:-}'. Only $expected_repo is published."
[ "${GITHUB_REF:-}" = refs/heads/main ] || stop "Only the main branch is published."

[[ "${PROMOTE_RUN_ID:-}" =~ ^[1-9][0-9]*$ ]] || stop "PROMOTE_RUN_ID must be a positive integer run ID."
[[ "${PROMOTE_RUN_ATTEMPT:-}" =~ ^[1-9][0-9]*$ ]] || stop "PROMOTE_RUN_ATTEMPT must be a positive integer attempt number."
[[ "${PROMOTE_SHA:-}" =~ ^[0-9a-f]{40}$ ]] || stop "PROMOTE_SHA must be a full 40-character lowercase hex commit SHA."
[[ "${PROMOTE_DRAFT_ID:-}" =~ ^[1-9][0-9]*$ ]] || stop "PROMOTE_DRAFT_ID must be a positive integer release ID."
[[ "${PROMOTE_MANIFEST_SHA256:-}" =~ ^[0-9a-f]{64}$ ]] || stop "PROMOTE_MANIFEST_SHA256 must be a 64-character lowercase hex SHA-256 digest."
[ "${GITHUB_SHA:-}" = "$PROMOTE_SHA" ] || stop "GITHUB_SHA (${GITHUB_SHA:-}) does not match PROMOTE_SHA ($PROMOTE_SHA)."

check_main_head() {
  local main_sha
  main_sha=$(gh api "repos/$GITHUB_REPOSITORY/commits/main" --jq .sha)
  [ "$main_sha" = "$PROMOTE_SHA" ] || stop "Branch main has moved to $main_sha (expected $PROMOTE_SHA). Refusing to promote from a stale commit."
}

check_main_head

# Verify the referenced draft run belongs to this repository's release.yml on main and succeeded on the exact attempt.
draft_run=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$PROMOTE_RUN_ID")
draft_run_check=$(jq -r \
  --arg repo "$expected_repo" \
  --arg id "$PROMOTE_RUN_ID" \
  --arg attempt "$PROMOTE_RUN_ATTEMPT" \
  --arg sha "$PROMOTE_SHA" '
  if (.id | tostring) != $id then "wrong run ID"
  elif .repository.full_name != $repo then "wrong repository (\(.repository.full_name))"
  elif .path != ".github/workflows/release.yml" then "wrong workflow (\(.path))"
  elif .event != "workflow_dispatch" then "wrong event (\(.event))"
  elif .head_branch != "main" then "wrong branch (\(.head_branch))"
  elif .head_sha != $sha then "wrong commit (\(.head_sha))"
  elif (.run_attempt | tostring) != $attempt then "wrong run attempt (\(.run_attempt))"
  elif .status != "completed" or .conclusion != "success" then "run status is \(.status)/\(.conclusion // "pending")"
  else "ok"
  end' <<< "$draft_run")
[ "$draft_run_check" = ok ] || stop "Draft run $PROMOTE_RUN_ID rejected: $draft_run_check."

required_draft_jobs=(
  "plan"
  "media"
  "build (ubuntu-24.04, linux-x64)"
  "build (macos-15, macos-apple-silicon)"
  "build-intel (macos-15-intel, macos-intel)"
  "build-windows (windows-2022, windows-x64)"
  "draft"
)
draft_jobs=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$PROMOTE_RUN_ID/attempts/$PROMOTE_RUN_ATTEMPT/jobs?per_page=100")
draft_jobs_total=$(jq -r '.total_count // (.jobs | length)' <<< "$draft_jobs")
(( draft_jobs_total <= 100 )) || stop "Draft run $PROMOTE_RUN_ID reported more than 100 jobs."
for job_name in "${required_draft_jobs[@]}"; do
  job_state=$(jq -r --arg name "$job_name" '([.jobs[] | select(.name == $name)] | if length == 1 then .[0].conclusion // "pending" elif length == 0 then "missing" else "duplicate" end)' <<< "$draft_jobs")
  if [[ "$job_state" != success ]]; then
    stop "Mandatory draft job '$job_name' in run $PROMOTE_RUN_ID (attempt $PROMOTE_RUN_ATTEMPT) is $job_state."
  fi
done

required_artifacts=(
  "installer-media-source"
  "installer-linux-x64"
  "installer-macos-apple-silicon"
  "installer-macos-intel"
  "installer-windows-x64"
)
artifacts_json=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$PROMOTE_RUN_ID/artifacts?per_page=100")
artifacts_total=$(jq -r '.total_count // (.artifacts | length)' <<< "$artifacts_json")
(( artifacts_total <= 100 )) || stop "Draft run $PROMOTE_RUN_ID reported more than 100 artifacts."
for artifact_name in "${required_artifacts[@]}"; do
  artifact_state=$(jq -r --arg name "$artifact_name" '
    ([.artifacts[] | select(.name == $name)] |
      if length == 0 then "missing"
      elif length > 1 then "duplicate"
      elif .[0].expired != false then "expired"
      elif (.[0].size_in_bytes // 0) <= 0 then "empty"
      elif ((.[0].id | tostring) | test("^[1-9][0-9]*$") | not) then "invalid_id"
      else "ok"
      end)' <<< "$artifacts_json")
  if [[ "$artifact_state" != ok ]]; then
    stop "Required artifact '$artifact_name' in run $PROMOTE_RUN_ID is $artifact_state."
  fi
done

required_ci_jobs=(
  "CI result"
  "preflight"
  "lint (ubuntu-24.04, --features ff-worker/heif)"
  "lint (windows-2022)"
  "lint (macos-15)"
  "test (ubuntu-24.04, true, linux-x64)"
  "test (macos-15, false, macos-apple-silicon)"
  "test (windows-2022, false)"
)

# Never substitute a green run from another commit or an untrusted trigger.
ci_url="repos/$GITHUB_REPOSITORY/actions/workflows/ci.yml/runs?head_sha=$PROMOTE_SHA&branch=main&event=workflow_dispatch"
for ((attempt=0; ; attempt++)); do
  runs=$(gh api "$ci_url")
  state=$(jq -er 'if .total_count == 0 then "missing" else .workflow_runs[0].conclusion // "pending" end' <<< "$runs")
  case "$state" in
    success)
      ci_check=$(jq -r --arg sha "$PROMOTE_SHA" '
        .workflow_runs[0] |
        if .path != ".github/workflows/ci.yml" then "wrong workflow (\(.path))"
        elif .event != "workflow_dispatch" then "wrong event (\(.event))"
        elif .head_branch != "main" then "wrong branch (\(.head_branch))"
        elif .head_sha != $sha then "wrong commit (\(.head_sha))"
        elif .status != "completed" then "status is \(.status)"
        else "ok"
        end' <<< "$runs")
      [ "$ci_check" = ok ] || stop "CI run on $PROMOTE_SHA rejected: $ci_check."
      run_id=$(jq -er '.workflow_runs[0].id' <<< "$runs")
      ci_attempt=$(jq -er '.workflow_runs[0].run_attempt' <<< "$runs")
      [[ "$run_id" =~ ^[1-9][0-9]*$ && "$ci_attempt" =~ ^[1-9][0-9]*$ ]] || stop "Invalid CI run or attempt."
      jobs=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$run_id/attempts/$ci_attempt/jobs?per_page=100")
      ci_jobs_total=$(jq -r '.total_count // (.jobs | length)' <<< "$jobs")
      (( ci_jobs_total <= 100 )) || stop "CI run $run_id reported more than 100 jobs."
      for job_name in "${required_ci_jobs[@]}"; do
        job_state=$(jq -r --arg name "$job_name" '([.jobs[] | select(.name == $name)] | if length == 1 then .[0].conclusion // "pending" elif length == 0 then "missing" else "duplicate" end)' <<< "$jobs")
        if [[ "$job_state" != success ]]; then
          stop "Mandatory CI job '$job_name' on $PROMOTE_SHA is $job_state. Run full manual CI on main before publishing."
        fi
      done
      break ;;
    missing) stop "No manual CI run (workflow_dispatch) for $PROMOTE_SHA on main. Run ci.yml manually on main before publishing." ;;
    pending)
      [[ "$1" != --check-publish ]] || exit 0
      (( attempt < 60 )) || stop "CI is still running. The draft stays private. Re-run the failed publish job after CI passes."
      echo "Waiting for CI on $PROMOTE_SHA."
      sleep 30 ;;
    *) stop "CI on $PROMOTE_SHA ended with $state. Fix or rerun CI before publishing." ;;
  esac
done
[[ "$1" != --check-publish ]] || exit 0

files=$(cd "$1" && pwd)
expected_files=(
  "QuireHut-linux-x64-setup.tar.gz"
  "QuireHut-linux-x64.AppImage"
  "QuireHut-linux-x64.AppImage.sig"
  "QuireHut-linux-x64.deb"
  "QuireHut-linux-x64.deb.sig"
  "QuireHut-macos-apple-silicon.app.tar.gz"
  "QuireHut-macos-apple-silicon.app.tar.gz.sig"
  "QuireHut-macos-apple-silicon.dmg"
  "QuireHut-macos-intel.app.tar.gz"
  "QuireHut-macos-intel.app.tar.gz.sig"
  "QuireHut-macos-intel.dmg"
  "QuireHut-media-source.tar"
  "QuireHut-windows-x64-setup.exe"
  "QuireHut-windows-x64-setup.exe.sig"
  "SHA256SUMS.txt"
  "latest.json"
)
expected_sorted=$(printf '%s\n' "${expected_files[@]}" | LC_ALL=C sort)
expected_payload_sorted=$(printf '%s\n' "${expected_files[@]}" | grep -vxF 'SHA256SUMS.txt' | LC_ALL=C sort)

[ -s "$files/QuireHut-macos-intel.dmg" ] || stop "Missing Intel Mac installer QuireHut-macos-intel.dmg."
actual_files=$(cd "$files" && ls -A | LC_ALL=C sort)
diff <(printf '%s\n' "$expected_sorted") <(printf '%s\n' "$actual_files") || stop "Release folder does not match the exact expected 16-file set."
for name in "${expected_files[@]}"; do
  [ -f "$files/$name" ] && [ ! -L "$files/$name" ] && [ -s "$files/$name" ] || stop "Release file $name is missing, empty, or not a regular file."
done

manifest_sha=$(sha256sum "$files/SHA256SUMS.txt" | awk '{print $1}')
[ "$manifest_sha" = "$PROMOTE_MANIFEST_SHA256" ] || stop "SHA256SUMS.txt digest ($manifest_sha) does not match PROMOTE_MANIFEST_SHA256 ($PROMOTE_MANIFEST_SHA256)."
manifest_entries=$(awk '{if (NF != 2) exit 1; sub(/^\*/, "", $2); print $2}' "$files/SHA256SUMS.txt" | LC_ALL=C sort) || stop "SHA256SUMS.txt has a malformed line."
diff <(printf '%s\n' "$expected_payload_sorted") <(printf '%s\n' "$manifest_entries") || stop "SHA256SUMS.txt does not list the exact expected 15 payload files."
(cd "$files" && sha256sum --check --quiet SHA256SUMS.txt) || stop "A local file does not match SHA256SUMS.txt."

# Everything is looked up by the accepted ID, never by the tag, which another draft could share.
# $1 says whether the release should still be a draft.
check_release() {
  local release state names
  release=$(gh api "repos/$GITHUB_REPOSITORY/releases/$PROMOTE_DRAFT_ID")
  state=$(jq -r --rawfile notes docs/release-notes.md --arg id "$PROMOTE_DRAFT_ID" --arg tag "$tag" --arg sha "$PROMOTE_SHA" --argjson draft "$1" '
    if (.id | tostring) != $id then "it has another ID than PROMOTE_DRAFT_ID"
    elif .tag_name != $tag then "it is for \(.tag_name)"
    elif .draft != $draft then (if .draft then "it is still a draft" else "it is already published" end)
    elif .prerelease != false then "it is marked as a pre-release"
    elif .target_commitish != $sha then "it belongs to another commit"
    elif .name != ("QuireHut " + ($tag | ltrimstr("v"))) then "release title changed"
    elif (.body | gsub("\r\n"; "\n") | sub("\n+$"; "")) != ($notes | sub("\n+$"; "")) then "release notes changed"
    else "ok"
    end' <<< "$release")
  [ "$state" = ok ] || stop "Release $PROMOTE_DRAFT_ID rejected: $state."
  names=$(jq -r '.assets[].name' <<< "$release" | sort)
  diff <(printf '%s\n' "$expected_sorted") <(printf '%s\n' "$names") || stop "The draft holds other files than this build."
  diff <(cd "$files" && sha256sum -- * | awk '{print "sha256:" $1 "  " $2}') \
    <(jq -r '.assets | sort_by(.name)[] | "\(.digest)  \(.name)"' <<< "$release") || stop "A file of the draft was replaced."
}
check_release true

got=$(mktemp -d)
trap 'rm -rf "$got"' EXIT
gh release download "$tag" --dir "$got"
downloaded_files=$(cd "$got" && ls -A | LC_ALL=C sort)
diff <(printf '%s\n' "$expected_sorted") <(printf '%s\n' "$downloaded_files") || stop "Downloaded draft files do not match the expected 16-file set."
cmp "$files/SHA256SUMS.txt" "$got/SHA256SUMS.txt" || stop "The checksums are not those of this build."
(cd "$got" && sha256sum --check --quiet SHA256SUMS.txt) || stop "A file of the draft is damaged."

# The wait for CI and the download take time. Look at everything that could have changed once more.
check_main_head
check_unpublished
check_release true
# A rerun can replace a verdict while the installers are being downloaded.
same_attempt() {
  jq -e --arg id "$1" --arg attempt "$2" --arg sha "$PROMOTE_SHA" '
    (.id | tostring) == $id and (.run_attempt | tostring) == $attempt and
    .head_sha == $sha and .status == "completed" and .conclusion == "success"
  ' >/dev/null
}
gh api "repos/$GITHUB_REPOSITORY/actions/runs/$PROMOTE_RUN_ID" | same_attempt "$PROMOTE_RUN_ID" "$PROMOTE_RUN_ATTEMPT" ||
  stop "Draft evidence changed during verification."
gh api "$ci_url" | jq -e '.workflow_runs[0]' | same_attempt "$run_id" "$ci_attempt" ||
  stop "CI evidence changed during verification."
if [[ -n "${CONTROLLER:-}" ]]; then node .github/release-authority.mjs; fi

gh api -X PATCH "repos/$GITHUB_REPOSITORY/releases/$PROMOTE_DRAFT_ID" -F draft=false -f make_latest=true >/dev/null

# Say it is published only after looking at what is public.
check_release false
for ((attempt=0; ; attempt++)); do
  tag_sha=$(gh api "repos/$GITHUB_REPOSITORY/commits/$tag" --jq .sha || true)
  [ "$tag_sha" != "$PROMOTE_SHA" ] || break
  (( attempt < 5 )) || stop "$tag is public, but its tag leads to '$tag_sha' and not to $PROMOTE_SHA. Check it now."
  sleep 5
done
echo "Published $tag."
