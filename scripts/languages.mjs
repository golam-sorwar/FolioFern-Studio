#!/usr/bin/env node
// Recognition languages for people who build or test the application. The application itself never downloads anything.
//   node scripts/languages.mjs bundle fast|best|standard <folder> [identifier…]
//     Makes a folder to carry to an offline computer. Every file must match the digest in languages.tsv.
//   node scripts/languages.mjs try <folder> <table.md>
//     Adds every file of a folder to an empty profile, reads generated lines with each and writes the table.
//     Needs `cargo build -p ff-cli -p ff-worker`, Playwright's Chromium and fontconfig.
import { execFile, execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const lines = (f) =>
  readFileSync(join(root, f), 'utf8')
    .split('\n')
    .filter((l) => l && !l.startsWith('#'))
    .map((l) => l.split('\t'));
const kinds = { fast: 6, best: 7, standard: 8 };
const catalogue = lines('crates/core/assets/languages.tsv').map((c) => ({
  id: c[0],
  kind: c[1],
  name: c[2],
  file: (tier) => {
    const [bytes, , sha] = (c[kinds[tier]] ?? '').split(':');
    return sha ? { bytes: Number(bytes), sha } : null;
  },
}));

const temporary = new Set([
  'ECONNRESET', 'ECONNREFUSED', 'ETIMEDOUT', 'EAI_AGAIN', 'ENETUNREACH', 'EHOSTUNREACH',
  'UND_ERR_SOCKET', 'UND_ERR_CONNECT_TIMEOUT', 'UND_ERR_HEADERS_TIMEOUT', 'UND_ERR_BODY_TIMEOUT',
]);

// Retry only the interrupted transfer. Never retry a bad digest or a local write.
export async function languageFile(id, url, to, { bytes, sha }, request = fetch, wait = sleep) {
  const right = (b) => b.length === bytes && createHash('sha256').update(b).digest('hex') === sha;
  if (existsSync(to) && right(readFileSync(to))) return;
  for (let attempt = 0; ; attempt++) {
    let data;
    let delay = 1000 * 2 ** attempt;
    try {
      const response = await request(url, { signal: AbortSignal.timeout(120_000) });
      if (response.ok) {
        const chunks = [];
        let length = 0;
        for await (const chunk of response.body) {
          length += chunk.length;
          if (length > bytes) throw new Error(`${id} differs from the published file.`);
          chunks.push(chunk);
        }
        data = Buffer.concat(chunks);
      } else {
        await response.body?.cancel();
        const status = response.status;
        if (attempt === 3 || (status !== 429 && (status < 500 || status > 599))) throw new Error(`${id}: ${status}`);
        const after = Number(response.headers.get('retry-after'));
        if (Number.isFinite(after)) delay = Math.max(delay, Math.min(30, after) * 1000);
      }
    } catch (error) {
      const code = error.name === 'TimeoutError' ? 'ETIMEDOUT' : error.cause?.code ?? error.code;
      if (!temporary.has(code)) throw error;
      if (attempt === 3) throw new Error(`${id}: ${code}`, { cause: error });
    }
    if (data) {
      if (!right(data)) throw new Error(`${id} differs from the published file.`);
      mkdirSync(dirname(to), { recursive: true });
      writeFileSync(`${to}.part`, data);
      renameSync(`${to}.part`, to);
      return;
    }
    console.warn(`Retrying ${id} in ${delay / 1000}s (retry ${attempt + 1} of 3).`);
    await wait(delay);
  }
}

async function bundle(tier, folder, only) {
  const source = [...readFileSync(join(root, 'crates/core/src/languages.rs'), 'utf8').matchAll(/"(tessdata\w*)",\s*"([0-9a-f]{40})"/g)]
    .map(([, project, revision]) => ({ project, revision }))
    .find((s) => s.project === { fast: 'tessdata_fast', best: 'tessdata_best', standard: 'tessdata' }[tier]);
  if (!source) throw new Error('Choose fast, best or standard.');
  const unknown = only.filter((i) => !catalogue.some((m) => m.id === i));
  if (unknown.length) throw new Error(`Not in the catalogue: ${unknown.join(', ')}`);
  const wanted = catalogue.filter((m) => m.file(tier) && (!only.length || only.includes(m.id)));
  mkdirSync(folder, { recursive: true });
  const list = [`# ${source.project} ${source.revision}, Apache-2.0`];
  for (const m of wanted) {
    const to = join(folder, `${m.id}.traineddata`),
      { bytes, sha } = m.file(tier);
    // The former name is a link in the collection.
    const url = `https://raw.githubusercontent.com/tesseract-ocr/${source.project}/${source.revision}/${m.id === 'frk' ? 'deu_latf' : m.id}.traineddata`;
    await languageFile(m.id, url, to, { bytes, sha });
    list.push([`${m.id}.traineddata`, bytes, sha].join('\t'));
    console.log(`${m.id} ${bytes}`);
  }
  writeFileSync(join(folder, 'files.tsv'), `${list.join('\n')}\n`);
  copyFileSync(join(root, 'LICENSE'), join(folder, 'LICENSE'));
}

/** Languages the plan asks a character error rate for. */
const measured =
  'eng gle por spa fra deu pol ukr ell ben hin tam ara urd heb fas tha vie jpn kor chi_sim chi_tra jpn_vert chi_tra_vert'.split(' ');
const mixed = [
  ['eng+ben', 'eng', 'ben'],
  ['spa+eng', 'spa', 'eng'],
  ['ara+eng', 'ara', '2026 1450'],
];
/** What a page went through before it was read. Only the first is a clean picture. */
const wear = {
  clean: '',
  small: 'zoom:0.55',
  faint: 'opacity:0.35',
  skewed: 'transform:rotate(1.6deg)',
  shadow: 'background:linear-gradient(115deg,#fff 20%,#8d8a80 85%);filter:blur(0.8px)',
};
const tidy = (s) =>
  s
    .normalize('NFC')
    .replace(/[\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, '')
    .replace(/\s+/g, ' ')
    .trim();
function edits(a, b) {
  let row = b.map((_, j) => j + 1);
  row.unshift(0);
  a.forEach((x, i) => {
    const next = [i + 1];
    b.forEach((y, j) => next.push(Math.min(row[j + 1] + 1, next[j] + 1, row[j] + (x === y ? 0 : 1))));
    row = next;
  });
  return row.at(-1);
}
const share = (truth, got) => (truth.length ? edits(truth, got) / truth.length : 0);
const tag = (id) =>
  /jpn|Japanese/.test(id) ? 'ja' : /kor|Hangul/.test(id) ? 'ko' : /chi_sim|HanS/.test(id) ? 'zh-Hans' : /chi_tra|HanT/.test(id) ? 'zh-Hant' : id.replace(/^script\/.*/, '');
const face = (id) => (/jpn|Japanese/.test(id) ? 'IPAGothic,' : /kor|Hangul/.test(id) ? 'WenQuanYi Zen Hei,' : /Fraktur|_latf|_frak/.test(id) ? 'UnifrakturMaguntia,' : '');
/** Spaces do not count for writing that has none between words. */
const loose = (id) => /^(jpn|chi_|kor_vert|tha|lao|khm|mya|bod|dzo|script\/(Japanese|Han[ST]|Hangul_vert|Thai|Lao|Khmer|Myanmar|Tibetan))/.test(id);
const letters = (id, s) => [...(loose(id) ? tidy(s).replace(/ /g, '') : tidy(s))];

async function attempt(folder, table) {
  const cli = join(process.env.FF_BIN ?? join(root, 'target/debug'), 'quirehut-cli'),
    home = mkdtempSync(join(tmpdir(), 'ff-languages-'));
  const env = { ...process.env, XDG_CONFIG_HOME: join(home, 'config') };
  const run = (...args) =>
    new Promise((ok) => {
      const t = performance.now();
      execFile(cli, args, { env, maxBuffer: 1 << 28 }, (e, out, err) => ok({ failed: !!e, out, err, ms: performance.now() - t }));
    });
  const { chromium } = createRequire(import.meta.url)('playwright');
  const browser = await chromium.launch();
  try {
    const added = JSON.parse((await run('languages', 'add', resolve(folder), '--json')).out).files;
    const listed = JSON.parse((await run('languages', '--installed', '--json')).out).languages.installed.filter((i) => i.ours);
    const known = new Map(lines('tests/fixtures/languages.tsv'));
    const page = await browser.newPage({ viewport: { width: 1300, height: 900 }, deviceScaleFactor: 1 });
    const unseen = new Map();
    const drawable = (text) =>
      [...new Set(text)].every((c) => {
        if (!/\S/.test(c) || c < '\x7f') return true;
        const hex = c.codePointAt(0).toString(16);
        if (!unseen.has(hex)) unseen.set(hex, !!execFileSync('fc-list', [`:charset=${hex}`, 'family']).toString().trim());
        return unseen.get(hex);
      });
    let n = 0;
    /** Reads one generated picture and compares it with what was drawn. */
    const read = async (id, texts, style = '', only = id) => {
      const file = join(home, `${++n}.png`),
        out = join(home, `out-${n}`);
      // A paragraph of a few lines, about as large as ten points at 300 dots per inch.
      const truth = texts.map((t) => Array(3).fill(t).join(loose(id) && !/^(tha|lao|khm|mya|bod|dzo)/.test(id) ? '' : ' ')).join(' ');
      const safe = (t) => t.replace(/[&<]/g, (c) => `&#${c.charCodeAt(0)};`);
      const down = /(chi_.*|Han[ST])_vert$/.test(id);
      // Chinese stands in a grid, because the fonts at hand hold no measures for vertical writing.
      const body = down
        ? `<div class="down">${[...truth.replace(/\s/g, '')].map((c) => `<span>${c}</span>`).join('')}</div>`
        : `<p dir="auto" lang="${tag(id)}">${safe(truth)}</p>`;
      await page.setContent(
        `<style>body{margin:0;background:#fff}main{padding:60px 70px;color:#000;font:40px/1.7 ${face(id)}serif;${down || !/_vert$/.test(id) ? '' : 'writing-mode:vertical-rl;height:760px;'}min-height:780px;${style}}p{margin:0}
        .down{display:grid;grid-auto-flow:column;direction:rtl;grid-template-rows:repeat(17,44px);grid-auto-columns:70px;justify-content:start;line-height:44px}</style><main>${body}</main>`,
      );
      await page.screenshot({ path: file, fullPage: true });
      const r = await run('recognise', file, '-l', only, '--to', 'text', '-o', out);
      if (r.failed) console.error(`${only}: ${r.err.trim()}`);
      const got = r.failed ? '' : execFileSync('sh', ['-c', 'cat "$1"/*', '-', out]).toString();
      if (process.env.FF_KEEP) copyFileSync(file, join(process.env.FF_KEEP, `${only.replace(/\W/g, "-")}-${n}.png`));
      rmSync(file, { force: true });
      rmSync(out, { recursive: true, force: true });
      return {
        failed: r.failed ? r.err.trim() : '',
        ms: r.ms,
        cer: share(letters(id, truth), letters(id, got)),
        wer: loose(id) ? null : share(tidy(truth).split(' '), tidy(got).split(' ')),
      };
    };
    const percent = (x) => (x === null ? '–' : `${(x * 100).toFixed(1)}%`);
    const load = [],
      rates = [];
    for (const m of catalogue) {
      const here = listed.find((i) => i.id === m.id),
        refused = added.find((a) => a.file.includes(`${m.id}.traineddata`) && a.error);
      if (!here && !refused) continue;
      const text = known.get(m.id);
      let line = 'not tried';
      if (!here) line = '–';
      else if (m.kind === 'helper') line = 'finds direction, not text';
      else if (!text) line = 'no sample';
      else if (!drawable(text)) line = 'no font here';
      else {
        const r = await read(m.id, [text]);
        line = r.failed ? 'failed' : percent(r.cer);
      }
      load.push(`| ${m.name} | \`${m.id}\` | ${here && !here.problem ? 'yes' : 'no'} | ${line} |`);
      console.log(load.at(-1));
    }
    const measure = async (id, texts, only) => {
      const cells = [];
      let words = null,
        ms = 0;
      for (const [name, style] of Object.entries(wear)) {
        const r = await read(id, texts, style, only);
        cells.push(r.failed ? 'failed' : percent(r.cer));
        if (name === 'clean') [words, ms] = [r.wer, r.ms];
      }
      rates.push(`| ${only} | ${cells.join(' | ')} | ${percent(words)} | ${(ms / 1000).toFixed(1)} s |`);
      console.log(rates.at(-1));
    };
    for (const id of measured) {
      const text = known.get(id);
      if (listed.some((i) => i.id === id) && text && drawable(text)) await measure(id, [text], id);
    }
    for (const [only, a, b] of mixed)
      if (only.split('+').every((i) => listed.some((x) => x.id === i))) await measure(a, [known.get(a), known.get(b) ?? b], only.replace('+', ','));
    const names = Object.keys(wear);
    writeFileSync(
      table,
      [
        `| Languages | ${names.join(' | ')} | Words wrong, clean | Time, clean |`,
        `| --- |${' ---: |'.repeat(names.length + 2)}`,
        ...rates,
        '',
        '| Language | Identifier | Loads | Letters wrong in a clean paragraph |',
        '| --- | --- | --- | ---: |',
        ...load,
        '',
      ].join('\n'),
    );
  } finally {
    await browser.close();
    rmSync(home, { recursive: true, force: true });
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [what, ...rest] = process.argv.slice(2);
  if (what === 'bundle' && rest.length >= 2 && rest[0] in kinds) await bundle(rest[0], resolve(rest[1]), rest.slice(2));
  else if (what === 'try' && rest.length === 2) await attempt(rest[0], rest[1]);
  else {
    console.error('Use: languages.mjs bundle fast|best|standard <folder> [identifier…], or languages.mjs try <folder> <table.md>');
    process.exitCode = 2;
  }
}
