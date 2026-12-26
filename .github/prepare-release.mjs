// Manual owner workflow only. Signing and publication stay in the protected release workflow.
import { ok } from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { appendFileSync, readFileSync } from 'node:fs';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';

const repository = 'golam-sorwar/QuireHut';
const positive = (n) => Number.isSafeInteger(n) && n > 0;
const read = (file) => readFileSync(file, 'utf8');
const number = '(0|[1-9][0-9]*)';
const stable = new RegExp('^' + [number, number, number].join('\\.') + '$');

export function prerequisites(env) {
  const { RELEASE_VERSION: version, GITHUB_SHA: sha } = env;
  ok(
    env.GITHUB_REPOSITORY === repository &&
      env.GITHUB_REF === 'refs/heads/main' &&
      env.GITHUB_EVENT_NAME === 'workflow_dispatch' &&
      env.GITHUB_ACTOR === 'golam-sorwar' &&
      env.GITHUB_TRIGGERING_ACTOR === env.GITHUB_ACTOR,
    'Only the owner may dispatch on main',
  );
  ok(
    /^[0-9a-f]{40}$/.test(sha) &&
      stable.test(version) &&
      /^[1-9]\d*$/.test(env.GITHUB_RUN_ID) &&
      ['true', 'false'].includes(env.AUTHORIZE_PUBLICATION),
    'Invalid release inputs',
  );
  ok(
    JSON.parse(read('apps/desktop/package.json')).version === version &&
      read('Cargo.toml').match(/^version = "([^"]+)"$/m)?.[1] === version &&
      read('CHANGELOG.md')
        .split('\n')
        .some((line) => line.split(' ').slice(0, 2).join(' ') === '## ' + version) &&
      read('docs/release-notes.md')
        .split('\n')
        .includes('## New in ' + version) &&
      read('docs/release-notes.md').includes('/releases/download/v' + version + '/'),
    'Check the version, changelog, release notes and links',
  );
}

// Read the same required job sets as the publication gate. Unknown formats must stop the release.
export function requiredJobs(kind) {
  const list = read('scripts/publish.sh')
    .split('required_' + kind + '_jobs=(\n')[1]
    ?.split('\n)')[0];
  const names = list?.split('\n').map((line) => line.match(/^  "([^"]+)"$/)?.[1]);
  ok(names?.every(Boolean) && names.length >= (kind === 'ci' ? 8 : 7), 'Cannot read the release gates');
  return names;
}

function complete(page, key) {
  ok(Array.isArray(page[key]) && page[key].length === page.total_count, 'Incomplete ' + key);
  return page[key];
}

function passed(jobs, name) {
  const found = jobs.filter((j) => j.name === name);
  return found.length === 1 && found[0].conclusion === 'success';
}

function assertNoCollision(jobs, jobId, artifacts, attempt) {
  const name = jobs.find((j) => j.id === jobId)?.name;
  const target = name?.match(/^build(?:-intel|-windows)? \([^,]+, ([a-z0-9-]+)\)$/)?.[1];
  ok(target || ['plan', 'media', 'draft'].includes(name), 'Unknown retry scope');
  for (const artifact of artifacts) {
    const diagnostic = artifact.name.match(/^tried-[a-z0-9-]+-attempt-([1-9]\d*)$/);
    if (diagnostic && Number(diagnostic[1]) <= attempt) continue;
    ok(
      !diagnostic &&
        artifact.expired === false &&
        artifact.size_in_bytes > 0 &&
        (name === 'draft' ||
          (target && artifact.name !== 'installer-' + target) ||
          (name === 'media' && !/(-windows-x64|-media-source)$/.test(artifact.name))),
      'An expired or colliding artifact prevents safe recovery',
    );
  }
}

export async function prepare(env, { get, post, verify, checkDraft, wait, planRetry, report }) {
  prerequisites(env);
  const { GITHUB_SHA: sha, RELEASE_VERSION: version } = env;
  const tag = 'v' + version;
  const publish = env.AUTHORIZE_PUBLICATION === 'true';
  report('## QuireHut ' + tag + ' at ' + sha + '\n\nPublication authorised: ' + publish);
  async function frozen() {
    ok((await get('commits/main')).sha === sha, 'Main moved. The frozen release cannot continue');
  }
  async function release() {
    const releases = await get('releases?per_page=100');
    ok(releases.length < 100, 'Incomplete release history');
    const matches = releases.filter((r) => r.tag_name === tag);
    ok(matches.length <= 1, 'Multiple releases match the version');
    const r = matches[0];
    if (r)
      ok(
        positive(r.id) && r.target_commitish === sha && !r.prerelease && typeof r.draft === 'boolean',
        'Release does not match frozen main',
      );
    return r;
  }
  async function runs(workflow) {
    const query = '/runs?head_sha=' + sha + '&branch=main&event=workflow_dispatch&per_page=100';
    return complete(await get('actions/workflows/' + workflow + '.yml' + query), 'workflow_runs');
  }
  async function activeOwner() {
    const run = await current('prepare-release', Number(env.GITHUB_RUN_ID));
    ok(
      run.status === 'in_progress' &&
        run.run_attempt === 1 &&
        run.actor?.login === env.GITHUB_ACTOR &&
        run.triggering_actor?.login === env.GITHUB_ACTOR &&
        run.display_title === 'Prepare ' + tag + ' / publish ' + publish,
      'The owner dispatch is no longer active or its authorisation changed',
    );
  }
  async function noPriorPromotion(id) {
    const history = await runs('release');
    ok(
      history.every((r) => r.status === 'completed' && r.display_title),
      'Incomplete release history or active release',
    );
    // Even a failed or cancelled promotion may have made a public write.
    ok(
      !history.some((r) => r.display_title === 'Promote draft ' + id),
      'Promotion already attempted for this draft. Inspect the previous run before manual intervention',
    );
  }
  let production;
  async function beforeWrite() {
    if (production) {
      const latest = (await runs('ci'))[0];
      ok(
        latest?.id === production.id &&
          latest.run_attempt === production.run_attempt &&
          latest.status === 'completed' &&
          latest.conclusion === 'success',
        'Production evidence changed',
      );
    }
    await activeOwner();
    await frozen();
  }
  async function start(workflow, inputs) {
    await beforeWrite();
    // Require GitHub's exact dispatch result. Never infer identity from the newest run or replay a POST.
    if (workflow === 'release') inputs.controller = env.GITHUB_RUN_ID;
    const response = await post('actions/workflows/' + workflow + '.yml/dispatches', { ref: 'main', inputs });
    ok(positive(response?.workflow_run_id), 'Ambiguous dispatch. Inspect Actions before continuing');
    return response.workflow_run_id;
  }
  async function current(workflow, id) {
    ok(positive(id), 'Missing run ID');
    const r = await get('actions/runs/' + id);
    ok(
      r.id === id &&
        r.repository.full_name === repository &&
        r.head_repository?.full_name === repository &&
        r.event === 'workflow_dispatch' &&
        r.path === '.github/workflows/' + workflow + '.yml' &&
        r.head_branch === 'main' &&
        r.head_sha === sha &&
        positive(r.run_attempt),
      'Unexpected workflow run',
    );
    return r;
  }
  async function jobs(r) {
    const list = complete(await get('actions/runs/' + r.id + '/attempts/' + r.run_attempt + '/jobs?per_page=100'), 'jobs');
    ok(
      list.every((j) => j.run_id === r.id && j.run_attempt === r.run_attempt && j.head_sha === sha && j.status === 'completed'),
      'Mixed or incomplete job attempts',
    );
    return list;
  }
  async function retry(r, list) {
    ok(r.run_attempt <= 3, 'Recovery limit reached');
    const decision = await planRetry(r, list, get);
    ok(positive(decision?.jobId), 'Run failed without a confirmed temporary cause');
    return decision;
  }
  async function waitForRun(workflow, id, mode, rDraftId) {
    report('- [' + mode + ' run ' + id + '](https://github.com/' + repository + '/actions/runs/' + id + ')');
    let expected = 1;
    for (;;) {
      const r = await current(workflow, id);
      if (mode === 'draft' || mode === 'publish') {
        ok(
          r.run_attempt === expected && r.actor?.login === 'github-actions[bot]' && r.triggering_actor?.login === r.actor.login,
          'Unexpected release actor or attempt',
        );
        ok(
          r.display_title === (mode === 'draft' ? 'Prepare private draft' : 'Promote draft ' + rDraftId),
          'Unexpected release operation',
        );
      }
      if (r.status !== 'completed') {
        await wait(30000);
        continue;
      }
      await frozen();
      const list = await jobs(r);
      if (r.conclusion === 'success') return { run: r, list };
      ok(mode === 'ci' || mode === 'draft', 'Release run failed. No automatic replay');
      const { jobId, delaySeconds } = await retry(r, list);
      if (mode === 'draft') {
        // Only the controller's own draft may retry, before any write, on unchanged evidence.
        await wait(delaySeconds * 1000);
        const fresh = await current(workflow, id);
        ok(
          fresh.run_attempt === r.run_attempt &&
            fresh.status === 'completed' &&
            fresh.conclusion === r.conclusion &&
            (await retry(fresh, await jobs(fresh))).jobId === jobId,
          'Recovery eligibility changed',
        );
        const page = await get('actions/runs/' + id + '/artifacts?per_page=100');
        assertNoCollision(list, jobId, complete(page, 'artifacts'), r.run_attempt);
        ok(!(await release()), 'A release appeared before recovery');
        ok((await runs(workflow))[0]?.id === id, 'A newer release run exists');
        await beforeWrite();
        await post('actions/jobs/' + jobId + '/rerun', {});
      }
      // CI recovery is owned by its workflow_run listener. Never race it with a second request.
      expected = r.run_attempt + 1;
      for (let n = 0; ; n++) {
        ok(n < 50, 'Timed out waiting for recovery');
        await wait(30000);
        const next = await current(workflow, id);
        if (next.run_attempt === expected) break;
        ok(next.run_attempt === r.run_attempt, 'Unexpected recovery attempt');
      }
      report('- Recovery started for job ' + jobId + ' on attempt ' + expected);
    }
  }

  async function draftRun() {
    for (const candidate of await runs('release')) {
      const r = await current('release', candidate.id);
      if (r.status !== 'completed' || r.conclusion !== 'success' || r.display_title !== 'Prepare private draft') continue;
      const list = await jobs(r);
      if (passed(list, 'draft')) return { run: r, list };
    }
    throw new Error('No matching successful draft run. Refusing to rebuild');
  }
  async function verified(draft, r, accepted) {
    const { run, list } = draft;
    ok(
      requiredJobs('draft').every((name) => passed(list, name)),
      'Missing mandatory draft job',
    );
    const manifest = r.assets.find((a) => a.name === 'SHA256SUMS.txt')?.digest;
    ok(/^sha256:[0-9a-f]{64}$/.test(manifest), 'Missing checksum manifest');
    const values = {
      promote_run_id: String(run.id),
      promote_run_attempt: String(run.run_attempt),
      promote_sha: sha,
      promote_draft_id: String(r.id),
      promote_manifest_sha256: manifest.slice(7),
    };
    if (accepted)
      ok(
        !r.draft &&
          accepted.promote_draft_id === values.promote_draft_id &&
          accepted.promote_manifest_sha256 === values.promote_manifest_sha256,
        'Published release changed',
      );
    const proof = await verify({ run: String(run.id), sha, version, public: !r.draft, manifest: manifest.slice(7) });
    ok(
      Object.entries(values).every(([key, value]) => proof[key] === value),
      'Unexpected verification evidence',
    );
    const latest = await current('release', run.id);
    ok(
      latest.status === 'completed' && latest.conclusion === 'success' && latest.run_attempt === run.run_attempt,
      'Draft attempt changed',
    );
    report(
      '- Verified ' +
        (r.draft ? 'private draft ' : 'public release ') +
        r.id +
        ', draft run ' +
        run.id +
        ' attempt ' +
        run.run_attempt +
        ', manifest ' +
        manifest,
    );
    return values;
  }
  await frozen();
  const active = (await runs('release')).filter((r) => r.status !== 'completed');
  ok(active.length <= 1, 'Multiple release operations are in progress');
  if (active.length) await waitForRun('release', active[0].id, 'existing');
  let r = await release();
  let draft;
  if (!r || r.draft) {
    ok(env.GITHUB_RUN_ATTEMPT === '1', 'A new owner dispatch is required for a private release');
    if (r && publish) await noPriorPromotion(r.id);
    await checkDraft();
    const latest = (await runs('ci'))[0];
    const id = latest ? latest.id : await start('ci', { expected_sha: sha });
    const ci = await waitForRun('ci', id, 'ci');
    ok(
      [...requiredJobs('ci'), 'scope', 'website / verify'].every((name) => passed(ci.list, name)),
      'Missing mandatory production job',
    );
    production = ci.run;
    if (!r) {
      ok(
        !(await release()) && (await runs('release')).every((run) => run.status === 'completed'),
        'Another release operation started during CI',
      );
      const draftId = await start('release', { draft: 'true', publish: 'false', expected_sha: sha });
      draft = await waitForRun('release', draftId, 'draft');
      r = await release();
      ok(r?.draft, 'Expected a private draft');
    }
  }
  draft ??= await draftRun();
  const evidence = await verified(draft, r);
  await frozen();
  if (r.draft && publish) {
    const fresh = await release();
    ok(
      fresh?.id === r.id &&
        fresh.draft &&
        fresh.assets.find((a) => a.name === 'SHA256SUMS.txt')?.digest === 'sha256:' + evidence.promote_manifest_sha256,
      'Release changed before promotion',
    );
    await noPriorPromotion(r.id);
    const promotion = await start('release', { publish: 'true', draft: 'false', ...evidence });
    const { list } = await waitForRun('release', promotion, 'publish', r.id);
    ok(
      passed(list, 'publish') &&
        passed(list, 'plan') &&
        list.every((j) => ['plan', 'publish'].includes(j.name) || j.conclusion === 'skipped'),
      'Unexpected work in promotion',
    );
    r = await release();
    await verified(draft, r, evidence);
  }
  report(
    r.draft
      ? 'Draft verified. Publication is off.'
      : 'Verified [public release](https://github.com/' + repository + '/releases/tag/' + tag + ').',
  );
  return {
    version,
    sha,
    release_id: r.id,
    public: !r.draft,
    draft_run: draft.run.id,
    manifest: evidence.promote_manifest_sha256,
  };
}

function api(path, body) {
  const args = ['api', '-H', 'X-GitHub-Api-Version: 2026-03-10', 'repos/' + repository + '/' + path];
  if (body) args.push('--method', 'POST', '--input', '-');
  const text = execFileSync('gh', args, {
    input: JSON.stringify(body),
    encoding: 'utf8',
    stdio: ['pipe', 'pipe', 'inherit'],
    maxBuffer: 8 * 1024 * 1024,
    timeout: 60000,
  });
  return path.endsWith('/logs') ? text : text && JSON.parse(text);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { planRetry } = await import('./ci-recover.mjs');
  const report = (line) => {
    appendFileSync(process.env.GITHUB_STEP_SUMMARY, line + '\n');
    console.log(line);
  };
  try {
    ok(execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim() === process.env.GITHUB_SHA);
    const outputs = await prepare(process.env, {
      get: api,
      post: api,
      report,
      planRetry,
      wait: sleep,
      checkDraft: () => execFileSync('bash', ['scripts/publish.sh', '--check-draft'], { stdio: 'inherit' }),
      verify: async (options) => {
        const { inspect } = await import('./verify-release.mjs');
        return inspect(options);
      },
    });
    for (const [key, value] of Object.entries(outputs)) appendFileSync(process.env.GITHUB_OUTPUT, key + '=' + value + '\n');
  } catch (error) {
    report('Stopped. Check the linked runs and current release state before a new dispatch.');
    throw error;
  }
}
