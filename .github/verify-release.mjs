// Read-only acceptance check. Verify the bytes that users will receive independently of signing.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createHash, verify } from 'node:crypto';
import { createReadStream, mkdtempSync, openSync, closeSync, readFileSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';

const repo = 'golam-sorwar/QuireHut';
const root = 'https://github.com/' + repo + '/releases/';
const sum = (bytes) => createHash('sha256').update(bytes).digest('hex');
const read = (file) => readFileSync(file, 'utf8');
const api = (path) =>
  JSON.parse(execFileSync('gh', ['api', 'repos/' + repo + '/' + path], { encoding: 'utf8', maxBuffer: 8 << 20 }));
const targets = {
  'darwin-aarch64': 'macos-apple-silicon.app.tar.gz',
  'darwin-x86_64': 'macos-intel.app.tar.gz',
  'windows-x86_64': 'windows-x64-setup.exe',
  'linux-x86_64': 'linux-x64.AppImage',
  'linux-x86_64-deb': 'linux-x64.deb',
};
const packages = Object.values(targets).map((suffix) => 'QuireHut-' + suffix);
export const files = [
  ...packages,
  ...packages.map((name) => name + '.sig'),
  'QuireHut-linux-x64-setup.tar.gz',
  'QuireHut-macos-apple-silicon.dmg',
  'QuireHut-macos-intel.dmg',
  'QuireHut-media-source.tar',
  'latest.json',
  'SHA256SUMS.txt',
].sort();

export function loggedManifest(log) {
  const entries = log.split(/\r?\n/).flatMap((line) => {
    const row = line.match(/^\d{4}-\d\d-\d\dT[0-9:.]+Z ([a-f0-9]{64}  [A-Za-z0-9_.-]+)$/);
    return row ? [row[1]] : [];
  });
  assert.deepEqual(
    entries.map((row) => row.slice(66)),
    files.filter((name) => name !== 'SHA256SUMS.txt'),
    'Expected the complete frozen manifest in the draft job log',
  );
  return sum(entries.join('\n') + '\n');
}

export function checkSignature(keyText, sigText, digest, version) {
  const decode = (s) => Buffer.from(s, 'base64');
  const lines = (s) => decode(s).toString().trimEnd().split(/\r?\n/);
  const pub = decode(lines(keyText)[1]);
  const records = lines(sigText);
  assert.equal(records.length, 4);
  const [, encoded, comment, seal] = records;
  const sig = decode(encoded);
  assert.equal(pub.length, 42);
  assert.equal(sig.length, 74);
  assert.equal(sig.subarray(0, 2).toString(), 'ED');
  assert(pub.subarray(2, 10).equals(sig.subarray(2, 10)), 'Unexpected signer');
  assert(comment.startsWith('trusted comment: ') && comment.split('\t').includes('version:' + version), 'Wrong signed version');
  const key = {
    key: Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), pub.subarray(10)]),
    type: 'spki',
    format: 'der',
  };
  const signature = sig.subarray(10);
  assert(verify(null, digest, key, signature), 'Bad updater signature');
  const signed = Buffer.concat([signature, Buffer.from(comment.slice('trusted comment: '.length))]);
  assert(verify(null, signed, key, decode(seal)), 'Bad signed comment');
}

export function checkAssets(release, version, sha, published, notes) {
  assert.equal(release.draft, !published);
  assert.equal(release.prerelease, false);
  assert.equal(release.target_commitish, sha);
  assert.equal(release.tag_name, 'v' + version);
  assert.equal(release.name, 'QuireHut ' + version);
  assert.equal(release.body.replaceAll('\r\n', '\n').trim(), notes.trim(), 'Release notes differ');
  assert.deepEqual(release.assets.map((a) => a.name).sort(), files);
  for (const asset of release.assets) {
    assert.equal(asset.state, 'uploaded');
    assert(Number.isSafeInteger(asset.id) && asset.id > 0 && asset.size > 0 && asset.size < 2 ** 31);
    assert.match(asset.digest, /^sha256:[0-9a-f]{64}$/);
    if (asset.name.endsWith('.sig') || !asset.name.startsWith('QuireHut-')) assert(asset.size < 1024 * 1024);
    if (published) assert.equal(asset.browser_download_url, root + 'download/v' + version + '/' + asset.name);
  }
  return Object.fromEntries(release.assets.map((a) => [a.name, a]));
}

export function checkJobs(jobs, attempt) {
  const required = [
    'plan',
    'media',
    'build (ubuntu-24.04, linux-x64)',
    'build (macos-15, macos-apple-silicon)',
    'build-intel (macos-15-intel, macos-intel)',
    'build-windows (windows-2022, windows-x64)',
    'draft',
  ];
  for (const name of required) {
    const matches = jobs.filter((j) => j.name === name);
    assert.equal(matches.length, 1, 'Missing or duplicate ' + name);
    const [job] = matches;
    assert.equal(job.conclusion, 'success', name);
    assert.equal(job.run_attempt, attempt, 'Mixed attempts for ' + name);
    if (name.startsWith('build')) {
      for (const step of [
        'Install it and try it',
        'Sign the Tauri updater package',
        ...(name.includes('ubuntu') ? ['Test the Linux setup wizard'] : []),
      ]) {
        assert(
          job.steps.some((s) => s.name === step && s.conclusion === 'success'),
          'Unverified step ' + step,
        );
      }
    }
  }
}

async function download(asset, path, url) {
  const fd = openSync(path, 'wx', 0o600);
  try {
    const args = url
      ? ['--proto', '=https', '--proto-redir', '=https', '--retry', '3', '--max-time', '900', '-fsSL', url]
      : ['api', '-H', 'Accept: application/octet-stream', 'repos/' + repo + '/releases/assets/' + asset.id];
    await new Promise((resolve, reject) => {
      const proc = spawn(url ? 'curl' : 'gh', args, { stdio: ['ignore', fd, 'inherit'] });
      proc.on('error', reject);
      proc.on('close', (code) => (code === 0 ? resolve() : reject(new Error('Download failed for ' + asset.name))));
    });
  } finally {
    closeSync(fd);
  }
  assert.equal(statSync(path).size, asset.size, asset.name);
  const sha = createHash('sha256');
  const hash = packages.includes(asset.name) && createHash('blake2b512');
  for await (const chunk of createReadStream(path)) {
    sha.update(chunk);
    if (hash) hash.update(chunk);
  }
  assert.equal('sha256:' + sha.digest('hex'), asset.digest, 'Checksum mismatch for ' + asset.name);
  return hash && hash.digest();
}

export async function inspect({ run, sha, version, public: published = false, manifest }) {
  assert.match(sha, /^[0-9a-f]{40}$/);
  assert.match(version, /^\d+\.\d+\.\d+$/);
  assert.equal(JSON.parse(read('apps/desktop/package.json')).version, version);
  const notes = read('docs/release-notes.md');
  if (!published) {
    assert.match(run, /^[1-9]\d*$/);
    assert.equal(api('commits/main').sha, sha);
    assert(!api('git/matching-refs/tags/v' + version).some((ref) => ref.ref === 'refs/tags/v' + version));
  }
  let recorded;
  const attempt = run && api('actions/runs/' + run);
  if (attempt) {
    assert.equal(attempt.repository.full_name, repo);
    assert.equal(attempt.path, '.github/workflows/release.yml');
    assert.equal(attempt.head_sha, sha);
    assert.equal(attempt.head_branch, 'main');
    assert.equal(attempt.event, 'workflow_dispatch');
    assert.equal(attempt.conclusion, 'success');
    const jobs = api('actions/runs/' + run + '/attempts/' + attempt.run_attempt + '/jobs?per_page=100');
    assert(jobs.total_count <= 100);
    checkJobs(jobs.jobs, attempt.run_attempt);
    const draft = jobs.jobs.find((job) => job.name === 'draft');
    assert.equal(draft.head_sha, sha);
    assert.equal(String(draft.run_id), run);
    const log = execFileSync('gh', ['api', 'repos/' + repo + '/actions/jobs/' + draft.id + '/logs'], {
      encoding: 'utf8',
      maxBuffer: 8 << 20,
      stdio: ['ignore', 'pipe', 'inherit'],
    });
    recorded = loggedManifest(log);
    if (!published) {
      const all = api('actions/runs/' + run + '/artifacts?per_page=100');
      assert(all.total_count <= 100);
      const artifacts = all.artifacts.filter((a) => a.name.startsWith('installer-'));
      assert.deepEqual(
        artifacts.map((a) => a.name).sort(),
        ['linux-x64', 'macos-apple-silicon', 'macos-intel', 'media-source', 'windows-x64'].map((name) => 'installer-' + name),
      );
      assert(artifacts.every((a) => !a.expired && a.size_in_bytes > 0 && a.workflow_run.head_sha === sha));
    }
  }
  const matching = api('releases?per_page=100').filter((r) => r.tag_name === 'v' + version);
  assert.equal(matching.length, 1, 'Expected a unique release');
  const [release] = matching;
  if (published) {
    assert.equal(api('commits/v' + version).sha, sha);
    assert.equal(api('releases/latest').id, release.id);
  }
  const assets = checkAssets(release, version, sha, published, notes);
  if (recorded) assert.equal(assets['SHA256SUMS.txt'].digest, 'sha256:' + recorded, 'Draft job and release manifest differ');
  const dir = mkdtempSync(join(tmpdir(), 'verified-release-'));
  const config = JSON.parse(read('apps/desktop/src-tauri/tauri.conf.json')).plugins.updater;
  assert.equal(config.requireSignedVersion, true);
  assert.deepEqual(config.endpoints, [root + 'latest/download/latest.json']);
  try {
    const hashes = {};
    const queue = [...files];
    const transfer = async () => {
      while (queue.length) {
        const name = queue.shift();
        hashes[name] = await download(assets[name], join(dir, name), published && assets[name].browser_download_url);
        console.error('Verified ' + name);
      }
    };
    const results = await Promise.allSettled([transfer(), transfer(), transfer()]);
    for (const result of results) if (result.status === 'rejected') throw result.reason;
    const checks = files
      .filter((name) => name !== 'SHA256SUMS.txt')
      .map((name) => assets[name].digest.slice(7) + '  ' + name + '\n')
      .join('');
    assert.equal(read(join(dir, 'SHA256SUMS.txt')), checks);
    if (manifest) assert.equal(sum(checks), manifest, 'The manifest changed');
    const feed = read(join(dir, 'latest.json'));
    const parsed = JSON.parse(feed);
    assert.equal(parsed.version, version);
    assert.deepEqual(Object.keys(parsed.platforms).sort(), Object.keys(targets).sort());
    for (const [platform, suffix] of Object.entries(targets)) {
      const name = 'QuireHut-' + suffix;
      const signature = read(join(dir, name + '.sig')).trim();
      assert.deepEqual(parsed.platforms[platform], { url: root + 'download/v' + version + '/' + name, signature });
      checkSignature(config.pubkey, signature, hashes[name], version);
    }
    execFileSync(process.execPath, ['scripts/updates.mjs', dir]);
    assert.equal(read(join(dir, 'latest.json')), feed, 'Generated update feed differs');
    if (published) await download(assets['latest.json'], join(dir, 'latest-alias.json'), config.endpoints[0]);
    else assert.equal(api('commits/main').sha, sha);
    const current = api('releases/' + release.id);
    const latest = checkAssets(current, version, sha, published, notes);
    for (const name of files) {
      assert.equal(latest[name].id, assets[name].id);
      assert.equal(latest[name].digest, assets[name].digest);
    }
    return {
      promote_run_id: run,
      promote_run_attempt: String(attempt?.run_attempt ?? ''),
      promote_sha: sha,
      promote_draft_id: String(release.id),
      promote_manifest_sha256: sum(checks),
    };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { values } = parseArgs({
    options: {
      run: { type: 'string' },
      sha: { type: 'string' },
      version: { type: 'string' },
      public: { type: 'boolean' },
      manifest: { type: 'string' },
    },
  });
  console.log(JSON.stringify(await inspect(values)));
}
