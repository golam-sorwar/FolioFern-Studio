#!/usr/bin/env bash
# Exercise the release gates with local files and a stand-in for GitHub. No repository access.
set -euo pipefail
export TEST_DIR
TEST_DIR=$(mktemp -d)
trap 'rm -rf "$TEST_DIR"' EXIT
cp scripts/publish.sh "$TEST_DIR/"
cd "$TEST_DIR"
mkdir -p apps/desktop docs all bin
echo '{"version":"1.2.3"}' > apps/desktop/package.json
printf '## New in 1.2.3\nreleases/download/v1.2.3/\n' > docs/release-notes.md
echo sample > all/installer
(cd all && sha256sum installer > SHA256SUMS.txt)
export PATH="$TEST_DIR/bin:$PATH" GITHUB_REPOSITORY=example/test GITHUB_SHA=abc GITHUB_REF=refs/heads/main
unset GH_TOKEN GITHUB_TOKEN
cat >bin/gh <<'MOCK'
#!/usr/bin/env bash
set -eu
case "$1 $2" in
  'release list')
    if [[ $CASE == public ]]; then echo '[{"tagName":"v1.2.3","isDraft":false}]'; else echo '[]'; fi ;;
  'api '*)
    [[ $2 == "repos/example/test/actions/workflows/ci.yml/runs?head_sha=abc&branch=main&event=push" ]]
    case "$CASE" in
      missing) echo '{"total_count":0,"workflow_runs":[]}' ;;
      failure) echo '{"total_count":1,"workflow_runs":[{"conclusion":"failure"}]}' ;;
      waiting)
        if [[ -f waited ]]; then
          echo '{"total_count":1,"workflow_runs":[{"conclusion":"success"}]}'
        else
          touch waited
          echo '{"total_count":1,"workflow_runs":[{"conclusion":null}]}'
        fi ;;
      pending) echo '{"total_count":1,"workflow_runs":[{"conclusion":null}]}' ;;
      *) echo '{"total_count":1,"workflow_runs":[{"conclusion":"success"}]}' ;;
    esac ;;
  'release view')
    sha=abc
    if [[ $CASE == changed ]]; then sha=def; fi
    printf '{"isDraft":true,"targetCommitish":"%s","assets":[{"name":"installer"},{"name":"SHA256SUMS.txt"}]}\n' "$sha" ;;
  'release download')
    cp all/* "$5/"
    if [[ $CASE == damaged ]]; then echo damaged > "$5/installer"; fi ;;
  'release edit')
    [[ "$*" == 'release edit v1.2.3 --draft=false --latest' ]]
    echo "$CASE" >> edits ;;
  *) exit 2 ;;
esac
MOCK
printf '#!/bin/bash\nexit 0\n' >bin/sleep
chmod +x bin/gh bin/sleep
[[ $(command -v gh) == "$TEST_DIR/bin/gh" ]]
reject() {
  if CASE=$1 bash publish.sh "$2" >log 2>&1; then echo "Unexpected success for $1"; exit 1; fi
  grep -Fq "$3" log || { cat log; exit 1; }
  [[ ! -e edits ]]
}
reject public --check-draft 'already public'
reject missing --check-publish 'No push CI'
reject failure all 'ended with failure'
reject changed all 'another commit'
reject damaged all 'damaged'
GITHUB_REF=refs/heads/topic reject branch --check-publish 'Only the main branch'
CASE=pending bash publish.sh --check-publish
CASE=missing bash publish.sh --check-draft
[[ ! -e edits ]]
CASE=waiting bash publish.sh all >log
[[ -f waited && $(cat edits) == waiting ]]
echo 'Release gates passed with a simulated GitHub client.'
