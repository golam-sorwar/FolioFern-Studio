#!/usr/bin/env node
// Installs a finished installer on a throw-away machine and uses it: `node scripts/try-package.mjs windows-x64`.
// Meant for build servers. It changes the computer it runs on.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

if (!process.env.CI) throw new Error('This installs software. Set CI=1 to run it on a machine you can throw away.');
const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const [name] = process.argv.slice(2);
const file = (end) => join(root, 'installers', `FolioFern-Studio-${name}${end}`);
const run = (f, a, o = {}) => execFileSync(f, a, { stdio: 'inherit', ...o });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const { platform } = process;

let dir;
if (platform === 'linux') {
  run('sudo', ['apt-get', 'install', '-y', '--no-install-recommends', file('.deb')]);
  dir = '/usr/bin';
} else if (platform === 'darwin') {
  const at = mkdtempSync(join(tmpdir(), 'ff-dmg-'));
  // An image that shows a licence asks for agreement first.
  run('hdiutil', ['attach', file('.dmg'), '-nobrowse', '-mountpoint', at], { input: 'Y\n', stdio: ['pipe', 'inherit', 'inherit'] });
  run('cp', ['-R', join(at, 'FolioFern Studio.app'), '/Applications/']);
  run('hdiutil', ['detach', at]);
  run('codesign', ['--verify', '--deep', '--strict', '/Applications/FolioFern Studio.app']);
  if (process.env.FF_NOTARISED) {
    // The same question a Mac asks before it opens a download.
    run('xcrun', ['stapler', 'validate', '/Applications/FolioFern Studio.app']);
    run('spctl', ['--assess', '--type', 'execute', '--verbose', '/Applications/FolioFern Studio.app']);
  }
  dir = '/Applications/FolioFern Studio.app/Contents/MacOS';
} else {
  run(file('-setup.exe'), ['/S']);
  dir = join(process.env.LOCALAPPDATA, 'FolioFern Studio');
  for (let i = 0; i < 60 && !existsSync(join(dir, 'foliofern.exe')); i++) await wait(1000);
}
console.log(readdirSync(dir).filter((f) => /folio/i.test(f)));
const exe = platform === 'win32' ? '.exe' : '';
const cli = join(dir, `foliofern${exe}`);

// The engine, the worker and the fonts must all be found from the installed place.
const work = mkdtempSync(join(tmpdir(), 'ff-try-'));
const page = join(root, 'crates/pdf/tests/made/browser.pdf');
const before = readFileSync(page);
run(cli, ['inspect', page]);
run(cli, ['compress', page, '-o', work]);
run(cli, ['convert', '--to', 'webp', join(root, 'docs/screenshots/home-light.png'), '-o', work]);
// Reading a scan needs nothing but the installer: no system engine and no language files.
const scan = join(work, 'scan');
mkdirSync(scan);
run(cli, ['recognise', join(root, 'docs/screenshots/home-light.png'), '--to', 'text', '-o', scan]);
const words = readFileSync(join(scan, readdirSync(scan)[0]), 'utf8');
assert.match(words, /PDF/, 'the words of a picture were not read');
// Video and sound need nothing but the installer either.
const media = join(work, 'media');
mkdirSync(media);
const ffmpeg = join(dir, `folio-ffmpeg${exe}`);
const clip = join(media, 'clip.mkv');
writeFileSync(join(media, 'frames.raw'), Buffer.from(Uint8Array.from({ length: 160 * 96 * 3 * 24 }, (_, i) => (i >> 4) + (i >> 9))));
writeFileSync(join(media, 'tone.raw'), Buffer.from(Int16Array.from({ length: 48000 }, (_, i) => 8000 * Math.sin((i * 2 * Math.PI * 440) / 48000)).buffer));
const picture = ['-f', 'rawvideo', '-pixel_format', 'rgb24', '-video_size', '160x96', '-framerate', '24', '-i', join(media, 'frames.raw')];
const tone = ['-f', 's16le', '-ar', '48000', '-i', join(media, 'tone.raw')];
run(ffmpeg, ['-v', 'error', '-nostdin', ...picture, ...tone, '-c:v', 'mpeg4', '-c:a', 'flac', clip]);
for (const [format, video, sound] of [
  ['mp4', 'h264', 'aac'],
  ['webm', 'vp9', 'opus'],
  ['mp3', undefined, 'mp3'],
]) {
  const to = join(media, format);
  mkdirSync(to);
  const recipe = join(media, `${format}.json`);
  const steps = [{ op: 'media', format, settings: {} }];
  writeFileSync(recipe, JSON.stringify({ version: 1, input: 'media', steps, output: { name: '{stem}.{ext}' } }));
  run(cli, ['run', '--recipe', recipe, clip, '-o', to]);
  const [result] = readdirSync(to);
  const told = execFileSync(join(dir, `folio-ffprobe${exe}`), ['-v', 'error', '-of', 'json', '-show_streams', join(to, result)], { encoding: 'utf8' });
  const codecs = JSON.parse(told).streams.map((s) => s.codec_name);
  assert.deepEqual(codecs, [video, sound].filter(Boolean), `${format} holds ${codecs}`);
}
const made = readdirSync(work);
assert.ok(made.some((f) => f.endsWith('.pdf')) && made.some((f) => f.endsWith('.webp')), `missing results: ${made}`);
assert.ok(readFileSync(page).equals(before), 'the original changed');

// The window opens and stays open.
mkdirSync(join(root, 'tried'), { recursive: true });
const shot = join(root, 'tried', `${name}.png`);
/** Ends the application, and on Linux the virtual screen around it. */
function close(child) {
  if (platform === 'linux') process.kill(-child.pid);
  else child.kill();
}
/** Starts the application and leaves it alone for a while. */
async function open(app) {
  const [f, a] = platform === 'linux' ? ['xvfb-run', ['-a', app, page]] : [app, [page]];
  // Without FUSE, an AppImage unpacks itself first.
  const child = spawn(f, a, { stdio: 'inherit', detached: platform === 'linux', env: { ...process.env, APPIMAGE_EXTRACT_AND_RUN: '1' } });
  let ended = null;
  child.once('exit', (c, s) => (ended = `${c ?? s}`));
  child.once('error', (e) => (ended = e.message));
  await wait(20000);
  assert.equal(ended, null, `the application ended on its own (${ended})`);
  return child;
}
if (platform === 'linux') {
  run('chmod', ['+x', file('.AppImage')]);
  close(await open(file('.AppImage')));
  await wait(2000);
}
const child = await open(join(dir, `foliofern-studio${exe}`));
try {
  if (platform === 'darwin') run('screencapture', ['-x', shot]);
  if (platform === 'win32')
    run('powershell', [
      '-NoProfile',
      '-Command',
      `Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $b=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $i=New-Object System.Drawing.Bitmap $b.Width,$b.Height; [System.Drawing.Graphics]::FromImage($i).CopyFromScreen(0,0,0,0,$i.Size); $i.Save('${shot}')`,
    ]);
} catch (e) {
  console.log(`No picture of the screen: ${e.message}`);
}
close(child);
console.log('Installed, converted, opened and stayed open.');
process.exit(0);
