#!/usr/bin/env node
// Checks the rules in AGENTS.md that a program can check: `node scripts/rules.mjs`.
// As a commit hook, `node scripts/rules.mjs --message <file>` cleans and checks one commit message.
import { execFileSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const read = (f) => readFileSync(join(root, f), 'utf8');
const git = (...a) => execFileSync('git', a, { cwd: root, encoding: 'utf8' });
const wrong = [];

/** Lines that tools add about themselves. */
const trace = /^\s*(co-authored-by:|[a-z]+-session:|.*generated (with|by) \[?(claude|copilot|cursor|codex|gemini|chatgpt|aider)\b).*$/i;

function checkMessage(text) {
  const [subject, second] = text.split('\n');
  // Git writes these itself.
  if (/^(Merge|Revert|fixup!|squash!) ?/.test(subject)) return;
  const plain = subject.replace(/ \[skip ci\]$/, '');
  if (!plain.trim()) wrong.push('The commit needs a subject.');
  if (plain.length > 72) wrong.push(`The subject has ${plain.length} characters; at most 72 fit.`);
  if (/\.$/.test(plain)) wrong.push('The subject ends with a full stop.');
  if (/^[a-z]+(\([^)]*\))?!?: /.test(plain)) wrong.push('The subject has a prefix. Start with a verb, as in "Read very dense pages faster".');
  if (second?.trim()) wrong.push('An empty line must follow the subject.');
}

if (process.argv[2] === '--message') {
  const file = process.argv[3];
  // Git leaves out lines starting with # and everything below the cut line of `git commit -v`.
  const typed = readFileSync(file, 'utf8').split(/^# -+ >8 -+$/m)[0];
  const lines = typed.split(/\r?\n/).filter((l) => !l.startsWith('#') && !trace.test(l));
  const text = `${lines.join('\n').trim()}\n`;
  if (text.trim()) {
    writeFileSync(file, text);
    checkMessage(text);
  }
} else {
  const tracked = git('ls-files', '-z').split('\0').filter(Boolean);
  const privateReport = /^(?:\.private(?:\/|$)|docs\/(?:coverage|(?:[^/]+-)?progress)\.md$)/i;
  const agents = read('AGENTS.md');

  const last = git('log', '-1', '--format=%B').trim();
  checkMessage(last);
  for (const l of last.split('\n')) if (trace.test(l)) wrong.push(`The last commit names a tool: ${l}`);

  for (const { name: c } of readdirSync(join(root, 'crates'), { withFileTypes: true }).filter((entry) => entry.isDirectory()))
    if (!agents.includes(`\`crates/${c}\``)) wrong.push(`AGENTS.md does not say what crates/${c} is for.`);
  for (const s of tracked.filter((f) => f.startsWith('scripts/'))) {
    const name = s.slice(8).replace(/\.\w+$/, '');
    if (!agents.includes(`\`${name}\``)) wrong.push(`AGENTS.md does not name ${s}.`);
  }

  for (const f of tracked) {
    if (privateReport.test(f)) wrong.push(`${f} is private and must stay out of Git.`);
    if (/\.(p12|pfx|pem|key|cer|mobileprovision)$|(^|\/)\.env/i.test(f)) wrong.push(`${f} looks like a key or certificate.`);
    if (!f.endsWith('.md') || f === 'THIRD_PARTY_NOTICES.md') continue;
    if (!existsSync(join(root, f))) {
      wrong.push(`${f} is missing. Restore it or stage its removal.`);
      continue;
    }
    for (const [, to] of read(f).matchAll(/\]\((?!https?:|mailto:|#)([^)#\s]+)/g)) {
      const path = join(root, dirname(f), to);
      if (privateReport.test(relative(root, path).split(sep).join('/'))) wrong.push(`${f} links to private notes.`);
      else if (!existsSync(path)) wrong.push(`${f} links to ${to}, which does not exist.`);
    }
  }

  const { version } = JSON.parse(read('apps/desktop/package.json'));
  if (/^version = "(.+)"/m.exec(read('Cargo.toml'))?.[1] !== version) wrong.push(`Cargo.toml does not have version ${version}.`);
  if (!read('CHANGELOG.md').includes(`## ${version}`)) wrong.push(`CHANGELOG.md has no entry for ${version}.`);
  for (const [, v] of read('docs/release-notes.md').matchAll(/releases\/download\/v([^/]+)\//g))
    if (v !== version) wrong.push(`docs/release-notes.md links to version ${v}, not ${version}.`);
}

for (const w of new Set(wrong)) console.error(`- ${w}`);
if (wrong.length) {
  console.error('\nThe rules are in AGENTS.md.');
  process.exit(1);
}
