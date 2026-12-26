import { deepStrictEqual, match, ok, strictEqual } from 'node:assert';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { readWorkspace } from './ci-packages.mjs';

const workflow = readFileSync('.github/workflows/ci.yml', 'utf8');
test('the cache includes the ff dependency and excludes every workspace package', () => {
  const block = workflow.match(/cache-directories: \|\n((?: +!?target\/.*\n)+)/)[1];
  const [include, ...exclude] = block.trim().split(/\s+/);
  strictEqual(include, 'target/debug/build/*');
  const excluded = (name) =>
    exclude.some((pattern) => {
      ok(pattern.startsWith('!target/debug/build/'));
      const suffix = pattern.slice('!target/debug/build/'.length);
      return suffix.endsWith('*') ? name.startsWith(suffix.slice(0, -1)) : name === suffix;
    });
  strictEqual(excluded('ff'), false);
  for (const { name } of readWorkspace(process.cwd())) ok(excluded(name), name);
});

test('the earlier main cache can supply dependencies without restoring workspace outputs into a build', (t) => {
  const cwd = mkdtempSync(join(tmpdir(), 'earlier-cache-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const env = { ...process.env, RUNNER_TEMP: cwd, GITHUB_OUTPUT: join(cwd, 'output') };
  const step = workflow.split('        id: found\n        run: |\n')[1].split('\n      - ')[0];
  const probe = () => execFileSync('bash', ['-euc', step], { cwd, env });
  probe();
  const root = join(cwd, 'target/debug/build');
  const packages = readWorkspace(process.cwd()).map((p) => p.name);
  for (const name of ['ff', 'image', ...packages]) mkdirSync(join(root, name), { recursive: true });
  probe();
  strictEqual(readFileSync(env.GITHUB_OUTPUT, 'utf8'), 'libraries=false\nlibraries=true\n');
  for (const name of packages) ok(!existsSync(join(root, name)), name);
  for (const name of ['ff', 'image']) ok(existsSync(join(root, name)), name);
  const earlier = workflow.split('      - &earlier')[1].split('      - &found')[0];
  match(earlier, /steps.primary.outputs.found != 'true'/);
  match(earlier, /shared-key: \*previous-key\s+cache-bin: false\s+cache-targets: true\s+save-if: false/);
  const key = workflow.match(/shared-key: &previous-key (.+)/)[1];
  strictEqual(key, "ci-${{ github.job }}-${{ matrix.os }}-${{ matrix.os == 'ubuntu-24.04' && 'heif' || 'base' }}");
  const policy = workflow.split('      - &local-cache')[1].split('      - &primary')[0];
  match(policy, /head.repo.full_name == github.repository/);
  match(policy, /user.login == github.repository_owner && github.actor == github.repository_owner/);
  match(policy, /github.ref == format\('refs\/pull\/\{0\}\/merge'/);
  match(policy, /lookup-only: true\s+save-if: false/);
  match(policy, /github.job == 'test' && steps.pr-cache.outputs.allowed == 'true' &&\s+steps.previous.outputs.cache-hit == 'false'/);
});

test('every test target is covered by the unit, integration or documentation command', () => {
  const result = execFileSync('rustup', [
    'run',
    'stable',
    'cargo',
    'metadata',
    '--no-deps',
    '--offline',
    '--locked',
    '--format-version',
    '1',
  ]);
  const targets = JSON.parse(result).packages.flatMap((p) => p.targets);
  const kinds = new Set(targets.filter((t) => t.test).flatMap((t) => t.kind));
  deepStrictEqual([...kinds].sort(), ['bin', 'lib', 'test']);
  ok(targets.some((t) => t.doctest));
  match(workflow, /"\$NEXTEST_BIN" nextest run .*\n[^\n]*--no-fail-fast/);
  match(workflow, /cargo test .* --doc --no-fail-fast/);
  ok(!workflow.includes('schedule:'));
  ok(!/^  push:/m.test(workflow));
  match(workflow, /save-if: >-\s+.*workflow_dispatch.*refs\/heads\/main/);
});

test('each PR route requires all its jobs and production can never use a narrow route', () => {
  const gate = workflow.slice(workflow.indexOf('jq -e --arg event')).split('\n      - name:')[0];
  const passed = (needs, event = 'pull_request') => {
    const command = spawnSync('bash', ['-euc', gate], {
      env: { ...process.env, CHECKS: JSON.stringify(needs), EVENT: event },
      encoding: 'utf8',
    });
    strictEqual(command.stderr, '');
    return command.status === 0;
  };
  for (const [route, app, site, required] of [
    ['full', false, true, ['website']],
    ['full', true, true, ['website', 'preflight', 'lint', 'test']],
    ['full', true, false, ['preflight', 'lint', 'test']],
    ['frontend', true, false, ['preflight', 'frontend', 'test']],
    ['frontend-tests', true, false, ['preflight', 'frontend']],
    ['mac', true, false, ['preflight', 'test']],
  ]) {
    const outputs = { app: String(app), site: String(site), route, packages: route === 'full' && app ? 'all' : 'none' };
    const needs = { scope: { result: 'success', outputs } };
    for (const job of ['website', 'preflight', 'lint', 'test', 'frontend'])
      needs[job] = { result: required.includes(job) ? 'success' : 'skipped' };
    ok(passed(needs), route);
    strictEqual(passed(needs, 'workflow_dispatch'), app && site && route === 'full');
    for (const job of ['scope', ...required]) {
      for (const result of ['failure', 'cancelled', 'skipped']) ok(!passed({ ...needs, [job]: { ...needs[job], result } }));
    }
    outputs.packages = 'ff-cli';
    ok(!passed(needs, 'workflow_dispatch'));
  }
});

test('only a manual dispatch can request publication and promotion has no build or upload steps', () => {
  for (const name of ['prepare-release', 'release', 'owner-merge']) {
    const source = readFileSync('.github/workflows/' + name + '.yml', 'utf8');
    const events = source.split('\non:\n')[1].split('\npermissions:')[0];
    deepStrictEqual(
      [...events.matchAll(/^  (\w+):/gm)].map((m) => m[1]),
      ['workflow_dispatch'],
    );
  }
  const release = readFileSync('.github/workflows/release.yml', 'utf8');
  const promotion = release.split('\n  publish:\n')[1];
  match(promotion, /scripts\/publish.sh all/);
  ok(!/package\.mjs|signer sign|release upload|upload-artifact|release create/.test(promotion));
  ok(!release.includes('--clobber'));
  ok(release.includes('Make the draft after checking main again'));
  ok(readFileSync('.github/ci-recover.mjs', 'utf8').includes('Make the draft after checking main again'));
});

test('the thread count stays numeric even with coloured command output', () => {
  const assignment = workflow.match(/^ +threads=.+$/m)[0];
  const count = execFileSync('bash', ['-ec', assignment + '\nprintf %s "$threads"'], {
    env: { ...process.env, FORCE_COLOR: '1' },
    encoding: 'utf8',
    stdio: 'pipe',
  });
  match(count, /^[1-4]$/);
});

test('Windows uses the existing OpenSSL only when it supports the test commands', () => {
  const block = workflow.match(/          checkers=\([\s\S]*?retry choco install -y "\$\{checkers\[@\]\}"/)?.[0];
  ok(block);
  const tools = 'ca crl ocsp pkcs12 req ts x509';
  for (const [command, install] of [
    ['echo OpenSSL 3.2.0 ' + tools, false],
    ['echo OpenSSL 4.1.1 ' + tools, false],
    ['echo OpenSSL 4.1.1 ' + tools.replace('ts', ''), true],
    ['echo OpenSSL 3.2.0 ocsp', true],
    ['echo LibreSSL ' + tools, true],
    ['return 1', true],
  ]) {
    const script = 'openssl() { ' + command + '; }\nretry() { printf "%s " "$@"; }\n' + block;
    const result = execFileSync('bash', ['-euc', script], { encoding: 'utf8' });
    match(result, /nasm qpdf poppler tesseract/);
    strictEqual(result.includes(' openssl '), install);
  }
});

test('a missing or damaged runner archive is fetched again and a bad replacement is never extracted', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'runner-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, 'cargo-nextest'), 'synthetic runner');
  const archive = execFileSync('tar', ['-czf', '-', 'cargo-nextest'], { cwd: dir });
  const hash = createHash('sha256').update(archive).digest('hex');
  const block = workflow.split('          version="$NEXTEST_VERSION"')[1].split('      - name:')[0];
  const script = 'curl() { cp response nextest.tar.gz; touch fetched; }\nversion=fixture\n' +
    block.replace(/(Linux\) target=\S+ sum=)[0-9a-f]{64}/, (_, prefix) => prefix + hash);
  for (const [cache, replacement, pass] of [
    [undefined, archive, true],
    ['broken', archive, true],
    [archive, 'unused', true],
    ['broken', 'broken', false],
  ]) {
    const cwd = mkdtempSync(join(dir, 'run-'));
    if (cache) writeFileSync(join(cwd, 'nextest.tar.gz'), cache);
    writeFileSync(join(cwd, 'response'), replacement);
    const result = spawnSync('bash', ['-euc', script], {
      cwd,
      env: { ...process.env, RUNNER_TEMP: cwd, RUNNER_OS: 'Linux', GITHUB_ENV: join(cwd, 'env') },
    });
    strictEqual(result.status === 0, pass, result.stderr.toString());
    strictEqual(existsSync(join(cwd, 'fetched')), cache !== archive);
    strictEqual(existsSync(join(cwd, 'nextest', 'cargo-nextest')), pass);
  }
});
