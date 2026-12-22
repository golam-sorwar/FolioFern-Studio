#!/usr/bin/env node
// Downloads the pinned PDF engine and background model, and checks each against its recorded digest.
// Also turns on the check of commit messages.
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const pins = JSON.parse(readFileSync(join(root, 'packaging/engines.json'), 'utf8'));
const digestOf = (file) => createHash('sha256').update(readFileSync(file)).digest('hex');

/** Leaves nothing behind unless the bytes are exactly the recorded ones. */
function download(url, to, digest) {
  const part = `${to}.part`;
  mkdirSync(dirname(to), { recursive: true });
  console.log(`Downloading ${url}`);
  execFileSync('curl', ['-fsSL', '--retry', '3', '-o', part, url], { stdio: 'inherit' });
  const got = digestOf(part);
  if (got !== digest) {
    rmSync(part);
    throw new Error(`${url} does not match its recorded digest (got ${got}).`);
  }
  renameSync(part, to);
}

function pdfium() {
  const system = { darwin: 'mac', win32: 'win', linux: 'linux' }[process.platform];
  const name = `${system}-${process.env.FF_ARCH ?? process.arch}`;
  const digest = pins.pdfium.sha256[name];
  if (!digest) throw new Error(`No PDFium build is recorded for ${name}.`);
  const out = join(root, 'vendor/pdfium');
  const mark = join(out, '.digest');
  if (existsSync(mark) && readFileSync(mark, 'utf8') === digest) return;
  const archive = join(root, 'vendor', `pdfium-${name}.tgz`);
  const release = `chromium%2F${pins.pdfium.build}`;
  download(`https://github.com/bblanchon/pdfium-binaries/releases/download/${release}/pdfium-${name}.tgz`, archive, digest);
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  // Relative names, since some versions of tar read D:\\ as the name of another computer.
  execFileSync('tar', ['-xzf', basename(archive), '-C', 'pdfium'], { cwd: join(root, 'vendor'), stdio: 'inherit' });
  rmSync(archive);
  writeFileSync(mark, digest);
}

function background() {
  const { file, url, sha256 } = pins.background;
  const out = join(root, 'vendor/models', file);
  if (!existsSync(out) || digestOf(out) !== sha256) download(url, out, sha256);
}

pdfium();
background();
console.log('The PDF engine and background model are ready.');

try {
  const git = (...a) => execFileSync('git', a, { cwd: root, encoding: 'utf8', stdio: 'pipe' });
  if (existsSync(join(root, '.git'))) git('config', 'core.hooksPath', '.githooks');
} catch (e) {
  console.log(`The commit check is off: ${e.message}`);
}
