// Read only GitHub metadata. Never check out a proposed change with a write token.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';

export const repo = 'golam-sorwar/QuireHut';
export const owner = 'golam-sorwar';
export function gh(...args) {
  return execFileSync('gh', args, { encoding: 'utf8', timeout: 60000, maxBuffer: 8 << 20, stdio: ['pipe', 'pipe', 'inherit'] });
}
export function api(path, body, method = body ? 'POST' : 'GET') {
  const args = ['api', 'repos/' + repo + '/' + path, '--method', method];
  if (body) args.push('--input', '-');
  const output = execFileSync('gh', args, {
    input: JSON.stringify(body),
    encoding: 'utf8',
    timeout: 60000,
    maxBuffer: 8 << 20,
    stdio: ['pipe', 'pipe', 'inherit'],
  });
  return output && JSON.parse(output);
}

export function eligible(pr, sha, base, decision, run, jobs) {
  assert.match(sha, /^[a-f0-9]{40}$/);
  assert.match(base, /^[a-f0-9]{40}$/);
  assert(Number.isSafeInteger(pr.number) && pr.number > 0);
  assert.equal(pr.user.login, owner);
  assert.equal(pr.user.type, 'User');
  assert.equal(pr.head.repo.full_name, repo);
  assert.equal(pr.base.repo.full_name, repo);
  assert.match(pr.head.ref, /^work\/[a-zA-Z0-9._/-]+$/);
  assert.equal(pr.head.sha, sha);
  assert.equal(pr.base.sha, base);
  assert.equal(pr.base.ref, 'main');
  assert.equal(pr.state, 'open');
  assert.equal(pr.draft, false);
  assert.equal(decision.headRefOid, sha);
  assert.equal(decision.baseRefOid, base);
  if (decision.mergeStateStatus !== 'CLEAN' || pr.mergeable !== true) return false;
  // GitHub returns an explicit null when no review is required. A missing field must stop the merge.
  if (decision.reviewDecision !== 'APPROVED' && decision.reviewDecision !== null) return false;
  if (
    run?.path !== '.github/workflows/ci.yml' ||
    run.head_repository.full_name !== repo ||
    run.display_title !== 'PR #' + pr.number + ' against ' + base ||
    run.status !== 'completed' ||
    run.head_sha !== sha ||
    run.event !== 'pull_request' ||
    run.head_branch !== pr.head.ref ||
    run.conclusion !== 'success'
  )
    return false;
  const checks = jobs.filter((j) => j.name === 'CI result');
  return (
    checks.length === 1 &&
    checks[0].run_id === run.id &&
    checks[0].run_attempt === run.run_attempt &&
    checks[0].head_sha === sha &&
    checks[0].conclusion === 'success'
  );
}

export async function merge(number, sha, base, auto = true, polls = 120) {
  assert.match(String(number), /^[1-9]\d*$/);
  const path = 'pulls/' + number;
  for (let i = 0; i < polls; i++) {
    if (i) await sleep(45000);
    const pr = api(path);
    assert.equal(String(pr.number), String(number));
    assert.equal(pr.head.sha, sha);
    if (pr.merged) return pr.merge_commit_sha;
    assert.equal(pr.state, 'open');
    if (!auto) continue;
    const decision = JSON.parse(
      gh(
        'api',
        'graphql',
        '-F',
        'pr=' + number,
        '-f',
        'query=query($pr:Int!){repository(owner:"golam-sorwar",name:"QuireHut"){pullRequest(number:$pr){headRefOid baseRefOid mergeStateStatus reviewDecision}}}',
      ),
    ).data.repository.pullRequest;
    const [run] = api('actions/workflows/ci.yml/runs?event=pull_request&head_sha=' + sha + '&per_page=1').workflow_runs;
    if (run?.conclusion !== 'success') continue;
    const { jobs, total_count } = api('actions/runs/' + run.id + '/attempts/' + run.run_attempt + '/jobs?per_page=100');
    assert.equal(jobs.length, total_count);
    if (!eligible(pr, sha, base, decision, run, jobs)) continue;
    const commits = api(path + '/commits?per_page=100');
    assert(
      commits.length === pr.commits &&
        commits.length &&
        commits.every((c) => c.author?.login === owner && c.committer?.login !== 'dependabot[bot]'),
    );
    assert.equal(api('commits/main').sha, base);
    const result = api(path + '/merge', { sha, merge_method: 'squash' }, 'PUT');
    assert.equal(result.merged, true);
    assert.equal(api(path).merge_commit_sha, result.sha);
    return result.sha;
  }
  throw new Error('Waiting for review, required checks or merge of PR #' + number + '. No rule was bypassed.');
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const env = process.env;
  assert.equal(env.GITHUB_ACTOR, owner);
  assert.equal(env.GITHUB_TRIGGERING_ACTOR, owner);
  assert.equal(env.GITHUB_REPOSITORY, repo);
  assert.equal(env.GITHUB_REF, 'refs/heads/main');
  assert.equal(env.GITHUB_EVENT_NAME, 'workflow_dispatch');
  const sha = await merge(env.PR_NUMBER, env.PR_HEAD, env.GITHUB_SHA);
  console.log('Merged ' + sha);
  // A merge by GITHUB_TOKEN does not emit a Pages push run.
  const info = api('commits/' + sha);
  if (
    info.files.some((f) =>
      [f.filename, f.previous_filename].some((path) => /^(docs\/|\.github\/workflows\/(pages|site)\.yml$)/.test(path)),
    )
  ) {
    await sleep(15000);
    if (!api('actions/workflows/pages.yml/runs?head_sha=' + sha).total_count && api('commits/main').sha === sha)
      api('actions/workflows/pages.yml/dispatches', { ref: 'main' });
  }
}
