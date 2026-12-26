import { test } from 'node:test';
import { deepEqual, equal, fail, rejects } from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { prepare, requiredJobs } from './prepare-release.mjs';
import { planRetry } from './ci-recover.mjs';

const version = JSON.parse(readFileSync('apps/desktop/package.json')).version;
const sha = 'a'.repeat(40);
const digest = 'b'.repeat(64);
const repo = 'golam-sorwar/QuireHut';
const evidence = {
  promote_run_id: '2',
  promote_run_attempt: '1',
  promote_draft_id: '4',
  promote_sha: sha,
  promote_manifest_sha256: digest,
};

// Exercise the controller against the same REST objects it uses on the runner.
function fixture() {
  const calls = [],
    runs = [],
    checks = [];
  const env = {
    GITHUB_EVENT_NAME: 'workflow_dispatch',
    GITHUB_ACTOR: 'golam-sorwar',
    GITHUB_TRIGGERING_ACTOR: 'golam-sorwar',
    GITHUB_RUN_ID: '99',
    GITHUB_RUN_ATTEMPT: '1',
    GITHUB_SHA: sha,
    GITHUB_REF: 'refs/heads/main',
    GITHUB_REPOSITORY: repo,
    RELEASE_VERSION: version,
    AUTHORIZE_PUBLICATION: 'true',
  };
  const state = { sha, calls, runs, checks, env, artifacts: [] };
  function add(id) {
    const run = {
      id,
      status: 'completed',
      conclusion: 'success',
      run_attempt: 1,
      repository: { full_name: repo },
      path: '.github/workflows/' + (id === 1 ? 'ci' : 'release') + '.yml',
      head_branch: 'main',
      head_sha: sha,
      event: 'workflow_dispatch',
      head_repository: { full_name: repo },
      actor: { login: 'github-actions[bot]' },
      triggering_actor: { login: 'github-actions[bot]' },
      display_title: id === 1 ? 'ci' : id === 2 ? 'Prepare private draft' : 'Promote draft 4',
    };
    runs.unshift(run);
    if (id === 2)
      state.release = {
        id: 4,
        tag_name: 'v' + version,
        draft: true,
        target_commitish: sha,
        assets: [{ name: 'SHA256SUMS.txt', digest: 'sha256:' + digest }],
      };
    if (id === 3) state.release.draft = false;
    return run;
  }
  state.add = add;
  function get(path) {
    if (path === 'commits/main') return { sha: state.sha };
    if (path.startsWith('releases?')) return state.release ? [state.release] : [];
    if (path.startsWith('actions/workflows/')) {
      const workflow_runs = runs.filter((r) => path.includes(r.path.split('/').pop()));
      return { workflow_runs, total_count: workflow_runs.length };
    }
    if (path.includes('/artifacts?')) return { artifacts: state.artifacts, total_count: state.artifacts.length };
    if (path.includes('/annotations?'))
      return [
        {
          annotation_level: 'failure',
          path: '.github',
          message: 'The job was not acquired by Runner of type hosted even after multiple attempts',
        },
      ];
    const id = Number(path.split('/')[2]);
    if (id === Number(env.GITHUB_RUN_ID))
      return {
        id,
        status: 'in_progress',
        run_attempt: 1,
        repository: { full_name: repo },
        head_repository: { full_name: repo },
        head_sha: sha,
        event: 'workflow_dispatch',
        head_branch: 'main',
        path: '.github/workflows/prepare-release.yml',
        actor: { login: env.GITHUB_ACTOR },
        triggering_actor: { login: env.GITHUB_TRIGGERING_ACTOR },
        display_title: 'Prepare v' + version + ' / publish ' + env.AUTHORIZE_PUBLICATION,
        ...state.controller,
      };
    const r = runs.find((x) => x.id === id);
    if (!r) fail('Unknown call ' + path);
    if (!path.includes('/jobs?')) return structuredClone(r);
    const names = id === 1 ? [...requiredJobs('ci'), 'scope', 'website / verify'] : [...requiredJobs('draft'), 'publish'];
    const jobs = names.map((name, i) => ({
      name,
      id: i + 10,
      run_id: id,
      run_attempt: r.run_attempt,
      head_sha: sha,
      status: 'completed',
      steps: [],
      conclusion: (id === 2 && name === 'publish') || (id === 3 && !['plan', 'publish'].includes(name)) ? 'skipped' : 'success',
    }));
    if (r.conclusion === 'failure' && id === 2) {
      jobs[2].runner_id = 0;
      jobs[2].conclusion = 'cancelled';
      jobs.find((j) => j.name === 'draft').conclusion = 'skipped';
    }
    state.edit?.(jobs, id);
    return { jobs, total_count: jobs.length };
  }
  function post(path, body) {
    calls.push({ path, ...body });
    if (path.endsWith('/rerun')) {
      const run = runs[0];
      run.run_attempt++;
      run.conclusion = 'success';
      state.release = state.saved;
      return;
    }
    const run = add(path.includes('ci.yml') ? 1 : body.inputs.publish === 'true' ? 3 : 2);
    state.afterDispatch?.(run);
    return { workflow_run_id: run.id };
  }
  state.execute = () =>
    prepare(env, {
      get,
      post,
      wait: () => state.wait?.(),
      report: () => {},
      checkDraft: () => {},
      planRetry,
      verify: (options) => {
        checks.push(options);
        return state.proof?.(options) ?? { ...evidence, promote_run_attempt: String(runs.find((r) => r.id === 2).run_attempt) };
      },
    });
  return state;
}

test('one dispatch builds once and promotes only the exact independently verified private draft', async () => {
  const f = fixture();
  equal((await f.execute()).public, true);
  deepEqual(
    f.calls.map((c) => c.inputs),
    [
      { expected_sha: sha },
      { draft: 'true', publish: 'false', expected_sha: sha, controller: '99' },
      { publish: 'true', draft: 'false', ...evidence, controller: '99' },
    ],
  );
  deepEqual(
    f.checks.map((o) => [o.public, o.manifest]),
    [
      [false, digest],
      [true, digest],
    ],
  );
  f.env.GITHUB_RUN_ATTEMPT = '2';
  equal((await f.execute()).public, true);
  equal(f.calls.length, 3);
  equal(f.checks.length, 3);
});

test('a later owner dispatch can publish a verified private draft without building again', async () => {
  const f = fixture();
  f.add(1).run_attempt = 3;
  f.env.AUTHORIZE_PUBLICATION = 'false';
  equal((await f.execute()).public, false);
  equal((await f.execute()).public, false);
  f.env.AUTHORIZE_PUBLICATION = 'true';
  equal((await f.execute()).public, true);
  deepEqual(
    f.calls.map((c) => c.inputs.draft),
    ['true', 'false'],
  );
});

test('changed main, stale version, non-owner, implicit consent and unauthorised reruns cannot start work', async () => {
  for (const change of [
    { GITHUB_ACTOR: 'other' },
    { GITHUB_TRIGGERING_ACTOR: 'other' },
    { GITHUB_EVENT_NAME: 'push' },
    { AUTHORIZE_PUBLICATION: '' },
    { RELEASE_VERSION: 'v' + version },
    { GITHUB_SHA: 'f'.repeat(40) },
    { GITHUB_REF: 'refs/heads/other' },
    { GITHUB_RUN_ATTEMPT: '2' },
  ]) {
    const f = fixture();
    Object.assign(f.env, change);
    await rejects(f.execute());
    equal(f.calls.length, 0);
  }
});

test('a mixed, failed, cancelled or incomplete CI run cannot start a draft', async () => {
  for (const issue of ['failure', 'cancelled', 'missing', 'mixed']) {
    const f = fixture();
    const run = f.add(1);
    if (issue === 'missing') f.edit = (jobs) => jobs.shift();
    else if (issue === 'mixed') f.edit = (jobs) => jobs[1].run_attempt++;
    else run.conclusion = issue;
    await rejects(f.execute());
    equal(f.calls.length, 0);
  }
});

test('a changed main, failed verifier, different attempt or manifest prevents promotion', async () => {
  for (const issue of ['main', 'signature', 'expired', 'attempt', 'digest']) {
    const f = fixture();
    f.add(1);
    const run = f.add(2);
    f.proof = () => {
      if (issue === 'main') f.sha = 'e'.repeat(40);
      if (issue === 'signature' || issue === 'expired') throw new Error(issue);
      if (issue === 'attempt') run.run_attempt++;
      return issue === 'digest' ? { ...evidence, promote_manifest_sha256: '0'.repeat(64) } : evidence;
    };
    await rejects(f.execute());
    equal(f.calls.length, 0);
  }
});

test('a promotion failure stops immediately with no automatic retry', async () => {
  const f = fixture();
  f.add(1);
  f.add(2);
  f.afterDispatch = (run) => {
    run.conclusion = 'failure';
  };
  await rejects(f.execute(), /No automatic replay/);
  equal(f.calls.length, 1);
});

test('a confirmed capacity failure retries only the affected draft job before any write', async () => {
  for (const collision of [false, true]) {
    const f = fixture();
    f.add(1);
    f.afterDispatch = (run) => {
      if (run.id !== 2) return;
      run.conclusion = 'failure';
      f.saved = f.release;
      delete f.release;
    };
    f.artifacts.push({ name: 'tried-linux-x64-attempt-1', expired: false, size_in_bytes: 10 });
    if (collision) {
      f.artifacts.push({ name: 'installer-linux-x64', expired: false, size_in_bytes: 10 });
      await rejects(f.execute(), /colliding artifact/);
      equal(f.calls.length, 1);
    } else {
      equal((await f.execute()).public, true);
      equal(f.calls[1].path, 'actions/jobs/12/rerun');
      equal(f.calls[2].inputs.promote_run_attempt, '2');
    }
  }
});

test('another owner dispatch cannot replay an earlier promotion even if the draft remains private', async () => {
  for (const conclusion of ['failure', 'cancelled']) {
    const f = fixture();
    f.add(1);
    f.add(2);
    f.afterDispatch = (run) => {
      run.conclusion = conclusion;
      f.release.draft = true;
    };
    await rejects(f.execute(), /No automatic replay/);
    f.env.GITHUB_RUN_ID = '100';
    await rejects(f.execute(), /already attempted/);
    equal(f.calls.length, 1);
  }
});

test('a different draft ID does not block the first authorised promotion of this draft', async () => {
  const f = fixture();
  f.add(1);
  f.add(2).run_attempt = 2;
  const previous = f.add(3);
  previous.id = 8;
  previous.conclusion = 'failure';
  previous.display_title = 'Promote draft 40';
  f.release.draft = true;
  equal((await f.execute()).public, true);
  equal(f.calls.length, 1);
  equal(f.calls[0].inputs.promote_run_attempt, '2');
});

test('stale controller ownership, authorisation or CI evidence prevents promotion', async () => {
  for (const change of [
    { status: 'completed' },
    { actor: { login: 'other' } },
    { run_attempt: 2 },
    { display_title: 'Prepare v' + version + ' / publish false' },
    null,
  ]) {
    const f = fixture();
    const ci = f.add(1);
    f.add(2);
    f.proof = () => {
      if (change) f.controller = change;
      else ci.run_attempt++;
      return evidence;
    };
    await rejects(f.execute(), /owner dispatch|Production evidence/);
    equal(f.calls.length, 0);
  }
});

test('a changed conclusion during backoff cannot start a retry', async () => {
  const f = fixture();
  f.add(1);
  f.afterDispatch = (run) => {
    run.conclusion = 'failure';
    delete f.release;
    f.wait = () => {
      run.conclusion = 'cancelled';
    };
  };
  await rejects(f.execute(), /Recovery eligibility changed/);
  equal(f.calls.length, 1);
});

test('a Windows retry reuses its upstream media but cannot replace an installer', async () => {
  for (const collision of [false, true]) {
    const f = fixture();
    f.add(1);
    f.artifacts.push({ name: 'media-windows-x64', expired: false, size_in_bytes: 10 });
    if (collision) f.artifacts.push({ name: 'installer-windows-x64', expired: false, size_in_bytes: 10 });
    f.afterDispatch = (run) => {
      if (run.id !== 2) return;
      run.conclusion = 'failure';
      f.saved = f.release;
      delete f.release;
    };
    f.edit = (jobs, id) => {
      if (id !== 2 || jobs[2].conclusion !== 'cancelled') return;
      jobs[2].conclusion = 'success';
      const target = jobs.find((job) => job.name.startsWith('build-windows'));
      target.conclusion = 'cancelled';
      target.runner_id = 0;
    };
    if (collision) await rejects(f.execute(), /colliding artifact/);
    else {
      equal((await f.execute()).public, true);
      equal(f.calls[1].path, 'actions/jobs/15/rerun');
    }
  }
});
