#!/usr/bin/env node
// Copies the finished installers to `installers/` under names that stay the same in every version.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const [name] = process.argv.slice(2);
const bundle = join(root, 'target/release/bundle');
const kinds = { deb: '.deb', appimage: '.AppImage', dmg: '.dmg', nsis: '-setup.exe' };
let found = 0;
let appImage = false;
mkdirSync(join(root, 'installers'), { recursive: true });
for (const [dir, end] of Object.entries(kinds)) {
  let files = [];
  try {
    files = readdirSync(join(bundle, dir)).filter((f) => f.endsWith(end.replace('-setup', '')));
  } catch {
    continue;
  }
  if (!files.length) continue;
  if (files.length > 1) throw new Error(`More than one installer in ${dir}: ${files.join(', ')}`);
  copyFileSync(join(bundle, dir, files[0]), join(root, 'installers', `FolioFern-Studio-${name}${end}`));
  console.log(files[0]);
  if (dir === 'appimage') appImage = true;
  found++;
}
if (!found) throw new Error('No installer was built.');

// Ship a self-contained setup folder alongside the portable Linux download.
if (name === 'linux-x64' && appImage) {
  const base = `FolioFern-Studio-${name}`;
  execFileSync('tar', [
    '-czf', `installers/${base}-setup.tar.gz`,
    '--transform=s|.*/|FolioFern-Setup/|',
    `--transform=s|${base}.AppImage|FolioFern-Studio.AppImage|`,
    `installers/${base}.AppImage`,
    'packaging/install.py',
    'apps/desktop/src-tauri/icons/icon.png',
    'apps/desktop/src-tauri/artwork/sidebar.bmp',
    './LICENSE',
  ], { cwd: root });
}
