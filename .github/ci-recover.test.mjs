import { deepStrictEqual, fail, rejects, strictEqual } from 'node:assert';
import { test } from 'node:test';
import { planRetry, recover } from './ci-recover.mjs';

const repo = { full_name: 'golam-sorwar/QuireHut' };
const run = {
  id: 101,
  workflow_id: 3,
  path: '.github/workflows/ci.yml',
  status: 'completed',
  conclusion: 'failure',
  head_repository: repo,
  repository: repo,
  event: 'workflow_dispatch',
  head_branch: 'main',
  head_sha: 'a'.repeat(40),
  run_attempt: 1,
};
const job = {
  name: 'test (macos-15, false, macos-apple-silicon)',
  id: 10,
  run_id: 101,
  run_attempt: 1,
  head_sha: run.head_sha,
  status: 'completed',
  conclusion: 'cancelled',
  runner_id: 0,
  steps: [],
};
const result = { ...job, name: 'CI result', id: 11, conclusion: 'failure' };
const passed = { ...job, name: 'lint', id: 12, conclusion: 'success' };
const capacity = {
  annotation_level: 'failure',
  path: '.github',
  message: 'The job was not acquired by Runner of type hosted even after multiple attempts',
};
const unavailable = () => [capacity];
const transfer = (name) => ({
  ...job,
  runner_id: 17,
  conclusion: 'failure',
  steps: [{ name, conclusion: 'failure', started_at: '2026-01-01T12:00:00Z', completed_at: '2026-01-01T12:00:02Z' }],
});
const log = (msg) => (path) => (path.endsWith('/logs') ? '2026-01-01T12:00:01.1234567Z ' + msg : []);

test('an unassigned runner requires a confirmed failure, even with a capacity notice', async () => {
  const jobs = [job, passed, result];
  deepStrictEqual(await planRetry(run, jobs, unavailable), { jobId: 10, reason: 'hosted runner unavailable', delaySeconds: 120 });
  for (const annotations of [
    [],
    [{ ...capacity, annotation_level: 'notice' }],
    [{ ...capacity, path: 'file.txt' }],
    [{ ...capacity, message: 'Due to capacity constraints, jobs may experience longer queue times.' }],
    [capacity, { message: 'The operation was canceled by a user' }],
  ])
    strictEqual(await planRetry(run, jobs, () => annotations), null);
  strictEqual(await planRetry(run, [{ ...job, runner_id: 15 }], unavailable), null);
  const github = () => [{ ...capacity, message: 'An internal server error occurred.' }];
  strictEqual((await planRetry(run, [job], github)).reason, 'runner or service interruption');
});

test('a cancelled run requires exactly one confirmed unassigned hosted runner and no conflicting evidence', async () => {
  const cancelled = { ...run, conclusion: 'cancelled' };
  const skipped = { ...result, conclusion: 'skipped' };
  const jobs = [job, passed, skipped];
  const notice = { ...capacity, annotation_level: 'notice', message: 'Due to capacity constraints, jobs may queue.' };
  strictEqual((await planRetry(cancelled, jobs, () => [capacity, notice])).jobId, job.id);
  for (const annotations of [
    [],
    [notice],
    [{ ...capacity, message: 'An internal server error occurred.' }],
    [capacity, { ...notice, message: 'Manually cancelled by repository owner' }],
    [capacity, { ...notice, message: 'The operation was canceled.' }],
    [capacity, { ...capacity, message: 'Another failure' }],
  ])
    strictEqual(await planRetry(cancelled, jobs, () => annotations), null);
  for (const other of [
    { ...job, runner_id: 12 },
    { ...job, runner_name: 'assigned' },
    { ...job, conclusion: 'failure' },
    { ...job, steps: [{ name: 'Set up job', conclusion: 'success' }] },
    transfer('Run actions/checkout@v7'),
  ])
    strictEqual(await planRetry(cancelled, [other], unavailable), null);
  strictEqual(await planRetry(cancelled, [job, { ...passed, conclusion: 'cancelled' }], unavailable), null);
});

test('a mixed attempt, parallel failure or incomplete job cannot trigger recovery', async () => {
  for (const conclusion of ['success', 'timed_out', null])
    strictEqual(await planRetry({ ...run, conclusion }, [job], fail), null);
  for (const change of [
    { run_attempt: 2 },
    { run_id: 44 },
    { head_sha: 'other' },
    { status: 'queued' },
    { conclusion: 'failure' },
  ])
    strictEqual(await planRetry(run, [job, { ...passed, ...change }], fail), null);
  strictEqual(await planRetry(run, [job, job], fail), null);
  strictEqual(await planRetry({ ...run, run_attempt: 4 }, [{ ...job, run_attempt: 4 }], fail), null);
});

test('temporary transfer failures only count in a matching step with no other safety failure', async () => {
  for (const [step, error] of [
    ['Run actions/upload-artifact@v7', 'HTTP 502'],
    ['Run actions/download-artifact@v8', 'ECONNRESET'],
    ['Install desktop dependencies before listing tests', 'ETIMEDOUT'],
    ['Run actions/checkout@v7', '503 Service Unavailable'],
    ['Build the programs', 'error: failed to download package with status code: 502'],
  ])
    strictEqual((await planRetry(run, [transfer(step)], log(error))).jobId, job.id);

  const download = transfer('Run actions/download-artifact@v8');
  for (const text of [
    '404',
    'artifact not found',
    'checksum mismatch',
    'integrity check',
    'invalid signature',
    'artifact expired',
    'test result: FAILED',
    'error[E0308]',
    'unauthorized',
    'lockfile is not up to date',
  ]) {
    const error = text === '404' ? 'HTTP 404' : 'ECONNRESET ' + text;
    strictEqual(await planRetry(run, [download], log(error)), null);
  }
  for (const step of ['Sign the Tauri updater package', 'Rust tests', 'Clippy', 'Complete workflows in a browser'])
    strictEqual(await planRetry(run, [transfer(step)], log('ETIMEDOUT')), null);
  const old = (path) => (path.endsWith('/logs') ? '2026-01-01T11:59:00Z ECONNRESET' : []);
  strictEqual(await planRetry(run, [download], old), null);
  strictEqual(await planRetry(run, [download], log('ETIMEDOUT'.padEnd(8 * 1024 * 1024))), null);
});

test('a release plan must prove that publication and draft writes never ran', async () => {
  const release = { ...run, path: '.github/workflows/release.yml' };
  const draft = { ...job, id: 70, name: 'draft', conclusion: 'skipped' };
  const publish = { ...draft, id: 80, name: 'publish' };
  const build = { ...job, name: 'build-intel (macos-15-intel, macos-intel)' };
  strictEqual((await planRetry(release, [build, draft, publish], unavailable)).jobId, job.id);
  const cancelled = { ...release, conclusion: 'cancelled' };
  strictEqual((await planRetry(cancelled, [build, draft, publish], unavailable)).jobId, job.id);
  strictEqual(await planRetry(cancelled, [build, draft, publish], () => []), null);
  strictEqual(await planRetry(cancelled, [build, draft, { ...publish, conclusion: 'success' }], unavailable), null);
  for (const jobs of [
    [build, publish],
    [build, draft],
    [build, draft, { ...publish, conclusion: 'failure' }],
  ])
    strictEqual(await planRetry(release, jobs, fail), null);
  const download = { ...transfer('Run actions/download-artifact@v8'), name: 'draft' };
  strictEqual(await planRetry(release, [download, publish], fail), null);
  for (const conclusion of ['failure', 'success', 'cancelled', 'skipped']) {
    const write = { name: 'Make the draft after checking main again', conclusion };
    const plan = await planRetry(release, [{ ...download, steps: [...download.steps, write] }, publish], log('ECONNRESET'));
    strictEqual(plan?.jobId, conclusion === 'skipped' ? job.id : undefined);
  }
  await recover(release, { get: fail, wait: fail, retry: fail });
});

// Model an API that retains successful jobs while replacing the interrupted job on each attempt.
function fixture(pr = false) {
  const base = { ref: 'main', sha: 'b'.repeat(40), repo };
  const trigger = pr ? { ...run, event: 'pull_request', head_branch: 'ci/test', pull_requests: [{ number: 7, base }] } : run;
  const state = {
    trigger,
    next: { ...trigger },
    head: pr ? base.sha : run.head_sha,
    latest: run.id,
    delays: [],
    posts: [],
    extra: 0,
    pr: {
      number: 7,
      state: 'open',
      base,
      head: { ref: trigger.head_branch, sha: run.head_sha, repo },
      merge_commit_sha: 'c'.repeat(40),
    },
    parents: [{ sha: base.sha }, { sha: run.head_sha }],
    get(path) {
      const n = state.next.run_attempt;
      if (path === 'actions/runs/101') return { ...state.next };
      if (path === 'actions/runs/101/attempts/' + n + '/jobs?per_page=100') {
        const gate = state.next.conclusion === 'cancelled' ? { ...result, conclusion: 'skipped' } : result;
        const jobs = [{ ...job, id: 100 + n }, passed, gate].map((j) => ({ ...j, run_attempt: n }));
        return { jobs, total_count: jobs.length + state.extra };
      }
      if (path === 'check-runs/' + (100 + n) + '/annotations?per_page=100') return unavailable();
      if (path === 'git/ref/heads/main') return { object: { sha: state.head } };
      if (path === 'check-suites/21') return state.suite;
      if (path === 'pulls/7') return state.pr;
      if (path === 'git/commits/' + 'c'.repeat(40)) return { parents: state.parents };
      const query = pr ? 'pull_request&branch=ci%2Ftest' : 'workflow_dispatch&branch=main';
      if (path === 'actions/workflows/ci.yml/runs?event=' + query + '&per_page=1')
        return { workflow_runs: [{ id: state.latest }] };
      fail('Unexpected API read ' + path);
    },
    retry(id) {
      state.posts.push(id);
      state.next.run_attempt++;
    },
    wait(ms) {
      if (ms !== 30000) state.delays.push(ms);
    },
  };
  return state;
}

test('retries target the failed job and stop after the third request, even with duplicate events', async () => {
  for (const pr of [true, false]) {
    const state = fixture(pr);
    await recover(state.trigger, state);
    await recover(state.trigger, state);
    deepStrictEqual(state.delays, [120000, 300000, 600000]);
    deepStrictEqual(state.posts, [101, 102, 103]);
  }
});

test('a cancellation is rechecked against the original verdict before a targeted request', async () => {
  for (const change of ['none', 'before', 'during']) {
    const s = fixture();
    const trigger = { ...s.trigger, conclusion: 'cancelled' };
    if (change !== 'before') s.next.conclusion = 'cancelled';
    await recover(trigger, {
      ...s,
      wait() {
        if (change === 'during') s.next.conclusion = 'failure';
      },
      retry(id) {
        s.retry(id);
        s.next.conclusion = 'success';
      },
    });
    deepStrictEqual(s.posts, change === 'none' ? [101] : []);
  }
});

test('an empty event association requires matching evidence from the original run or check suite', async () => {
  for (const source of ['run', 'suite', 'missing', 'wrong head', 'ambiguous', 'changed base']) {
    const s = fixture(true);
    const original = { ...s.trigger.pull_requests[0], head: { sha: run.head_sha, ref: 'ci/test' } };
    s.trigger.pull_requests = [];
    s.next.pull_requests = source === 'run' ? [original] : [];
    s.next.check_suite_id = 21;
    s.suite = { id: 21, head_sha: run.head_sha, pull_requests: [original] };
    if (source === 'missing') s.suite.pull_requests = [];
    if (source === 'wrong head') s.suite.head_sha = 'other';
    if (source === 'ambiguous') s.suite.pull_requests.push(original);
    await recover(s.trigger, {
      ...s,
      wait() {
        if (source === 'changed base') {
          original.base = s.pr.base = { ref: 'main', sha: 'd'.repeat(40), repo };
          s.head = original.base.sha;
          s.parents[0].sha = original.base.sha;
        }
      },
      retry(id) {
        s.retry(id);
        s.next.conclusion = 'success';
      },
    });
    deepStrictEqual(s.posts, ['run', 'suite'].includes(source) ? [101] : []);
  }
});

test('the exact PR run title recovers missing associations only on the tested merge and current main', async () => {
  for (const change of [
    null,
    (s) => (s.pr.number = 8),
    (s) => (s.pr.base.repo = { full_name: 'fork/QuireHut' }),
    (s) => (s.pr.head.repo = null),
    (s) => (s.next.repository = { full_name: 'fork/QuireHut' }),
    (s) => (s.next.display_title += ' extra'),
    (s) => s.next.workflow_id++,
    (s) => (s.head = 'e'.repeat(40)),
    (s) => s.parents.reverse(),
    (s) => s.latest++,
    (s) => (s.next.pull_requests = [{ number: 8, head: s.pr.head, base: s.pr.base }]),
  ]) {
    const s = fixture(true);
    s.trigger.display_title = s.next.display_title = 'PR #7 against ' + s.pr.base.sha;
    s.trigger.pull_requests = s.next.pull_requests = [];
    s.next.check_suite_id = 21;
    s.suite = { id: 21, head_sha: run.head_sha, pull_requests: [] };
    let checked = false;
    await recover(s.trigger, {
      ...s,
      wait(ms) {
        if (ms === 120000) {
          checked = true;
          change?.(s);
        }
      },
      retry(id) {
        s.retry(id);
        s.next.conclusion = 'success';
      },
    });
    strictEqual(checked, true);
    deepStrictEqual(s.posts, change ? [] : [101]);
  }
});

test('wrong or ambiguous PR titles cannot replace run associations', async () => {
  const sha = 'b'.repeat(40);
  for (const title of [
    'PR #07 against ' + sha,
    'PR #7 against ' + sha + ' extra',
    'PR #7 against ' + sha.slice(0, 39),
    'PR #7 against ' + 'd'.repeat(40),
    'PR #0 against ' + sha,
    'PR #9007199254740993 against ' + sha,
  ]) {
    const s = fixture(true);
    s.trigger.display_title = s.next.display_title = title;
    s.trigger.pull_requests = s.next.pull_requests = [];
    await recover(s.trigger, { ...s, wait: fail, retry: fail });
  }
});

test('a fresh success or an ambiguous API response never leads to a second request', async () => {
  const state = fixture();
  await recover(run, {
    ...state,
    retry(id) {
      state.retry(id);
      state.next.conclusion = 'success';
    },
  });
  deepStrictEqual(state.posts, [101]);
  const other = fixture();
  await rejects(
    recover(run, {
      ...other,
      retry(id) {
        other.posts.push(id);
        throw Error('timeout');
      },
    }),
    /timeout/,
  );
  deepStrictEqual(other.posts, [101]);
});

test('a changed commit, duplicate run, partial response or cancellation during backoff stops recovery', async () => {
  for (const change of [
    (s) => s.latest++,
    (s) => s.extra++,
    (s) => s.next.run_attempt++,
    (s) => (s.next.conclusion = 'cancelled'),
    (s) => (s.head = 'moved'),
    (s) => (s.next.head_repository = { full_name: 'fork/QuireHut' }),
  ]) {
    const state = fixture();
    await recover(run, {
      ...state,
      wait() {
        change(state);
      },
    });
    deepStrictEqual(state.posts, []);
  }
});

test('an outdated pull request or changed merge parents cannot cause a rerun', async () => {
  for (const change of [
    (s) => (s.pr.state = 'closed'),
    (s) => (s.pr.head.sha = 'new'),
    (s) => (s.pr.base = { ref: 'main', sha: 'new' }),
    (s) => (s.pr.head.repo = null),
    (s) => s.parents.reverse(),
    (s) => (s.trigger.pull_requests = s.next.pull_requests = []),
  ]) {
    const state = fixture(true);
    change(state);
    await recover(state.trigger, { ...state, wait: fail, retry: fail });
  }
});

function trial(branch = 'work/fix-mac-release-bundle') {
  const owner = { login: 'golam-sorwar' };
  const trigger = {
    ...run,
    path: '.github/workflows/release.yml',
    conclusion: 'cancelled',
    display_title: 'Try installers',
    actor: owner,
    triggering_actor: owner,
    repository: repo,
    head_branch: branch,
  };
  const stopped = { ...job, name: 'build (macos-15, macos-apple-silicon)' };
  const jobs = [
    stopped,
    { ...passed, name: 'plan' },
    { ...passed, name: 'media', id: 13 },
    { ...passed, name: 'build (ubuntu-24.04, linux-x64)', id: 14 },
    { ...passed, name: 'build-windows (windows-2022, windows-x64)', id: 15 },
    { ...job, name: 'draft', id: 16, conclusion: 'skipped' },
    { ...job, name: 'publish', id: 17, conclusion: 'skipped' },
  ];
  const artifacts = [
    'media-windows-x64',
    'installer-media-source',
    'installer-linux-x64',
    'installer-windows-x64',
    'tried-linux-x64-attempt-1',
  ].map((name) => ({ name, expired: false, size_in_bytes: 100 }));
  const state = {
    trigger,
    next: { ...trigger },
    head: trigger.head_sha,
    latest: trigger.id,
    partial: 0,
    posts: [],
    jobs,
    artifacts,
    annotations: unavailable(),
    get(path) {
      if (path === 'actions/runs/101') return { ...state.next };
      if (path === 'actions/runs/101/attempts/1/jobs?per_page=100') return { jobs, total_count: jobs.length };
      if (path === 'actions/runs/101/artifacts?per_page=100') return { artifacts, total_count: artifacts.length + state.partial };
      if (path === 'check-runs/10/annotations?per_page=100') return state.annotations;
      if (path === 'git/ref/heads/' + branch) return { object: { sha: state.head } };
      if (
        path ===
        'actions/workflows/release.yml/runs?event=workflow_dispatch&branch=' + encodeURIComponent(branch) + '&per_page=1'
      )
        return { workflow_runs: [{ id: state.latest }] };
      fail('Unexpected trial read ' + path);
    },
    retry(id) {
      state.posts.push(id);
      state.next.run_attempt++;
      state.next.conclusion = 'success';
    },
    wait() {},
  };
  return state;
}

test('an owner trial can recover an unassigned installer job on the current work branch or main', async () => {
  for (const branch of ['work/fix-mac-release-bundle', 'main']) {
    const s = trial(branch);
    await recover(s.trigger, s);
    deepStrictEqual(s.posts, [10]);
  }
  const windows = trial();
  [windows.jobs[0].name, windows.jobs[4].name] = [windows.jobs[4].name, windows.jobs[0].name];
  windows.artifacts[3].name = 'installer-macos-apple-silicon';
  await recover(windows.trigger, windows);
  deepStrictEqual(windows.posts, [10]);
});

test('media recovery requires the dependent Windows job to have produced no payload', async () => {
  for (const retained of [true, false]) {
    const s = trial();
    [s.jobs[0].name, s.jobs[2].name] = [s.jobs[2].name, s.jobs[0].name];
    s.artifacts[0].name = 'installer-macos-apple-silicon';
    s.artifacts.splice(1, 1);
    if (!retained) {
      s.jobs[4].conclusion = 'skipped';
      s.artifacts.splice(2, 1);
    }
    await recover(s.trigger, s);
    deepStrictEqual(s.posts, retained ? [] : [10]);
  }
});

test('release events without an owner trial never enter the recovery loop', async () => {
  for (const change of [
    { display_title: 'Prepare private draft' },
    { display_title: 'Promote draft 42' },
    { display_title: 'release' },
    { event: 'pull_request' },
    { actor: { login: 'contributor' } },
    { head_branch: 'feature/test' },
    { head_branch: 'work/../main' },
    { head_repository: { full_name: 'fork/QuireHut' } },
  ])
    await recover({ ...trial().trigger, ...change }, { get: fail, retry: fail, wait: fail });
});

test('owner trial recovery stops when evidence changes or an artifact would collide', async () => {
  for (const change of [
    (s) => (s.next.display_title = 'Prepare private draft'),
    (s) => (s.next.actor = { login: 'other' }),
    (s) => (s.next.triggering_actor = { login: 'other' }),
    (s) => (s.next.head_repository = { full_name: 'fork/QuireHut' }),
    (s) => (s.head = 'moved'),
    (s) => s.latest++,
    (s) => (s.jobs[5].conclusion = 'success'),
    (s) => (s.jobs[6].conclusion = 'success'),
    (s) => s.jobs.splice(5, 1),
    (s) => s.jobs.splice(6, 1),
    (s) => (s.annotations = []),
    (s) => s.annotations.push({ message: 'Cancelled by user' }),
    (s) => s.partial++,
    (s) => (s.artifacts[0].expired = true),
    (s) => s.artifacts.splice(0, 1),
    (s) => s.artifacts.push({ ...s.artifacts[0], name: 'installer-macos-apple-silicon' }),
    (s) => s.artifacts.push({ ...s.artifacts[0], name: 'tried-macos-apple-silicon-attempt-2' }),
  ]) {
    const s = trial();
    let waited = false;
    await recover(s.trigger, {
      ...s,
      wait() {
        waited = true;
        change(s);
      },
    });
    strictEqual(waited, true);
    deepStrictEqual(s.posts, []);
  }
});

test('a language download outage can be followed by two nested Node error stacks', async () => {
  const step = transfer('Prepare PDF, OCR and model files');
  function evidence(status, extra = '', from = 'languages.mjs', caller = 'bundle') {
    const lines = [
      'Error: ara: ' + status,
      '    at ' + caller + ' (file:///home/runner/work/repo/scripts/' + from + ':52:24)',
      'Error: Command failed: node /home/runner/work/repo/scripts/languages.mjs bundle fast /tmp/tessdata ara',
      ...Array(21).fill('    at a caller'),
      extra,
      '##[error]Process completed with exit code 1.',
      '##[group]Run actions/upload-artifact@v7',
      ...Array(24).fill('    diagnostic upload setup'),
    ];
    return log(lines.join('\n2026-01-01T12:00:01.1234567Z '));
  }
  strictEqual((await planRetry(run, [step], evidence(503)))?.jobId, job.id);
  for (const status of [429, 503, 'UND_ERR_SOCKET', 'EAI_AGAIN'])
    strictEqual((await planRetry(run, [step], evidence(status, '', 'languages.mjs', 'languageFile')))?.jobId, job.id);
  for (const get of [evidence(403), evidence(404), evidence(501), evidence(505), evidence(503, 'checksum mismatch'), evidence(503, '', 'other.mjs')])
    strictEqual(await planRetry(run, [step], get), null);
  strictEqual(await planRetry(run, [transfer('Rust tests')], evidence(503)), null);
});

test('both Mac queues can be recovered together only when every cancellation is confirmed', async () => {
  const lint = { ...job, id: 13, name: 'lint (macos-15)' };
  const gate = { ...result, steps: [{ name: 'Require every selected check to succeed', conclusion: 'failure' }] };
  const jobs = [lint, job, passed, gate];
  const notice = { ...capacity, annotation_level: 'notice', message: 'Due to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times.' };
  const confirmed = () => [capacity, notice];
  deepStrictEqual((await planRetry(run, jobs, confirmed))?.jobIds, [10, 13]);
  for (const other of [
    { ...lint, runner_id: 45 },
    { ...lint, conclusion: 'failure' },
    { ...lint, id: job.id },
    { ...lint, steps: [{ name: 'Set up job', conclusion: 'cancelled' }] },
  ])
    strictEqual(await planRetry(run, [job, other, gate], confirmed), null);
  strictEqual(await planRetry(run, jobs, (path) => path.startsWith('check-runs/13/') ? [notice] : confirmed()), null);
  strictEqual(await planRetry(run, jobs, () => [...confirmed(), { message: 'Manually cancelled' }]), null);
  strictEqual(await planRetry(run, [job, lint, result], confirmed), null);
  strictEqual(await planRetry(run, [...jobs, { ...passed, id: 16, name: 'preflight', conclusion: 'failure' }], confirmed), null);
  for (const changed of [false, true]) {
    const s = fixture(true);
    let next = lint;
    const posts = [];
    await recover(s.trigger, {
      get(path) {
        if (path.endsWith('/jobs?per_page=100')) return { jobs: [job, next, passed, gate], total_count: 4 };
        if (path.includes('/annotations?')) return confirmed();
        return s.get(path);
      },
      wait(ms) {
        if (ms === 120000 && changed) next = { ...lint, id: 15 };
      },
      retry: fail,
      retryFailed(id) {
        posts.push(id);
        s.next = { ...run, run_attempt: 2, conclusion: 'success' };
      },
    });
    deepStrictEqual(posts, changed ? [] : [run.id]);
  }
});
