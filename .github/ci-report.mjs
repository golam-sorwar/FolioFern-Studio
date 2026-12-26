// Times the steps of a job and says how much each one had to compile.
//   node .github/ci-report.mjs run <label> -- <command...>
//   node .github/ci-report.mjs summary
// The command alone decides the result. Whatever goes wrong while measuring is only a warning.
import { spawn } from 'node:child_process';
import { appendFileSync, readFileSync } from 'node:fs';
import { constants, tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { StringDecoder } from 'node:string_decoder';
import { stripVTControlCharacters } from 'node:util';

const file = join(process.env.RUNNER_TEMP || tmpdir(), 'ci-report.jsonl');
/** Status lines are short. The start of a longer line is all that is kept of it. */
const LONGEST_LINE = 4096;
/** Far more than a build has. It only keeps strange output from filling the memory. */
const MOST_PACKAGES = 20_000;
/** How long a program that was left behind may hold the output open after the command has ended. */
const QUIET_MS = 5000;

const warn = (text) =>
  console.error(`${process.env.GITHUB_ACTIONS === 'true' ? '::warning::' : 'Warning: '}${text.replace(/\s+/g, ' ')}`);

/** Reads what Cargo says while it builds. It names a package once, however many parts of it are compiled. */
function cargoReader() {
  const decoder = new StringDecoder('utf8');
  const seen = new Set();
  const found = { outside: 0, own: 0, compileSeconds: null };
  let rest = '';
  let finished = false;

  function look(raw) {
    const line = stripVTControlCharacters(raw);
    const done = /^\s*Finished .* in (?:(\d+)m )?(\d+(?:\.\d+)?)s\s*$/.exec(line);
    if (done) {
      finished = true;
      found.compileSeconds = Number(done[1] ?? 0) * 60 + Number(done[2]);
      return;
    }
    const built = /^\s*(?:Compiling|Checking) (\S+ v\d\S*)(?: \((.+)\))?\s*$/.exec(line);
    if (!built) return;
    const [, name, source] = built;
    const key = `${name} ${source ?? ''}`;
    if (seen.has(key) || seen.size >= MOST_PACKAGES) return;
    seen.add(key);
    // Cargo adds the folder of a package on this machine. A library from Git has an address there instead.
    if (source && !/^[a-z][a-z+]+:\/\//i.test(source)) found.own += 1;
    else found.outside += 1;
  }

  return {
    found,
    take(chunk) {
      // What follows is the output of the tests, which may show a build of its own.
      if (finished) return;
      const lines = (rest + decoder.write(chunk)).split(/[\r\n]/);
      rest = lines.pop().slice(0, LONGEST_LINE);
      for (const line of lines) {
        look(line);
        if (finished) return;
      }
    },
  };
}

function run(label, command, args) {
  // Only Cargo is read. Any other command keeps the output it was given, untouched.
  const reader = /^cargo(?:-nextest)?(\.exe)?$/i.test(basename(command)) ? cargoReader() : null;
  const start = performance.now();
  let measured = reader !== null;
  let ended = false;

  function finish(exit, signal) {
    if (ended) return;
    ended = true;
    try {
      const record = {
        label: label.slice(0, 200),
        seconds: Math.round(performance.now() - start) / 1000,
        exit,
        signal,
        cargo: measured ? reader.found : null,
      };
      appendFileSync(file, `${JSON.stringify(record)}\n`);
    } catch (error) {
      warn(`The time of this step was not kept: ${error.message}`);
    }
    if (!signal) {
      process.exitCode = exit;
      return;
    }
    // Used where a signal cannot end this process, as on Windows.
    process.exitCode = 128 + (constants.signals[signal] ?? 0);
    for (const name of passedOn) process.removeAllListeners(name);
    // This one would open a debugger here instead of ending the process.
    if (signal === 'SIGUSR1') return;
    const end = () => {
      try {
        process.kill(process.pid, signal);
      } catch {
        // The exit code above says the same.
      }
    };
    if (process.stderr.writable) process.stderr.write('', end);
    else end();
  }

  function notStarted(error) {
    if (ended) return;
    console.error(`${command} could not be started: ${error.message}`);
    // The codes a shell gives for a command that is missing or cannot be run.
    finish(error.code === 'ENOENT' ? 127 : 126, null);
  }

  let child;
  // Someone who stops this process means the command. On Windows the console tells the command itself.
  const passedOn = ['SIGINT', 'SIGTERM', 'SIGHUP'];
  for (const name of passedOn)
    process.on(name, () => {
      if (process.platform !== 'win32') child?.kill(name);
    });

  try {
    child = spawn(command, args, { stdio: ['inherit', 'inherit', reader ? 'pipe' : 'inherit'] });
  } catch (error) {
    notStarted(error);
    return;
  }
  child.on('error', (error) => {
    // An error can also mean that a signal was not delivered. Then the command still runs and still decides.
    if (child.pid === undefined) notStarted(error);
    else warn(error.message);
  });
  child.on('close', finish);
  if (!reader) return;

  let readable = true;
  process.stderr.on('error', () => {
    // Nobody reads the output any more. Keep taking it, or the command would wait for ever.
    readable = false;
    child.stderr.resume();
  });
  process.stderr.on('drain', () => child.stderr.resume());
  child.stderr.on('data', (chunk) => {
    if (readable && !process.stderr.write(chunk)) child.stderr.pause();
    if (!measured) return;
    try {
      reader.take(chunk);
    } catch (error) {
      measured = false;
      warn(`The output of this step was not measured: ${error.message}`);
    }
  });
  child.on('exit', (exit, signal) => {
    const giveUp = () => {
      child.stderr.destroy();
      finish(exit, signal);
    };
    let timer = setTimeout(giveUp, QUIET_MS);
    child.stderr.on('data', () => {
      clearTimeout(timer);
      timer = setTimeout(giveUp, QUIET_MS);
    });
    child.on('close', () => clearTimeout(timer));
  });
}

const isAmount = (value) => typeof value === 'number' && Number.isFinite(value) && value >= 0;
const isCount = (value) => isAmount(value) && Number.isInteger(value);
const isObject = (value) => typeof value === 'object' && value !== null;

function duration(seconds) {
  if (!isAmount(seconds)) return '–';
  if (seconds < 60) return `${seconds.toFixed(1)}s`;
  const whole = Math.round(seconds);
  return `${Math.floor(whole / 60)}m ${String(whole % 60).padStart(2, '0')}s`;
}

/** Written as numbers, no character can end a cell or start a link, a tag or a formula. */
const cell = (text) =>
  text
    .replace(/\p{C}+/gu, ' ')
    .replace(/[^\p{L}\p{N} .,()+/–-]/gu, (character) => `&#${character.codePointAt(0)};`)
    .trim() || '–';

function result({ exit, signal }) {
  if (typeof signal === 'string') return `stopped by ${signal}`;
  if (!Number.isInteger(exit)) return 'unknown';
  return exit === 0 ? 'passed' : `failed (${exit})`;
}

function row(record) {
  const cargo = isObject(record.cargo) ? record.cargo : {};
  const count = (value) => (isCount(value) ? String(value) : '–');
  const unfinished = cargo.compileSeconds === null && (cargo.outside > 0 || cargo.own > 0);
  return [
    typeof record.label === 'string' ? record.label : '',
    duration(record.seconds),
    unfinished ? 'not finished' : duration(cargo.compileSeconds),
    count(cargo.outside),
    count(cargo.own),
    result(record),
  ].map(cell);
}

function cacheLine(records) {
  const counts = records.map((record) => record.cargo?.outside).filter(isCount);
  const compiled = counts.length
    ? `${counts.reduce((sum, count) => sum + count, 0)} outside libraries were compiled here${counts.length > 1 ? ', added up over the steps' : ''}`
    : 'no compiling was measured here';
  const { CACHE_EXACT, CACHE_FOUND, CACHE_PREVIOUS } = process.env;
  let state = 'unknown';
  if (CACHE_EXACT === 'true') state = 'exact';
  else if (CACHE_FOUND === 'true' && CACHE_PREVIOUS === 'true') state = 'earlier layout, exact';
  else if (CACHE_FOUND === 'false') state = 'cold';
  // The cache step gives this answer for an older copy and for none at all, so no more can be said.
  else if (CACHE_EXACT === 'false') state = 'not exact';
  const restored = CACHE_FOUND === 'true' && CACHE_EXACT !== 'true' ? ' A previous build directory was restored.' : '';
  return `Rust cache: ${state}: ${compiled}.${restored}`;
}

function summary() {
  const records = [];
  let unreadable = 0;
  let missing = '';
  try {
    for (const line of readFileSync(file, 'utf8').split('\n').filter(Boolean)) {
      try {
        const record = JSON.parse(line);
        if (isObject(record) && isAmount(record.seconds)) records.push(record);
        else unreadable += 1;
      } catch {
        unreadable += 1;
      }
    }
  } catch (error) {
    missing = error.message;
  }

  const lines = ['### Build times', '', cacheLine(records), ''];
  if (records.length) {
    lines.push(
      '| Step | Time | Compile time | Outside libraries compiled | Own packages compiled | Result |',
      '| --- | ---: | ---: | ---: | ---: | --- |',
      ...records.map((record) => `| ${row(record).join(' | ')} |`),
      '',
      'Compiled includes checked. A package counts once in each step, however many parts of it were compiled.',
    );
  } else lines.push('No step was measured.');
  if (unreadable) lines.push('', `${unreadable} damaged measurements were left out.`);
  const text = `${lines.join('\n')}\n`;

  if (missing) warn(`No measurements were found: ${missing}`);
  if (unreadable) warn(`${unreadable} damaged measurements were left out.`);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `\n${text}`);
  else process.stdout.write(text);
}

const [mode, label, separator, command, ...args] = process.argv.slice(2);
if (mode === 'run' && separator === '--' && command) run(label, command, args);
else if (mode === 'summary') {
  try {
    summary();
  } catch (error) {
    warn(`The summary was not written: ${error.message}`);
  }
} else {
  console.error('Usage: ci-report.mjs run <label> -- <command...>\n       ci-report.mjs summary');
  process.exitCode = 2;
}
