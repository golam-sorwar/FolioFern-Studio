// Treat run metadata, annotations and logs as data only. No PR files or artifacts enter this job.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

const repo = 'golam-sorwar/QuireHut';
const ci = '.github/workflows/ci.yml';
const release = '.github/workflows/release.yml';
const owner = repo.split('/')[0];
const delays = [120, 300, 600];
const id = (n) => Number.isSafeInteger(n) && n > 0;
const interruptedRun = (run) => run.conclusion === 'failure' || run.conclusion === 'cancelled';
const never = [
  /\bcancel(?:l?ed|l?ing|l?ation)?\b|superseded|signature|checksum|digest mismatch|integrity check|certificate|differs from the published file/i,
  /unauthori[sz]ed|forbidden|permission denied|expired artifact|artifact .{0,120}(?:expired|not found|already exists)/i,
  /test result: FAILED|error\[E\d+\]|could not compile|failed to compile|lockfile is not up to date|ERR_PNPM_OUTDATED/i,
];
const unsafe = (text) => never.some((pattern) => pattern.test(text));
const runnerFailure = /^The (?:hosted )?runner .* lost communication with the server\b|^An internal server error occurred\b/i;
const transfer = new Set([
  'Set up job',
  'Test runner',
  'Windows checkers',
  'Linux libraries and checkers',
  'macOS libraries and checkers',
  'Python packages the tests use',
  'Install desktop dependencies before listing tests',
  'Prepare PDF, OCR and model files',
  'Prepare the two local models exercised by integration tests',
  'Run node scripts/setup.mjs',
  'Run pnpm install --frozen-lockfile',
  'Install Mac tools for compiling FFmpeg',
]);
const install = /^Run (?:rustup toolchain install|sudo apt-get|choco install) /;
const action = /^Run (?:actions\/(?:checkout|setup-node|setup-python|upload-artifact|download-artifact)|pnpm\/action-setup)@/;
const interrupted =
  /(?:ECONNRESET|ETIMEDOUT|EAI_AGAIN|Connection (?:timed out|reset by peer)|Temporary failure (?:in name resolution|resolving)|curl: \((?:6|7|28|52|56)\)|(?:HTTP(?:\/\S+)?|status(?: code)?|error|response|returned)[: ]+(?:429|50[0234])\b|502 Bad Gateway|503 Service Unavailable|504 Gateway Timeout)/i;

async function cause(job, get, cancelled) {
  const annotations = await get(`check-runs/${job.id}/annotations?per_page=100`);
  if (!Array.isArray(annotations) || annotations.length >= 100 || annotations.some((a) => unsafe(a.message) || unsafe(a.title)))
    return null;
  const failures = annotations.filter((a) => a.annotation_level === 'failure' && a.path === '.github');
  const steps = job.steps.filter((step) => ['failure', 'cancelled'].includes(step.conclusion));
  // A capacity notice on its own can also accompany a manual cancellation.
  const unassigned = !job.steps.length && job.runner_id === 0 && !job.runner_name;
  const capacity = failures.find(
    (a) => a.message === 'The job was not acquired by Runner of type hosted even after multiple attempts',
  );
  if (
    cancelled &&
    (job.conclusion !== 'cancelled' ||
      !capacity ||
      !unassigned ||
      annotations.some(
        (a) => a !== capacity && !(a.annotation_level === 'notice' && /^Due to capacity constraints,/.test(a.message)),
      ))
  )
    return null;
  if (unassigned && capacity) return 'hosted runner unavailable';
  if (!steps.length && failures.some((a) => runnerFailure.test(a.message))) return 'runner or service interruption';
  if (job.conclusion !== 'failure' || steps.length !== 1 || steps[0].conclusion !== 'failure') return null;
  const step = steps[0];
  const cargo = /^(?:Build the programs|Build the tests|Build workspace|Clippy)$/.test(step.name);
  if (!transfer.has(step.name) && !action.test(step.name) && !install.test(step.name) && !cargo) return null;
  if (failures.some((a) => runnerFailure.test(a.message))) return 'runner or service interruption';

  // Only inspect the failing step. An earlier successful download may have had a transient error.
  const log = await get(`actions/jobs/${job.id}/logs`);
  if (typeof log !== 'string' || Buffer.byteLength(log) > 8 * 1024 * 1024) return null;
  const from = Date.parse(step.started_at);
  const until = Date.parse(step.completed_at) + 1000;
  const lines = log.split(/\r?\n/).filter((line) => {
    const time = Date.parse(line.slice(0, 40).split(' ', 1)[0]);
    return time >= from && time < until;
  });
  if (lines.some((line) => line.length > 16384 || unsafe(line))) return null;
  // Job timestamps lose the fraction of a second. A diagnostic upload can
  // start in the same second in which the failed command exited.
  const exit = lines.findLastIndex((line) => line.includes('##[error]Process completed with exit code '));
  if (exit >= 0 && lines[exit + 1]?.includes('##[group]Run ')) lines.length = exit + 1;
  // The OCR builder invokes the language downloader in a child process. Two stack
  // traces separate the transfer failure from the runner's final exit code.
  if (step.name === 'Prepare PDF, OCR and model files') {
    const end = lines.slice(-48).map((line) => line.replace(/^\S+ /, ''));
    const outage = /^Error: [a-z][a-z0-9_]*: (429|50[0234]|ECONNRESET|ECONNREFUSED|ETIMEDOUT|EAI_AGAIN|ENETUNREACH|EHOSTUNREACH|UND_ERR_(?:SOCKET|(?:CONNECT|HEADERS|BODY)_TIMEOUT))$/;
    const index = end.findLastIndex((line) => outage.test(line));
    if (
      index >= 0 &&
      /^\s+at (?:bundle|languageFile) \(file:\/\/\/.*\/scripts\/languages\.mjs:\d+:\d+\)$/.test(end[index + 1]) &&
      end.slice(index + 2).some((line) => /^Error: Command failed: node .*[/\\]scripts[/\\]languages\.mjs bundle fast /.test(line))
    )
      return 'temporary language download failure';
  }
  const tail = lines.slice(-16).join('\n');
  if (!interrupted.test(tail)) return null;
  if (cargo && !/error: failed to (?:download|fetch)|failed to get .* as a dependency/i.test(tail)) return null;
  return 'temporary download or transfer failure';
}

// The listener must never replay a draft or a promotion. Only the release controller owns draft retries.
function trial(run) {
  return (
    run.path === release &&
    run.event === 'workflow_dispatch' &&
    run.display_title === 'Try installers' &&
    run.actor?.login === owner &&
    run.head_repository?.full_name === repo &&
    (run.head_branch === 'main' || /^work\/[\w-][\w.-]*(?:\/[\w-][\w.-]*)*$/.test(run.head_branch))
  );
}

async function trialArtifacts(run, jobs, get) {
  // A retry can only add the interrupted payload. Every retained payload must match a successful producer.
  const media = jobs.find((job) => job.name === 'media');
  const targets = new Set();
  const expected = new Set();
  for (const job of jobs) {
    if (job.conclusion === 'skipped' || job.name === 'plan') continue;
    if (job.name === 'media') {
      if (job.conclusion === 'success') {
        expected.add('media-windows-x64');
        expected.add('installer-media-source');
      }
    } else {
      const target = job.name.match(
        /^build(?:-intel|-windows)? \([^,]+, (linux-x64|windows-x64|macos-intel|macos-apple-silicon)\)$/,
      )?.[1];
      if (!target || targets.has(target) || (target === 'windows-x64' && media?.conclusion !== 'success')) return false;
      targets.add(target);
      if (job.conclusion === 'success') expected.add('installer-' + target);
    }
  }
  const page = await get('actions/runs/' + run.id + '/artifacts?per_page=100');
  if (page.artifacts.length !== page.total_count) return false;
  for (const artifact of page.artifacts) {
    const diagnostic = artifact.name.match(/^tried-[a-z0-9-]+-attempt-([1-9]\d*)$/);
    if (diagnostic && Number(diagnostic[1]) <= run.run_attempt) continue;
    if (artifact.expired !== false || !id(artifact.size_in_bytes) || !expected.delete(artifact.name)) return false;
  }
  return !expected.size;
}

// The release controller also checks the draft inputs, existing artifacts and current main before any retry.
export async function planRetry(run, jobs, get) {
  if (run.status !== 'completed' || !interruptedRun(run) || !id(run.id) || !id(run.run_attempt)) return null;
  const delaySeconds = delays[run.run_attempt - 1];
  if (!delaySeconds || !Array.isArray(jobs) || !jobs.length || jobs.length > 100) return null;
  if (
    jobs.some(
      (j) =>
        !id(j.id) ||
        j.run_id !== run.id ||
        j.head_sha !== run.head_sha ||
        j.status !== 'completed' ||
        j.run_attempt !== run.run_attempt ||
        !Array.isArray(j.steps),
    )
  )
    return null;
  if (new Set(jobs.map((j) => j.name)).size !== jobs.length) return null;

  if (run.path === release) {
    if (run.event !== 'workflow_dispatch' || (run.head_branch !== 'main' && !trial(run))) return null;
    const draft = jobs.find((j) => j.name === 'draft');
    if (!draft || jobs.find((j) => j.name === 'publish')?.conclusion !== 'skipped') return null;
    if (trial(run) && (draft.conclusion !== 'skipped' || jobs.find((j) => j.name === 'plan')?.conclusion !== 'success'))
      return null;
    if (draft.conclusion !== 'skipped') {
      const idle = !draft.steps.length && draft.runner_id === 0;
      const write = draft.steps.find((s) => s.name === 'Make the draft after checking main again');
      if (draft.conclusion === 'success' || (!idle && write?.conclusion !== 'skipped')) return null;
    }
  } else if (run.path !== ci) return null;

  const failed = jobs.filter((j) => !['skipped', 'success'].includes(j.conclusion));
  const cancelled = run.conclusion === 'cancelled';
  if (cancelled && failed.length !== 1) return null;
  const targets = failed.filter(
    (j) => !(run.path === ci && j.name === 'CI result' && j.conclusion === 'failure' && failed.length > 1),
  );
  // Both Mac jobs can exhaust the hosted queue together. A failed-jobs
  // request is safe only when the gate is the sole additional failure.
  if (run.path === ci && targets.length > 1 && !cancelled) {
    const gate = failed.find((j) => j.name === 'CI result' && j.conclusion === 'failure');
    const errors = gate?.steps.filter((s) => ['failure', 'cancelled'].includes(s.conclusion));
    if (
      errors?.length !== 1 ||
      errors[0].name !== 'Require every selected check to succeed' ||
      errors[0].conclusion !== 'failure' ||
      new Set(jobs.map((j) => j.id)).size !== jobs.length ||
      !targets.every((j) => j.conclusion === 'cancelled' && /^(?:lint|test) \(/.test(j.name))
    )
      return null;
    for (const j of targets) if ((await cause(j, get, true)) !== 'hosted runner unavailable') return null;
    const jobIds = targets.map((j) => j.id).sort((a, b) => a - b);
    return { jobId: jobIds[0], jobIds, delaySeconds, reason: 'hosted runners unavailable' };
  }
  // A parallel failure of unknown origin must be investigated before anything is repeated.
  if (targets.length !== 1 || !['failure', 'cancelled'].includes(targets[0].conclusion)) return null;
  const job = targets[0];
  if (run.path !== ci && !/^(?:media|build(?:-intel|-windows)? \(.+\)|draft)$/.test(job.name)) return null;
  const reason = await cause(job, get, cancelled);
  return reason ? { jobId: job.id, delaySeconds, reason } : null;
}

// A branch search cannot prove which base was tested. Only use associations bound to the run.
async function association(trigger, run, get) {
  if (trigger.display_title !== run.display_title) return null;
  const title = /^PR #([1-9]\d*) against ([a-f0-9]{40})$/.exec(run.display_title);
  const event = trigger.pull_requests;
  const live = run.pull_requests;
  if (!Array.isArray(event) || !Array.isArray(live) || event.length > 1 || live.length > 1) return null;
  let pulls = event.length ? event : live;
  if (!pulls.length && id(run.check_suite_id)) {
    const suite = await get('check-suites/' + run.check_suite_id);
    if (suite.id !== run.check_suite_id || suite.head_sha !== run.head_sha || !Array.isArray(suite.pull_requests)) return null;
    pulls = suite.pull_requests;
  }
  // GitHub sometimes returns no linked PR anywhere. The title records both original values.
  if (!pulls.length && title && id(Number(title[1]))) return { number: Number(title[1]), base: { sha: title[2] } };
  const original = pulls[0];
  if (pulls.length !== 1 || !id(original.number) || original.base?.ref !== 'main') return null;
  if (title && (original.number !== Number(title[1]) || original.base.sha !== title[2])) return null;
  for (const link of [...pulls, ...live]) {
    if (link.number !== original.number || link.base?.sha !== original.base.sha || link.base.ref !== 'main') return null;
    if ((!event.length || link.head) && (link.head?.sha !== run.head_sha || link.head.ref !== run.head_branch)) return null;
  }
  return original;
}

async function current(trigger, run, get) {
  if (
    trigger.head_repository?.full_name !== repo ||
    run.head_repository?.full_name !== repo ||
    run.repository?.full_name !== repo ||
    !id(run.workflow_id) ||
    !/^[a-f0-9]{40}$/.test(run.head_sha) ||
    run.path !== trigger.path ||
    run.head_branch !== trigger.head_branch ||
    trigger.id !== run.id ||
    run.event !== trigger.event ||
    run.head_sha !== trigger.head_sha ||
    run.workflow_id !== trigger.workflow_id
  )
    return false;
  const { event, head_branch: branch } = run;
  let identity = run.head_sha;
  if (event === 'workflow_dispatch') {
    if (run.path === ci && branch !== 'main') return false;
    if ((await get('git/ref/heads/' + branch)).object.sha !== run.head_sha) return false;
  } else if (event === 'pull_request') {
    const original = await association(trigger, run, get);
    if (!original) return false;
    const pr = await get(`pulls/${original.number}`);
    if (
      pr.number !== original.number ||
      pr.state !== 'open' ||
      pr.base.repo?.full_name !== repo ||
      pr.head.repo?.full_name !== repo ||
      pr.head.ref !== branch ||
      pr.head.sha !== run.head_sha ||
      pr.base.ref !== 'main' ||
      pr.base.sha !== original.base?.sha ||
      (await get('git/ref/heads/main')).object.sha !== pr.base.sha ||
      !/^[a-f0-9]{40}$/.test(pr.merge_commit_sha)
    )
      return false;
    identity = [original.number, pr.base.sha, pr.merge_commit_sha].join('/');
    const merge = await get(`git/commits/${pr.merge_commit_sha}`);
    if (merge.parents.length !== 2 || merge.parents[0].sha !== pr.base.sha || merge.parents[1].sha !== pr.head.sha) return false;
  } else return false;
  const workflow = run.path === ci ? 'ci.yml' : 'release.yml';
  const latest = await get(`actions/workflows/${workflow}/runs?event=${event}&branch=${encodeURIComponent(branch)}&per_page=1`);
  return latest.workflow_runs[0]?.id === run.id ? identity : null;
}

export async function recover(trigger, { get, retry, retryFailed, wait = sleep }) {
  if (
    !trigger ||
    (trigger.path !== ci && !trial(trigger)) ||
    !id(trigger.id) ||
    !id(trigger.run_attempt) ||
    !interruptedRun(trigger)
  )
    return;
  const url = `actions/runs/${trigger.id}`;
  async function inspect(attempt) {
    const run = await get(url);
    if (run.run_attempt !== attempt || !interruptedRun(run)) return null;
    if (attempt === trigger.run_attempt && run.conclusion !== trigger.conclusion) return null;
    if (trigger.path === release) {
      // Only a retry requested by this invocation may have the Actions bot as its triggering actor.
      const ownRetry = attempt > trigger.run_attempt && run.triggering_actor?.login === 'github-actions[bot]';
      if (!trial(run) || run.repository?.full_name !== repo || (!ownRetry && run.triggering_actor?.login !== owner)) return null;
    }
    const page = await get(url + '/attempts/' + attempt + '/jobs?per_page=100');
    if (page.jobs.length !== page.total_count) return null;
    const plan = await planRetry(run, page.jobs, get);
    if (!plan || (trigger.path === release && !(await trialArtifacts(run, page.jobs, get)))) return null;
    const identity = await current(trigger, run, get);
    return identity ? { ...plan, identity, conclusion: run.conclusion } : null;
  }

  for (let attempt = trigger.run_attempt; attempt <= delays.length; attempt++) {
    const plan = await inspect(attempt);
    if (!plan) return;
    console.log(`Run ${trigger.id}, attempt ${attempt}: ${plan.reason}. Checking again in ${plan.delaySeconds} seconds.`);
    await wait(plan.delaySeconds * 1000);
    const fresh = await inspect(attempt);
    if (
      fresh?.jobId !== plan.jobId ||
      fresh.jobIds?.join(',') !== plan.jobIds?.join(',') ||
      fresh.reason !== plan.reason ||
      fresh.identity !== plan.identity ||
      fresh.conclusion !== plan.conclusion
    )
      return;
    // The job endpoint also reruns dependents. Never repeat a POST on an ambiguous response.
    if (plan.jobIds) await retryFailed(trigger.id);
    else await retry(plan.jobId);
    if (attempt === delays.length) return;
    // Do not depend on a second workflow_run delivery for an action triggered by GITHUB_TOKEN.
    for (let polls = 0; polls < 180; polls++) {
      await wait(30000);
      const next = await get(url);
      if (next.run_attempt === attempt && polls < 3) continue;
      if (next.run_attempt !== attempt + 1) return;
      if (next.status === 'completed') break;
    }
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const api = (path, method = 'GET') =>
    execFileSync('gh', ['api', '--method', method, `repos/${repo}/${path}`], {
      encoding: 'utf8',
      stdio: 'pipe',
      maxBuffer: 8 * 1024 * 1024,
      timeout: 30000,
    });
  const { workflow_run: trigger } = JSON.parse(readFileSync(process.env.GITHUB_EVENT_PATH, 'utf8'));
  try {
    await recover(trigger, {
      get: (path) => (path.endsWith('/logs') ? api(path) : JSON.parse(api(path))),
      retry: (job) => api(`actions/jobs/${job}/rerun`, 'POST'),
      retryFailed: (run) => api(`actions/runs/${run}/rerun-failed-jobs`, 'POST'),
    });
  } catch {
    // API failures can include untrusted job output. Keep the original CI result and do not echo it.
    console.error('Could not confirm workflow recovery. Check the original run before retrying.');
    process.exitCode = 1;
  }
}
