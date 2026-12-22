#!/usr/bin/env node
// Local models for people who build, test or carry the application. The application itself never downloads anything.
//   node scripts/models.mjs bundle <folder> [identifier…]
//     Makes a folder to carry to an offline computer, for example with en-de de-en restore.
//     Every file must match the digest in components.tsv. Without identifiers, everything is fetched (about 4 GB).
//   node scripts/models.mjs list
//     Writes components.tsv again from the published lists. Only for people who maintain the catalogue.
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { gunzipSync, inflateRawSync } from 'node:zlib';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const tsv = join(root, 'crates/core/assets/components.tsv');
const texts = 'https://storage.googleapis.com/moz-fx-translations-data--303e-prod-translations-data/';
const pictures = 'https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/';
const sha = (b) => createHash('sha256').update(b).digest('hex');

async function get(url) {
  for (let i = 0; ; i++) {
    try {
      const r = await fetch(url);
      if (!r.ok) throw new Error(`${r.status} for ${url}`);
      const b = Buffer.from(await r.arrayBuffer());
      return b[0] === 0x1f && b[1] === 0x8b ? gunzipSync(b) : b;
    } catch (e) {
      if (i === 3) throw e;
      await new Promise((ok) => setTimeout(ok, 1000 << i));
    }
  }
}

/** Files of a ZIP archive, by name. */
function unzip(b) {
  const out = new Map();
  let end = b.length - 22;
  while (b.readUInt32LE(end) !== 0x06054b50) end--;
  let at = b.readUInt32LE(end + 16);
  for (let n = b.readUInt16LE(end + 10); n--; ) {
    const [how, size, name, extra, note, from] = [10, 20, 28, 30, 32, 42].map((o) => (o === 20 || o === 42 ? b.readUInt32LE(at + o) : b.readUInt16LE(at + o)));
    const start = from + 30 + b.readUInt16LE(from + 26) + b.readUInt16LE(from + 28),
      data = b.subarray(start, start + size);
    out.set(b.toString('utf8', at + 46, at + 46 + name), how ? inflateRawSync(data) : data);
    at += 46 + name + extra + note;
  }
  return out;
}

// The few parts of the ONNX format that are needed.
const varint = (n) => {
  const o = [];
  for (; n > 127; n = Math.floor(n / 128)) o.push((n % 128) | 128);
  return Buffer.from([...o, n]);
};
const number = (field, n) => Buffer.concat([varint(field * 8), varint(n)]);
const part = (field, ...x) => {
  const b = Buffer.concat(x.map((i) => Buffer.from(i)));
  return Buffer.concat([varint(field * 8 + 2), varint(b.length), b]);
};
const tensor = (name, dims, data) => Buffer.concat([...dims.map((d) => number(1, d)), number(2, 1), part(8, name), part(9, data)]);
const picture = (name, channels) =>
  Buffer.concat([
    part(1, name),
    part(2, part(1, number(1, 1), part(2, part(1, number(1, 1)), part(1, number(1, channels)), part(1, part(2, 'height')), part(1, part(2, 'width'))))),
  ]);

/**
 * The published file is an archive with one raw list of numbers for every weight, in the order of the layers,
 * and a program that Python would run to name them. That program is ignored: the layers of this network are known.
 * The result has 48 channels, sixteen pixels of each colour, to be added to the enlarged picture.
 */
function network(pth) {
  const files = [...unzip(pth)].filter(([n]) => /\/data\/\d+$/.test(n)).sort((a, b) => Number(a[0].split('/').pop()) - Number(b[0].split('/').pop()));
  const [wide, layers] = [64, 34];
  const nodes = [],
    weights = [];
  const take = (name, dims) => {
    const data = files[weights.length]?.[1];
    if (data?.length !== dims.reduce((a, b) => a * b, 4)) throw new Error(`Unexpected size of ${name}.`);
    weights.push(part(5, tensor(name, dims, data)));
    return name;
  };
  const list = (name, ...v) => part(5, part(1, name), ...v.map((n) => number(8, n)), number(20, 7));
  const node = (type, inputs, output, ...more) => nodes.push(part(1, ...inputs.map((i) => part(1, i)), part(2, output), part(4, type), ...more));
  let last = 'picture';
  for (let i = 0; i < layers; i++) {
    const [from, to] = [i ? wide : 3, i === layers - 1 ? 48 : wide];
    const out = i === layers - 1 ? 'details' : `conv${i}`;
    node('Conv', [last, take(`w${i}`, [to, from, 3, 3]), take(`b${i}`, [to])], out, list('kernel_shape', 3, 3), list('pads', 1, 1, 1, 1), list('strides', 1, 1));
    if (i < layers - 1) node('PRelu', [out, take(`s${i}`, [to, 1, 1])], (last = `act${i}`));
  }
  if (weights.length !== files.length) throw new Error('The published file has other layers than expected.');
  return Buffer.concat([number(1, 7), part(7, ...nodes, part(2, 'enlarge'), ...weights, part(11, picture('picture', 3)), part(12, picture('details', 48))), part(8, number(2, 13))]);
}

const restorers = [
  ['restore', 'Enlarge and clean pictures', 'realesr-general-x4v3'],
  ['restore-gentle', 'Enlarge pictures and keep their grain', 'realesr-general-wdn-x4v3'],
];
const names = {
  af: 'Afrikaans', ar: 'Arabic', az: 'Azerbaijani', be: 'Belarusian', bg: 'Bulgarian', bn: 'Bengali', bs: 'Bosnian', ca: 'Catalan', cs: 'Czech', da: 'Danish',
  de: 'German', el: 'Greek', en: 'English', es: 'Spanish', et: 'Estonian', eu: 'Basque', fa: 'Persian', fi: 'Finnish', fr: 'French', gl: 'Galician', gu: 'Gujarati',
  hbs: 'Serbo-Croatian', he: 'Hebrew', hi: 'Hindi', hr: 'Croatian', hu: 'Hungarian', id: 'Indonesian', is: 'Icelandic', it: 'Italian', ja: 'Japanese', kn: 'Kannada',
  ko: 'Korean', lt: 'Lithuanian', lv: 'Latvian', ml: 'Malayalam', mr: 'Marathi', ms: 'Malay', nb: 'Norwegian Bokmål', nl: 'Dutch', nn: 'Norwegian Nynorsk',
  no: 'Norwegian', pl: 'Polish', pt: 'Portuguese', ro: 'Romanian', ru: 'Russian', sk: 'Slovak', sl: 'Slovenian', sq: 'Albanian', sr: 'Serbian', sv: 'Swedish',
  ta: 'Tamil', te: 'Telugu', th: 'Thai', tl: 'Filipino', tr: 'Turkish', ug: 'Uyghur', uk: 'Ukrainian', ur: 'Urdu', vi: 'Vietnamese',
  zh: 'Chinese, Simplified', zh_hant: 'Chinese, Traditional',
};

async function list() {
  const rows = [
    '# version 1; identifier, kind, name, licence, source, memory in MiB, then name:size:SHA-256:address for every file',
    ['background', 'background', 'Remove backgrounds', 'Apache-2.0', 'U-2-Net, portable variant', 400, ...own('background')].join('\t'),
  ];
  for (const [id, name, file] of restorers) {
    const pth = await get(`${pictures}${file}.pth`),
      net = network(pth);
    rows.push([id, 'restore', name, 'BSD-3-Clause', 'Real-ESRGAN 0.2.5.0', 700, `${file}.onnx:${net.length}:${sha(net)}:${sha(pth)}`].join('\t'));
  }
  const all = JSON.parse(await get(`${texts}db/models.json`)).models;
  const jobs = Object.keys(all).sort();
  const lines = new Map();
  await Promise.all(
    Array.from({ length: 8 }, async () => {
      for (let pair; (pair = jobs.shift()); ) {
        // The variant that Firefox uses on a computer.
        const m = all[pair].find((v) => v.releaseStatus === 'Release Desktop') ?? all[pair].find((v) => v.releaseStatus === 'Release');
        const [from, to] = pair.split('-');
        if (!m || !names[from] || !names[to]) {
          console.error(`${pair} left out: ${m ? 'no name' : 'not released'}`);
          continue;
        }
        const files = [];
        for (const [kind, as] of [['model', 'model.bin'], ['vocab', 'vocab.spm'], ['srcVocab', 'source.spm'], ['trgVocab', 'target.spm']]) {
          const f = m.files[kind];
          if (!f) continue;
          const known = f.uncompressedHash && [f.uncompressedSize, f.uncompressedHash];
          const [size, sum] = known || (await get(texts + f.path).then((b) => [b.length, sha(b)]));
          files.push(`${as}:${size}:${sum}:${f.path}`);
        }
        const size = Number(files[0].split(':')[1]);
        lines.set(pair, [pair, 'translate', `${names[from]} to ${names[to]}`, 'MPL-2.0', `Firefox Translations, ${m.architecture}`, Math.round(size / 1e6) + 60, ...files].join('\t'));
        console.error(pair);
      }
    }),
  );
  // Two names for one language can lead to the same model, which is listed once.
  const seen = new Set();
  for (const k of [...lines.keys()].sort()) {
    const model = lines.get(k).split('\t')[6];
    if (!seen.has(model)) rows.push(lines.get(k));
    seen.add(model);
  }
  writeFileSync(tsv, `${rows.join('\n')}\n`);
}
function own(id) {
  const file = join(root, 'vendor/models/u2netp.onnx'),
    b = readFileSync(file);
  return id === 'background' ? [`u2netp.onnx:${b.length}:${sha(b)}:`] : [];
}

async function bundle(folder, only) {
  const rows = readFileSync(tsv, 'utf8')
    .split('\n')
    .filter((l) => l && !l.startsWith('#'))
    .map((l) => l.split('\t'))
    .map(([id, kind, , licence, source, , ...files]) => ({ id, kind, licence, source, files: files.map((f) => f.split(':')) }));
  const unknown = only.filter((i) => !rows.some((r) => r.id === i));
  if (unknown.length) throw new Error(`Not in the catalogue: ${unknown.join(', ')}`);
  const about = ['Models for local use. Each belongs to its authors and is under the licence named here.', ''];
  for (const r of rows.filter((r) => !only.length || only.includes(r.id))) {
    mkdirSync(join(folder, r.id), { recursive: true });
    for (const [name, size, sum, address] of r.files) {
      const to = join(folder, r.id, name),
        right = (b) => b.length === Number(size) && sha(b) === sum;
      if (existsSync(to) && right(readFileSync(to))) continue;
      let data;
      if (r.kind === 'translate') data = await get(texts + address);
      else if (r.kind === 'background') data = readFileSync(join(root, 'vendor/models', name));
      else {
        const pth = await get(pictures + name.replace(/onnx$/, 'pth'));
        if (sha(pth) !== address) throw new Error(`${r.id} differs from the published file.`);
        data = network(pth);
      }
      if (!right(data)) throw new Error(`${r.id}/${name} differs from the catalogue.`);
      writeFileSync(`${to}.part`, data);
      renameSync(`${to}.part`, to);
    }
    about.push(`${r.id}: ${r.source}, ${r.licence}`);
    console.log(r.id);
  }
  const mine = readFileSync(join(root, 'crates/core/assets/component-licences.txt'), 'utf8');
  writeFileSync(join(folder, 'LICENCES.txt'), `${about.join('\n')}\n\n${mine}`);
}

const [what, ...rest] = process.argv.slice(2);
if (what === 'bundle' && rest.length) await bundle(resolve(rest[0]), rest.slice(1));
else if (what === 'list' && !rest.length) await list();
else {
  console.error('Use: models.mjs bundle <folder> [identifier…], or models.mjs list');
  process.exitCode = 2;
}
