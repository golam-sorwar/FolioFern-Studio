#!/usr/bin/env bash
# Exercise the release gates with local files and a stand-in for GitHub. No repository access.
set -euo pipefail
unset CONTROLLER
export TEST_DIR
TEST_DIR=$(mktemp -d)
trap 'rm -rf "$TEST_DIR"' EXIT
cp scripts/publish.sh "$TEST_DIR/"
cd "$TEST_DIR"
mkdir -p apps/desktop docs all bin
echo '{"version":"1.2.3"}' > apps/desktop/package.json
printf '## New in 1.2.3\nreleases/download/v1.2.3/\n' > docs/release-notes.md

expected_payload=(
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
  "latest.json"
)
for f in "${expected_payload[@]}"; do
  printf 'sample-%s\n' "$f" > "all/$f"
done
(cd all && export LC_ALL=C && sha256sum -- * > SHA256SUMS.txt)
MANIFEST_SHA=$(sha256sum all/SHA256SUMS.txt | awk '{print $1}')
GOOD_SHA=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
OTHER_SHA=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb

export PATH="$TEST_DIR/bin:$PATH"
export GITHUB_REPOSITORY=golam-sorwar/QuireHut
export GITHUB_SHA="$GOOD_SHA"
export GITHUB_REF=refs/heads/main
export PROMOTE_RUN_ID=101
export PROMOTE_RUN_ATTEMPT=2
export PROMOTE_SHA="$GOOD_SHA"
export PROMOTE_DRAFT_ID=9001
export PROMOTE_MANIFEST_SHA256="$MANIFEST_SHA"
unset GH_TOKEN GITHUB_TOKEN

cat >bin/gh <<'MOCK'
#!/usr/bin/env bash
set -eu
good_sha=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
other_sha=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
ci_jobs='{"total_count":8,"jobs":[
  {"name":"CI result","conclusion":"success"},
  {"name":"preflight","conclusion":"success"},
  {"name":"lint (ubuntu-24.04, --features ff-worker/heif)","conclusion":"success"},
  {"name":"lint (windows-2022)","conclusion":"success"},
  {"name":"lint (macos-15)","conclusion":"success"},
  {"name":"test (ubuntu-24.04, true, linux-x64)","conclusion":"success"},
  {"name":"test (macos-15, false, macos-apple-silicon)","conclusion":"success"},
  {"name":"test (windows-2022, false)","conclusion":"success"}
]}'
draft_jobs='{"total_count":7,"jobs":[
  {"name":"plan","conclusion":"success"},
  {"name":"media","conclusion":"success"},
  {"name":"build (ubuntu-24.04, linux-x64)","conclusion":"success"},
  {"name":"build (macos-15, macos-apple-silicon)","conclusion":"success"},
  {"name":"build-intel (macos-15-intel, macos-intel)","conclusion":"success"},
  {"name":"build-windows (windows-2022, windows-x64)","conclusion":"success"},
  {"name":"draft","conclusion":"success"}
]}'
artifacts='{"total_count":5,"artifacts":[
  {"id":1,"name":"installer-media-source","expired":false,"size_in_bytes":100},
  {"id":2,"name":"installer-linux-x64","expired":false,"size_in_bytes":200},
  {"id":3,"name":"installer-macos-apple-silicon","expired":false,"size_in_bytes":300},
  {"id":4,"name":"installer-macos-intel","expired":false,"size_in_bytes":400},
  {"id":5,"name":"installer-windows-x64","expired":false,"size_in_bytes":500}
]}'
case "$1 $2" in
  'release list')
    if [[ $CASE == public ]]; then echo '[{"tagName":"v1.2.3","isDraft":false}]'
    elif [[ $CASE == duplicate_drafts ]]; then echo '[{"tagName":"v1.2.3","isDraft":true},{"tagName":"v1.2.3","isDraft":true}]'
    else echo '[]'; fi ;;
  'api repos/golam-sorwar/QuireHut/commits/main')
    echo x >> main_reads
    if [[ $CASE == stale_main || ( $CASE == main_moves_late && $(wc -l < main_reads) -gt 1 ) ]]; then
      echo "$other_sha"
    else
      echo "$good_sha"
    fi ;;
  'api repos/golam-sorwar/QuireHut/git/matching-refs/tags/v1.2.3')
    echo x >> tag_reads
    if [[ $CASE == stray_tag || ( $CASE == tag_appears_late && $(wc -l < tag_reads) -gt 1 ) ]]; then
      echo '[{"ref":"refs/tags/v1.2.3"}]'
    else
      echo '[{"ref":"refs/tags/v1.2.30"}]'
    fi ;;
  'api repos/golam-sorwar/QuireHut/commits/v1.2.3')
    if [[ $CASE == wrong_public_tag ]]; then echo "$other_sha"; else echo "$good_sha"; fi ;;
  'api repos/golam-sorwar/QuireHut/actions/runs/101')
    repo=golam-sorwar/QuireHut
    path=.github/workflows/release.yml
    event=workflow_dispatch
    branch=main
    sha="$good_sha"
    run_id=101
    attempt=2
    status=completed
    conclusion=success
    case "$CASE" in
      wrong_repo_run) repo=other/fork ;;
      wrong_workflow) path=.github/workflows/ci.yml ;;
      wrong_event) event=push ;;
      wrong_branch_run) branch=topic ;;
      wrong_run_sha) sha="$other_sha" ;;
      wrong_run_id) run_id=999 ;;
      wrong_attempt) attempt=3 ;;
      draft_rerun) if [[ -f download_reads ]]; then attempt=3; fi ;;
      draft_run_failed) conclusion=failure ;;
      draft_run_pending) status=in_progress; conclusion=null ;;
    esac
    if [[ $conclusion == null ]]; then
      printf '{"id":%s,"repository":{"full_name":"%s"},"path":"%s","event":"%s","head_branch":"%s","head_sha":"%s","run_attempt":%s,"status":"%s","conclusion":null}\n' \
        "$run_id" "$repo" "$path" "$event" "$branch" "$sha" "$attempt" "$status"
    else
      printf '{"id":%s,"repository":{"full_name":"%s"},"path":"%s","event":"%s","head_branch":"%s","head_sha":"%s","run_attempt":%s,"status":"%s","conclusion":"%s"}\n' \
        "$run_id" "$repo" "$path" "$event" "$branch" "$sha" "$attempt" "$status" "$conclusion"
    fi ;;
  'api repos/golam-sorwar/QuireHut/actions/runs/101/attempts/2/jobs?per_page=100')
    case "$CASE" in
      missing_draft_job) jq 'del(.jobs[-1])' <<< "$draft_jobs" ;;
      skipped_draft_job) jq '(.jobs[] | select(.name | startswith("build-intel"))).conclusion = "skipped"' <<< "$draft_jobs" ;;
      failed_draft_job) jq '(.jobs[] | select(.name == "draft")).conclusion = "failure"' <<< "$draft_jobs" ;;
      cancelled_draft_job) jq '(.jobs[] | select(.name == "media")).conclusion = "cancelled"' <<< "$draft_jobs" ;;
      drop_draft_job:*) jq --arg name "${CASE#*:}" 'del(.jobs[] | select(.name == $name))' <<< "$draft_jobs" ;;
      many_draft_jobs) jq '.total_count = 101' <<< "$draft_jobs" ;;
      *) echo "$draft_jobs" ;;
    esac ;;
  'api repos/golam-sorwar/QuireHut/actions/runs/101/artifacts?per_page=100')
    case "$CASE" in
      expired_artifact) jq '(.artifacts[] | select(.name == "installer-macos-intel")).expired = true' <<< "$artifacts" ;;
      missing_intel_artifact) jq 'del(.artifacts[] | select(.name == "installer-macos-intel"))' <<< "$artifacts" ;;
      duplicate_artifact) jq '.artifacts += [.artifacts[0]] | .total_count = 6' <<< "$artifacts" ;;
      drop_artifact:*) jq --arg name "${CASE#*:}" 'del(.artifacts[] | select(.name == $name))' <<< "$artifacts" ;;
      empty_artifact) jq '.artifacts[1].size_in_bytes = 0' <<< "$artifacts" ;;
      odd_artifact_id) jq '.artifacts[1].id = "1/../2"' <<< "$artifacts" ;;
      many_artifacts) jq '.total_count = 101' <<< "$artifacts" ;;
      *) echo "$artifacts" ;;
    esac ;;
  "api repos/golam-sorwar/QuireHut/actions/workflows/ci.yml/runs?head_sha=$good_sha&branch=main&event=workflow_dispatch")
    ci_path=.github/workflows/ci.yml
    ci_event=workflow_dispatch
    ci_branch=main
    ci_sha="$good_sha"
    if [[ -f download_reads ]]; then
      case "$CASE" in
        ci_rerun|new_ci|ci_started)
          jq -n --arg cause "$CASE" --arg sha "$ci_sha" '
            {total_count:1,workflow_runs:[{id:42,run_attempt:1,path:".github/workflows/ci.yml",
              event:"workflow_dispatch",head_branch:"main",head_sha:$sha,status:"completed",conclusion:"success"}]} |
            if $cause == "ci_rerun" then .workflow_runs[0].run_attempt = 2
            elif $cause == "new_ci" then .workflow_runs[0].id = 43
            else .workflow_runs[0] |= (.status = "in_progress" | .conclusion = null) end'
          exit ;;
      esac
    fi
    case "$CASE" in
      wrong_ci_event) ci_event=pull_request ;;
      wrong_ci_branch) ci_branch=topic ;;
      wrong_ci_sha) ci_sha="$other_sha" ;;
    esac
    case "$CASE" in
      missing) echo '{"total_count":0,"workflow_runs":[]}' ;;
      failure) printf '{"total_count":1,"workflow_runs":[{"id":42,"run_attempt":1,"path":"%s","event":"%s","head_branch":"%s","head_sha":"%s","status":"completed","conclusion":"failure"}]}\n' "$ci_path" "$ci_event" "$ci_branch" "$ci_sha" ;;
      cancelled) printf '{"total_count":1,"workflow_runs":[{"id":42,"run_attempt":1,"path":"%s","event":"%s","head_branch":"%s","head_sha":"%s","status":"completed","conclusion":"cancelled"}]}\n' "$ci_path" "$ci_event" "$ci_branch" "$ci_sha" ;;
      wrong_ci_workflow) printf '{"total_count":1,"workflow_runs":[{"id":42,"run_attempt":1,"path":".github/workflows/other.yml","event":"%s","head_branch":"%s","head_sha":"%s","status":"completed","conclusion":"success"}]}\n' "$ci_event" "$ci_branch" "$ci_sha" ;;
      waiting)
        if [[ -f waited ]]; then
          printf '{"total_count":1,"workflow_runs":[{"id":42,"run_attempt":1,"path":"%s","event":"%s","head_branch":"%s","head_sha":"%s","status":"completed","conclusion":"success"}]}\n' "$ci_path" "$ci_event" "$ci_branch" "$ci_sha"
        else
          touch waited
          printf '{"total_count":1,"workflow_runs":[{"id":42,"run_attempt":1,"path":"%s","event":"%s","head_branch":"%s","head_sha":"%s","status":"in_progress","conclusion":null}]}\n' "$ci_path" "$ci_event" "$ci_branch" "$ci_sha"
        fi ;;
      pending) printf '{"total_count":1,"workflow_runs":[{"id":42,"run_attempt":1,"path":"%s","event":"%s","head_branch":"%s","head_sha":"%s","status":"in_progress","conclusion":null}]}\n' "$ci_path" "$ci_event" "$ci_branch" "$ci_sha" ;;
      *) printf '{"total_count":1,"workflow_runs":[{"id":42,"run_attempt":1,"path":"%s","event":"%s","head_branch":"%s","head_sha":"%s","status":"completed","conclusion":"success"}]}\n' "$ci_path" "$ci_event" "$ci_branch" "$ci_sha" ;;
    esac ;;
  'api repos/golam-sorwar/QuireHut/actions/runs/42/attempts/1/jobs?per_page=100')
    case "$CASE" in
      missing_job) jq 'del(.jobs[-1])' <<< "$ci_jobs" ;;
      skipped_job) jq '(.jobs[] | select(.name | startswith("test (macos"))).conclusion = "skipped"' <<< "$ci_jobs" ;;
      failed_result) jq '.jobs[0].conclusion = "failure"' <<< "$ci_jobs" ;;
      drop_ci_job:*) jq --arg name "${CASE#*:}" 'del(.jobs[] | select(.name == $name))' <<< "$ci_jobs" ;;
      many_ci_jobs) jq '.total_count = 101' <<< "$ci_jobs" ;;
      *) echo "$ci_jobs" ;;
    esac ;;
  'api repos/golam-sorwar/QuireHut/releases/9001')
    echo x >> release_reads
    late=$([[ $(wc -l < release_reads) -gt 1 ]] && echo true || echo false)
    draft=$([[ -e edits ]] && echo false || echo true)
    (cd all && sha256sum -- *) | jq -R 'split("  ") | {name: .[1], digest: ("sha256:" + .[0])}' | jq -s \
      --arg case "$CASE" --arg sha "$good_sha" --arg other "$other_sha" --argjson late "$late" --argjson draft "$draft" '
      {id: 9001, name:"QuireHut 1.2.3", body:"## New in 1.2.3\r\nreleases/download/v1.2.3/\r\n", tag_name: "v1.2.3", draft: $draft, prerelease: false, target_commitish: $sha, assets: .} |
      if $case == "changed" then .target_commitish = $other
      elif $case == "changed_notes" and $late then .body = "new notes"
      elif $case == "changed_title" then .name = "a different release"
      elif $case == "wrong_draft_id" then .id = 9999
      elif $case == "wrong_draft_tag" then .tag_name = "v9.9.9"
      elif $case == "already_published" then .draft = false
      elif $case == "prerelease" then .prerelease = true
      elif $case == "draft_extra_file" then .assets += [{name: "extra.bin", digest: "sha256:0"}]
      elif $case == "draft_missing_intel" then .assets |= map(select(.name != "QuireHut-macos-intel.dmg"))
      elif $case == "replaced_late" and $late then .assets[0].digest = "sha256:0"
      elif $case == "retargeted_late" and $late then .target_commitish = $other
      elif $case == "stays_draft" then .draft = true
      else . end' ;;
  'api -X')
    [[ "$*" == 'api -X PATCH repos/golam-sorwar/QuireHut/releases/9001 -F draft=false -f make_latest=true' ]]
    echo "$CASE" >> edits ;;
  'api '*)
    echo "Unexpected API query: $2" >&2
    exit 2 ;;
  'release download')
    touch download_reads
    cp all/* "$5/"
    case "$CASE" in
      damaged) echo damaged > "$5/QuireHut-macos-intel.dmg" ;;
      altered_draft_manifest) echo "" >> "$5/SHA256SUMS.txt" ;;
      draft_download_extra) echo extra > "$5/unexpected.bin" ;;
    esac ;;
  *) exit 2 ;;
esac
MOCK
printf '#!/bin/bash\nexit 0\n' >bin/sleep
chmod +x bin/gh bin/sleep
[[ $(command -v gh) == "$TEST_DIR/bin/gh" ]]

reject() {
  rm -f ./*_reads
  if CASE=$1 bash publish.sh "$2" >log 2>&1; then
    echo "Unexpected success for $1"
    exit 1
  fi
  grep -Fq "$3" log || { echo "Case $1 did not contain '$3':"; cat log; exit 1; }
  [[ ! -e edits ]]
}

# Precondition and repository/ref/input checks
reject public --check-draft 'already public'
reject public all 'already public'
reject stray_tag --check-draft 'tag v1.2.3 already exists'
reject stray_tag --check-publish 'tag v1.2.3 already exists'
GITHUB_REPOSITORY=other/fork reject wrong_repo --check-publish 'Unexpected repository'
GITHUB_REF=refs/heads/topic reject wrong_ref --check-publish 'Only the main branch'
PROMOTE_RUN_ID='' reject empty_run_id --check-publish 'PROMOTE_RUN_ID'
PROMOTE_RUN_ATTEMPT='0' reject zero_attempt --check-publish 'PROMOTE_RUN_ATTEMPT'
PROMOTE_SHA='abc' reject short_sha --check-publish 'full 40-character'
GITHUB_SHA="$OTHER_SHA" reject mismatch_github_sha --check-publish 'does not match PROMOTE_SHA'
PROMOTE_DRAFT_ID='' reject empty_draft_id --check-publish 'PROMOTE_DRAFT_ID'
PROMOTE_MANIFEST_SHA256='' reject empty_manifest_sha --check-publish 'PROMOTE_MANIFEST_SHA256'
PROMOTE_MANIFEST_SHA256='not-a-digest' reject bad_manifest_sha --check-publish 'PROMOTE_MANIFEST_SHA256'
reject stale_main --check-publish 'Branch main has moved'

# Draft workflow run and artifact checks
reject wrong_repo_run --check-publish 'wrong repository'
reject wrong_workflow --check-publish 'wrong workflow'
reject wrong_event --check-publish 'wrong event'
reject wrong_branch_run --check-publish 'wrong branch'
reject wrong_run_sha --check-publish 'wrong commit'
reject wrong_run_id --check-publish 'wrong run ID'
reject wrong_attempt --check-publish 'wrong run attempt'
reject draft_rerun all 'Draft evidence changed'
for scenario in ci_rerun new_ci ci_started; do
  reject "$scenario" all 'CI evidence changed'
done
reject draft_run_failed --check-publish 'completed/failure'
reject draft_run_pending --check-publish 'in_progress/pending'
reject missing_draft_job --check-publish 'is missing'
reject skipped_draft_job --check-publish 'is skipped'
reject failed_draft_job --check-publish 'is failure'
reject cancelled_draft_job --check-publish 'is cancelled'
reject expired_artifact --check-publish 'is expired'
reject missing_intel_artifact --check-publish 'is missing'
reject duplicate_artifact --check-publish 'is duplicate'
for name in plan media 'build (ubuntu-24.04, linux-x64)' 'build (macos-15, macos-apple-silicon)' \
  'build-intel (macos-15-intel, macos-intel)' 'build-windows (windows-2022, windows-x64)' draft; do
  reject "drop_draft_job:$name" --check-publish "'$name' in run 101 (attempt 2) is missing"
done
for name in media-source linux-x64 macos-apple-silicon macos-intel windows-x64; do
  reject "drop_artifact:installer-$name" --check-publish "'installer-$name' in run 101 is missing"
done
reject empty_artifact --check-publish 'is empty'
reject odd_artifact_id --check-publish 'is invalid_id'
reject many_draft_jobs --check-publish 'more than 100 jobs'
reject many_artifacts --check-publish 'more than 100 artifacts'

# Manual CI checks
reject missing --check-publish 'No manual CI'
reject failure all 'ended with failure'
reject cancelled all 'ended with cancelled'
reject wrong_ci_workflow all 'wrong workflow'
reject wrong_ci_event all 'wrong event'
reject wrong_ci_branch all 'wrong branch'
reject wrong_ci_sha all 'wrong commit'
reject many_ci_jobs all 'more than 100 jobs'
reject pending all 'CI is still running'
for name in 'CI result' preflight 'lint (ubuntu-24.04, --features ff-worker/heif)' 'lint (windows-2022)' 'lint (macos-15)' \
  'test (ubuntu-24.04, true, linux-x64)' 'test (macos-15, false, macos-apple-silicon)' 'test (windows-2022, false)'; do
  reject "drop_ci_job:$name" all "'$name' on $GOOD_SHA is missing"
done
reject missing_job all 'is missing'
reject skipped_job all 'is skipped'
reject failed_result all 'is failure'

# Local folder and manifest integrity checks (without mutating all/)
cp -r all no_intel && rm no_intel/QuireHut-macos-intel.dmg
reject missing_intel_local no_intel 'QuireHut-macos-intel.dmg'
cp -r all extra_local && echo extra > extra_local/extra.bin
reject extra_local extra_local '16-file set'
cp -r all bad_payload && echo altered > bad_payload/latest.json
reject altered_payload bad_payload 'does not match SHA256SUMS.txt'
PROMOTE_MANIFEST_SHA256=$(printf '0%.0s' {1..64}) reject altered_manifest_digest all 'does not match PROMOTE_MANIFEST_SHA256'
cp -r all empty_local && : > empty_local/latest.json
reject empty_local empty_local 'empty, or not a regular file'
cp -r all linked_local && ln -sf "$TEST_DIR/all/latest.json" linked_local/latest.json
reject linked_local linked_local 'empty, or not a regular file'
cp -r all short_list && sed -i.bak '$d' short_list/SHA256SUMS.txt && rm short_list/SHA256SUMS.txt.bak
PROMOTE_MANIFEST_SHA256=$(sha256sum short_list/SHA256SUMS.txt | awk '{print $1}') reject short_list short_list 'exact expected 15 payload'
cp -r all bad_line && echo 'one two three' >> bad_line/SHA256SUMS.txt
PROMOTE_MANIFEST_SHA256=$(sha256sum bad_line/SHA256SUMS.txt | awk '{print $1}') reject bad_line bad_line 'malformed line'

# Draft release metadata and downloaded content checks
reject duplicate_drafts --check-draft 'More than one draft'
reject duplicate_drafts --check-publish 'More than one draft'
mv docs/release-notes.md docs/release-notes.ok
printf '## New in 1.2.3\n' > docs/release-notes.md
reject missing_url --check-draft 'does not lead to v1.2.3'
printf 'releases/download/v1.2.3/\n' > docs/release-notes.md
reject missing_heading --check-draft 'Add release notes for v1.2.3'
mv docs/release-notes.ok docs/release-notes.md
reject wrong_draft_id all 'PROMOTE_DRAFT_ID'
reject wrong_draft_tag all 'v9.9.9'
reject prerelease all 'pre-release'
reject already_published all 'already published'
reject changed all 'another commit'
reject draft_extra_file all 'other files'
reject draft_missing_intel all 'other files'
reject altered_draft_manifest all 'checksums are not those'
reject draft_download_extra all '16-file set'
reject damaged all 'damaged'

# Changes while the promotion was waiting or downloading
reject main_moves_late all 'Branch main has moved'
reject tag_appears_late all 'tag v1.2.3 already exists'
reject changed_notes all 'release notes changed'
reject changed_title all 'release title changed'
reject replaced_late all 'file of the draft was replaced'
reject retargeted_late all 'another commit'

# What became public is looked at before saying so
for check in 'stays_draft:still a draft' 'wrong_public_tag:its tag leads to'; do
  rm -f ./*_reads
  if CASE=${check%%:*} bash publish.sh all >log 2>&1; then echo "Unexpected success for $check"; exit 1; fi
  grep -Fq "${check#*:}" log && [[ $(cat edits) == "${check%%:*}" ]] || { cat log; exit 1; }
  if grep -Fq 'Published v1.2.3.' log; then exit 1; fi
  rm edits
done

# Valid non-mutating checks and valid end-to-end promotion
CASE=pending bash publish.sh --check-publish
CASE=missing bash publish.sh --check-draft
[[ ! -e edits ]]
rm -f ./*_reads
CASE=waiting bash publish.sh all >log
[[ -f waited && $(cat edits) == waiting ]]
echo 'Release gates passed with a simulated GitHub client.'
