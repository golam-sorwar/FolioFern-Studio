import { spawn, spawnSync } from 'node:child_process';
import { deepStrictEqual, match, doesNotMatch, ok, strictEqual } from 'node:assert';
import { mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, beforeEach, test } from 'node:test';
import { fileURLToPath } from 'node:url';

const script = fileURLToPath(new URL('ci-report.mjs', import.meta.url));
const windows = process.platform === 'win32';
const base = mkdtempSync(join(tmpdir(), 'ci-report-'));
// Only a command called cargo is read, so Node gets that name here and plays its part.
const cargo = join(base, windows ? 'cargo.exe' : 'cargo');
symlinkSync(process.execPath, cargo);
after(() => rmSync(base, { recursive: true, force: true }));

let folder;
let env;
beforeEach(() => {
  folder = mkdtempSync(join(base, 'job-'));
  env = { ...process.env, RUNNER_TEMP: folder };
  delete env.FORCE_COLOR;
  delete env.NO_COLOR;
  for (const name of ['GITHUB_STEP_SUMMARY', 'GITHUB_ACTIONS', 'CACHE_EXACT', 'CACHE_FOUND', 'CACHE_PREVIOUS']) delete env[name];
});

const report = (args, more = {}) => spawnSync(process.execPath, [script, ...args], { env: { ...env, ...more }, maxBuffer: 64e6 });
const run = (code, { program = cargo, label = 'step', rest = [] } = {}) =>
  report(['run', label, '--', program, '-e', code, '--', ...rest]);
const data = () => join(folder, 'ci-report.jsonl');
const records = () =>
  readFileSync(data(), 'utf8')
    .trim()
    .split('\n')
    .map((line) => JSON.parse(line));
const say = (text) => `process.stderr.write(${JSON.stringify(text)});`;
const summary = (more) => {
  const { status, stdout, stderr } = report(['summary'], more);
  strictEqual(status, 0);
  return { text: stdout.toString(), warning: stderr.toString() };
};

test('the exit code of the command is kept', () => {
  for (const program of [cargo, process.execPath])
    for (const code of [0, 1, 101]) strictEqual(run(`process.exit(${code})`, { program }).status, code);
  deepStrictEqual(
    records().map((record) => record.exit),
    [0, 1, 101, 0, 1, 101],
  );
});

test('a command ended by a signal ends the wrapper by the same signal', { skip: windows }, () => {
  for (const signal of ['SIGTERM', 'SIGKILL', 'SIGABRT']) {
    const { status, signal: got } = run(`process.kill(process.pid, '${signal}'); setInterval(() => {}, 1000);`);
    strictEqual(status, null);
    strictEqual(got, signal);
    strictEqual(records().at(-1).signal, signal);
  }
});

test('a signal sent to the wrapper reaches the command, which decides', { skip: windows }, async () => {
  const code = "process.on('SIGTERM', () => process.exit(7)); setInterval(() => {}, 1000); console.log('ready');";
  const child = spawn(process.execPath, [script, 'run', 'step', '--', cargo, '-e', code], { env });
  child.stdout.once('data', () => child.kill('SIGTERM'));
  strictEqual(await new Promise((resolve) => child.on('close', resolve)), 7);
});

test('a command that does not exist gives the code a shell gives', () => {
  const { status, stderr } = report(['run', 'step', '--', join(folder, 'nothing-here')]);
  strictEqual(status, 127);
  match(stderr.toString(), /could not be started/);
});

test('output and arguments pass through unchanged', () => {
  const bytes = 'Buffer.from([0, 255, 27, 91, 51, 49, 109, 13, 10, 195])';
  const rest = ['a b', '$HOME', '`x`', '"', "'", '*', ''];
  for (const program of [cargo, process.execPath]) {
    const { stdout, stderr } = run(
      `process.stderr.write(${bytes}); process.stdout.write(JSON.stringify(process.argv.slice(1)));`,
      { program, rest },
    );
    deepStrictEqual([...stderr], [0, 255, 27, 91, 51, 49, 109, 13, 10, 195]);
    deepStrictEqual(JSON.parse(stdout), rest);
  }
});

test('long output arrives whole, and a line without an end does not hide the next one', () => {
  const { status, stderr } = run(`process.stderr.write('x'.repeat(20e6) + '\\n   Compiling a v1.0.0\\n');`);
  strictEqual(status, 0);
  strictEqual(stderr.length, 20e6 + 23);
  strictEqual(records()[0].cargo.outside, 1);
});

test('packages are counted once, with colours and Windows line ends', () => {
  const lines = [
    '\x1b[1m\x1b[32m   Compiling\x1b[0m serde v1.0.2',
    '    Checking serde v1.0.2',
    '   Compiling serde v2.0.0',
    '   Compiling patched v0.1.0 (https://example.com/patched?rev=1#abcdef01)',
    '   Compiling ff-core v1.0.0 (D:\\a\\QuireHut\\QuireHut\\crates\\core)',
    '\x1b[1m\x1b[32m    Checking\x1b[0m ff-pdf v1.0.0 (/home/runner/a folder/crates/pdf)',
    'warning: Compiling nothing v1.0.0',
    'Checking formatting...',
    '\x1b[1m\x1b[32m    Finished\x1b[0m `test` profile [unoptimized] target(s) in 5m 04s',
    '   Compiling shown-by-a-test v1.0.0',
    '    Finished `dev` profile [unoptimized] target(s) in 0.10s',
  ];
  for (const end of ['\n', '\r\n']) {
    run(say(lines.join(end) + end));
    deepStrictEqual(records().at(-1).cargo, { outside: 3, own: 2, compileSeconds: 304 });
  }
});

test('a line that arrives in pieces is read whole', () => {
  run(`${say('   Compi')} setTimeout(() => { ${say('ling a v1.0.0\n    Finished `dev` profile target(s) in 1.50s\n')} }, 200);`);
  deepStrictEqual(records()[0].cargo, { outside: 1, own: 0, compileSeconds: 1.5 });
});

test('only Cargo is read', () => {
  run(say('   Compiling a v1.0.0\n'), { program: process.execPath });
  strictEqual(records()[0].cargo, null);
});

test('a program left behind does not hold up the step', { skip: windows }, () => {
  const left = `require('node:child_process').spawn(process.execPath, ['-e', 'setTimeout(() => {}, 30000)'],
    { stdio: ['ignore', 'ignore', 'inherit'], detached: true }).unref(); process.exit(3);`;
  const start = Date.now();
  const child = spawnSync(process.execPath, [script, 'run', 'step', '--', cargo, '-e', left], { env, stdio: 'ignore' });
  strictEqual(child.status, 3);
  ok(Date.now() - start < 20_000);
});

test('a file that cannot be written does not change the result', () => {
  env.RUNNER_TEMP = join(folder, 'missing');
  const { status, stderr } = run('process.exit(5)');
  strictEqual(status, 5);
  match(stderr.toString(), /was not kept/);
});

test('the summary shows the steps and is added to the file of the job', () => {
  run(say('   Compiling a v1.0.0\n   Compiling b v1.0.0 (/b)\n    Finished `dev` profile target(s) in 1m 05s\n'));
  run(`${say('   Compiling a v1.0.0\n')} process.exit(101);`, { label: 'broken' });
  const file = join(folder, 'summary.md');
  writeFileSync(file, 'before\n');
  strictEqual(summary({ GITHUB_STEP_SUMMARY: file, CACHE_EXACT: 'false' }).text, '');
  const text = readFileSync(file, 'utf8');
  match(text, /^before\n/);
  match(text, /Rust cache: not exact: 2 outside libraries were compiled here, added up over the steps\./);
  match(text, /\| step \| \d+\.\ds \| 1m 05s \| 1 \| 1 \| passed \|/);
  match(text, /\| broken \| \d+\.\ds \| not finished \| 1 \| 0 \| failed \(101\) \|/);
});

test('the cache is called cold only when that is known', () => {
  run('');
  for (const [more, state] of [
    [{}, 'unknown'],
    [{ CACHE_EXACT: 'true' }, 'exact'],
    [{ CACHE_EXACT: 'false' }, 'not exact'],
    [{ CACHE_EXACT: 'false', CACHE_FOUND: 'true' }, 'not exact'],
    [{ CACHE_EXACT: 'false', CACHE_FOUND: 'true', CACHE_PREVIOUS: 'true' }, 'earlier layout, exact'],
    [{ CACHE_EXACT: 'false', CACHE_FOUND: 'false', CACHE_PREVIOUS: 'false' }, 'cold'],
    [{ CACHE_EXACT: 'false', CACHE_FOUND: 'false' }, 'cold'],
  ])
    ok(summary(more).text.includes(`Rust cache: ${state}: 0 outside libraries`));
});

test('a missing data file gives a warning and no failure', () => {
  const { text, warning } = summary();
  match(text, /No step was measured/);
  match(warning, /No measurements were found/);
});

test('damaged measurements are left out and the others are shown', () => {
  run('', { label: 'good' });
  const odd = ['{"label":"cut', 'null', '[]', '7', '{}', '{"seconds":"1"}', '{"seconds":-1}'];
  const partly = '{"seconds":1,"label":5,"exit":"0","cargo":{"outside":"|","own":-1,"compileSeconds":{}}}';
  writeFileSync(data(), `${readFileSync(data(), 'utf8')}${[...odd, partly].join('\n')}\n`);
  const { text, warning } = summary();
  match(text, /\| good \|/);
  match(text, /\| – \| 1\.0s \| – \| – \| – \| unknown \|/);
  match(warning, /7 damaged/);
});

test('a summary that cannot be written does not fail the job', () => {
  run('');
  match(summary({ GITHUB_STEP_SUMMARY: folder }).warning, /was not written/);
});

test('a hostile label stays inside its cell', () => {
  const label = 'a | b\n| c | <img src=x> `d` [e](http://f) $g$ \\| \u202e ${HOME} ::error::h';
  strictEqual(run('process.exit(4)', { label }).status, 4);
  const { text } = summary();
  const row = text.split('\n').find((line) => line.startsWith('| a '));
  strictEqual(row.split('|').length, 8);
  doesNotMatch(row, /[<>`[\]$\\\u202e]|::|:\/\//);
  strictEqual(run('', { label: '--' }).status, 0);
  strictEqual(run('', { label: '' }).status, 0);
  match(summary().text, /\| – \|/);
});

test('a wrong call is refused', () => {
  for (const args of [[], ['run'], ['run', 'step', process.execPath], ['run', 'step', '--']]) strictEqual(report(args).status, 2);
});

test('the pinned nextest executable reports the compile time of its Cargo subprocess', () => {
  const program = join(base, windows ? 'cargo-nextest.exe' : 'cargo-nextest');
  symlinkSync(process.execPath, program);
  strictEqual(run(say('    Finished `test` profile [unoptimized] target(s) in 0.25s\n'), { program }).status, 0);
  strictEqual(records()[0].cargo.compileSeconds, 0.25);
});

test('a fallback restore is distinguished from a cache miss', () => {
  run('');
  match(summary({ CACHE_EXACT: 'false', CACHE_FOUND: 'true' }).text, /previous build directory was restored/);
  doesNotMatch(summary({ CACHE_EXACT: 'false', CACHE_FOUND: 'false' }).text, /was restored/);
});
