// Build the static Tauri feed from the exact assets checked by the release jobs.
import { readFileSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const dir = process.argv[2];
if (!dir) throw new Error('Expected the folder of gathered release assets.');
const { version } = JSON.parse(readFileSync(join(root, 'apps/desktop/package.json'), 'utf8'));
const page = readFileSync(join(root, 'docs/release-notes.md'), 'utf8');
const section = page.split('## New in ' + version + '\n')[1]?.split('\n## ')[0];
const notes = section
  ?.replace(/^[ \t]*\[[^\]]+\]\([^)]+\)[ \t]*$/gm, '')
  .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
  .replaceAll('**', '')
  .replaceAll('`', '')
  .replace(/\n{3,}/g, '\n\n')
  .trim();
if (!notes) throw new Error('Add release notes for ' + version + ' before preparing the draft.');
const files = {
  'darwin-aarch64': 'macos-apple-silicon.app.tar.gz',
  'darwin-x86_64': 'macos-intel.app.tar.gz',
  'windows-x86_64': 'windows-x64-setup.exe',
  'linux-x86_64': 'linux-x64.AppImage',
  'linux-x86_64-deb': 'linux-x64.deb',
};
const platforms = {};
for (const [platform, suffix] of Object.entries(files)) {
  const name = 'QuireHut-' + suffix;
  const signature = readFileSync(join(dir, name + '.sig'), 'utf8').trim();
  const comment = Buffer.from(signature, 'base64').toString().split(/\r?\n/)[2];
  if (!statSync(join(dir, name)).size || !comment?.split('\t').includes('version:' + version))
    throw new Error('Empty asset or wrong signed version for ' + name);
  platforms[platform] = { url: `https://github.com/golam-sorwar/QuireHut/releases/download/v${version}/${name}`, signature };
}
writeFileSync(join(dir, 'latest.json'), JSON.stringify({ version, notes, platforms }, null, 2) + '\n');
