import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { eligible, repo, owner } from './owner-merge.mjs';
import { onSite, sizes } from './release-site.mjs';

const sha = 'a'.repeat(40);
const base = 'b'.repeat(40);
const source = { full_name: repo };
const pr = {
  number: 7,
  user: { login: owner, type: 'User' },
  head: { repo: source, ref: 'work/change', sha },
  base: { repo: source, ref: 'main', sha: base },
  state: 'open',
  draft: false,
};
const decision = { headRefOid: sha, baseRefOid: base, reviewDecision: 'APPROVED', mergeStateStatus: 'CLEAN' };
const run = {
  id: 9,
  run_attempt: 2,
  display_title: 'PR #7 against ' + base,
  status: 'completed',
  head_repository: source,
  head_sha: sha,
  head_branch: 'work/change',
  event: 'pull_request',
  path: '.github/workflows/ci.yml',
  conclusion: 'success',
};
const check = { name: 'CI result', run_id: 9, run_attempt: 2, head_sha: sha, conclusion: 'success' };

test('a PR without required reviews can merge only when GitHub and CI agree', () => {
  const ready = (reviewDecision, mergeStateStatus = 'CLEAN', mergeable = true, jobs = [check]) =>
    eligible({ ...pr, mergeable }, sha, base, { ...decision, reviewDecision, mergeStateStatus }, run, jobs);
  assert(ready(null));
  assert(!ready(null, 'BLOCKED'));
  assert(!ready(null, 'CLEAN', false));
  assert(!ready(null, 'CLEAN', true, []));
  for (const review of ['REVIEW_REQUIRED', 'CHANGES_REQUESTED', 'UNKNOWN', undefined]) assert(!ready(review));
});

test('a designated owner PR must still have its exact approved head, base and successful checks', () => {
  const ready = (change = {}, state = {}, ci = {}, checks = [check]) =>
    eligible({ ...pr, mergeable: true, ...change }, sha, base, { ...decision, ...state }, { ...run, ...ci }, checks);
  assert(ready());
  for (const change of [
    { user: { login: 'dependabot[bot]', type: 'Bot' } },
    { user: { login: 'other', type: 'User' } },
    { head: { ...pr.head, repo: { full_name: 'other/QuireHut' } } },
    { head: { ...pr.head, sha: base } },
    { head: { ...pr.head, ref: 'dependabot/npm' } },
    { base: { ...pr.base, sha } },
    { draft: true },
    { state: 'closed' },
  ])
    assert.throws(() => ready(change));
  for (const change of [{ reviewDecision: 'REVIEW_REQUIRED' }, { mergeStateStatus: 'BLOCKED' }, { mergeStateStatus: 'BEHIND' }])
    assert(!ready({}, change));
  for (const change of [
    { display_title: 'PR #8 against ' + base },
    { display_title: 'PR #7 against ' + sha },
    { status: 'in_progress' },
    { display_title: undefined },
    { conclusion: 'failure' },
    { head_sha: base },
    { event: 'push' },
    { path: 'other.yml' },
  ])
    assert(!ready({}, {}, change));
  for (const checks of [[], [check, check], [{ ...check, run_attempt: 1 }], [{ ...check, conclusion: 'skipped' }]])
    assert(!ready({}, {}, {}, checks));
});

test('the README and public site must account for all six downloads', () => {
  const metadata = JSON.parse(readFileSync('docs/.vitepress/release-assets.json'));
  const readme = readFileSync('README.md', 'utf8');
  assert.equal(sizes(readme, metadata), readme);
  assert.throws(() => sizes(readme.replace('intel.dmg)', 'intel.other)'), metadata));
  const html = [
    metadata.tag,
    metadata.checksumsUrl,
    ...Object.values(metadata.assets).map(
      (a) => 'href="https://github.com/' + repo + '/releases/latest/download/' + a.filename + '" ' + a.size,
    ),
  ].join('\n');
  assert(onSite(html, metadata));
  assert(!onSite(html.replace('.dmg"', '.old"'), metadata));
  assert(!onSite(html.replace(metadata.tag, 'obsolete'), metadata));
});
