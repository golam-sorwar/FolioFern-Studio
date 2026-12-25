#!/usr/bin/env node
// Writes the table of what mail apps support, for the HTML checks of the Email Sandbox. The application itself never downloads anything.
//   node scripts/mail-support.mjs <data.json> <LICENSE>
//     data.json comes from https://www.caniemail.com/api/data.json, LICENSE from https://github.com/hteumeuleu/caniemail.
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const [source, licence] = process.argv.slice(2);
if (!source || !licence) throw new Error('Give the data file and the licence file.');
const target = join(dirname(fileURLToPath(import.meta.url)), '../apps/desktop/src/lib/mail-support.json');

// Versions are in order, oldest first. A plain number as a key would lose its place, so each gets a letter.
const data = JSON.parse(readFileSync(source, 'utf8').replace(/"(\d+)":/g, '"v$1":'));
const names = data.nicenames;
const platforms = {
  windows: 'desktop',
  macos: 'desktop',
  'windows-mail': 'desktop',
  'desktop-app': 'desktop',
  ios: 'mobile',
  android: 'mobile',
  'mobile-webmail': 'web',
  'desktop-webmail': 'web',
  webmail: 'web',
  'outlook-com': 'web',
};
const families = { 'apple-mail': 'Apple Mail', gmail: 'Gmail', outlook: 'Outlook', yahoo: 'Yahoo! Mail' };
const plain = (text) =>
  (text ?? '')
    .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/`|\*\*/g, '')
    .replaceAll('&lt;', '<')
    .replaceAll('&gt;', '>')
    .replace(/\s+/g, ' ')
    .trim();

const tested = new Map();
for (const f of data.data)
  for (const [family, on] of Object.entries(f.stats))
    for (const platform of Object.keys(on)) tested.set(`${family}.${platform}`, (tested.get(`${family}.${platform}`) ?? 0) + 1);
// An app that was tried with a few features only would say little about an email.
const ids = [...tested].filter(([, n]) => n > data.data.length / 2).map(([id]) => id);
const rank = (id) => [...Object.keys(families), ''].findIndex((f) => !f || id.startsWith(`${f}.`));
ids.sort((a, b) => rank(a) - rank(b) || a.localeCompare(b, 'en'));

const apps = ids.map((id) => {
  const [family, platform] = id.split('.');
  if (!platforms[platform]) throw new Error(`Unknown platform: ${platform}`);
  return {
    name: `${names.family[family]} ${names.platform[platform]}`.replace('Outlook Outlook.com', 'Outlook.com'),
    family: families[family] ?? 'Other',
    platform: platforms[platform],
  };
});
const features = {};
for (const f of data.data) {
  let support = '';
  const marks = {};
  ids.forEach((id, i) => {
    const [family, platform] = id.split('.');
    const latest = Object.values(f.stats[family]?.[platform] ?? {}).at(-1) ?? 'u';
    const state = latest.trim()[0];
    if (!'ynau'.includes(state)) throw new Error(`Unknown answer: ${latest}`);
    support += state;
    // Some numbers have no text behind them.
    const notes = [...latest.matchAll(/#(\d+)/g)].map((m) => Number(m[1])).filter((n) => f.notes_by_num?.[`v${n}`]);
    if (notes.length && 'na'.includes(state)) marks[i] = notes;
  });
  const used = new Set(Object.values(marks).flat());
  features[f.slug] = {
    title: plain(f.title),
    about: [plain(f.description), plain(f.notes)].filter(Boolean).join(' '),
    tested: f.last_test_date,
    support,
    marks,
    notes: Object.fromEntries(
      Object.entries(f.notes_by_num ?? {})
        .map(([n, text]) => [n.replace('v', ''), plain(text)])
        .filter(([n]) => used.has(Number(n))),
    ),
  };
}
writeFileSync(
  target,
  JSON.stringify({
    source: 'Can I email',
    updated: data.last_update_date.slice(0, 10),
    licence: readFileSync(licence, 'utf8').trim(),
    apps,
    features,
  }) + '\n',
);
console.log(`${apps.length} mail apps, ${Object.keys(features).length} features, ${data.last_update_date}`);
