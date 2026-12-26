#!/usr/bin/env node
// Installs a finished installer on a throw-away machine and uses it: `node scripts/try-package.mjs windows-x64`.
// Meant for build servers. It changes the computer it runs on.
import { measureIdle } from '../tests/fixtures/mac-idle.mjs';
import { checkProfile, manifests, verifyInstaller } from '../tests/fixtures/upgrade.mjs';
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

if (!process.env.CI) throw new Error('This installs software. Set CI=1 to run it on a machine you can throw away.');
const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const [name] = process.argv.slice(2);
const file = (end) => join(root, 'installers', `QuireHut-${name}${end}`);
const run = (f, a, o = {}) => execFileSync(f, a, { stdio: 'inherit', ...o });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const { platform } = process;

// A person who updates has an earlier version, with settings and a list of files. Both must survive.
const old = async (version, end) => {
  const former = `https://github.com/golam-sorwar/QuireHut/releases/download/v${version}`;
  const earlier = mkdtempSync(join(tmpdir(), 'ff-old-'));
  const n = `QuireHut-${name}${end}`;
  const get = (f, limit) => {
    const target = join(earlier, f);
    run('curl', [
      '--proto', '=https', '--proto-redir', '=https', '-fsSL', '--retry', '3', '--max-time', '300',
      '--max-filesize', String(limit), '-o', target, `${former}/${f}`,
    ]);
    return target;
  };
  const sums = readFileSync(get('SHA256SUMS.txt', 1 << 20));
  const installer = get(n, 1 << 30);
  await verifyInstaller(n, createReadStream(installer), sums, manifests[version]);
  return installer;
};
const image = (f, app) => {
  const at = mkdtempSync(join(tmpdir(), 'ff-dmg-'));
  // An image that shows a licence asks for agreement first.
  run('hdiutil', ['attach', f, '-nobrowse', '-mountpoint', at], { input: 'Y\n', stdio: ['pipe', 'inherit', 'inherit'] });
  run('cp', ['-R', join(at, app), '/Applications/']);
  run('hdiutil', ['detach', at]);
};
const base = { linux: join(homedir(), '.config'), darwin: join(homedir(), 'Library/Application Support'), win32: process.env.APPDATA }[platform];
const config = join(base, 'studio.foliofern.desktop');
assert.ok(!existsSync(config), 'Installer tests require a disposable machine without an existing profile');
const kept = { theme: 'dark', keepRecents: true, author: 'Reviewer', units: 'in', favourites: ['merge'] };
const listed = join(root, 'crates/pdf/tests/made/writer.pdf');
const previousPage = join(root, 'crates/pdf/tests/made/report.pdf');
const portablePage = join(root, 'crates/pdf/tests/made/columns.pdf');
const originals = [listed, previousPage, portablePage].map((path) => [path, readFileSync(path)]);
const dir = platform === 'linux' ? '/usr/bin' : platform === 'darwin' ? '/Applications/QuireHut.app/Contents/MacOS' : join(process.env.LOCALAPPDATA, 'QuireHut');
const exe = platform === 'win32' ? '.exe' : '';
const cli = join(dir, `quirehut-cli${exe}`);
const app = join(dir, `QuireHut${exe}`);
const settings = () => JSON.parse(readFileSync(join(config, 'settings.json'), 'utf8'));
const history = () => (existsSync(join(config, 'history.json')) ? JSON.parse(readFileSync(join(config, 'history.json'), 'utf8')) : []);
const installMac = (served) =>
  run('bash', [join(root, 'packaging/install-mac.sh')], { env: { ...process.env, QUIREHUT_FROM: `file://${served}`, QUIREHUT_QUIET: '1' } });
const installDeb = (path) => run('sudo', ['apt-get', 'install', '-y', '--no-install-recommends', path]);
if (platform === 'linux') installDeb(await old('0.4.0', '.deb'));
else if (platform === 'darwin') image(await old('0.4.0', '.dmg'), 'QuireHut.app');
else {
  run(await old('0.4.0', '-setup.exe'), ['/S']);
  assert.ok(existsSync(join(process.env.LOCALAPPDATA, 'QuireHut', 'uninstall.exe')), 'the earlier version was not installed');
}
mkdirSync(config, { recursive: true });
writeFileSync(join(config, 'settings.json'), JSON.stringify(kept));
writeFileSync(join(config, 'recents.json'), JSON.stringify([listed]));

// Let the published program migrate the legacy list and record real visits before upgrading.
if (platform === 'linux') installDeb(await old('1.0.0', '.deb'));
else if (platform === 'darwin') installMac(dirname(await old('1.0.0', '.dmg')));
else run(await old('1.0.0', '-setup.exe'), ['/S']);
assert.equal(execFileSync(cli, ['--version'], { encoding: 'utf8' }).trim(), 'quirehut-cli 1.0.0');
close(await open(app, previousPage));
await wait(2000);
if (platform === 'linux') {
  const portable = await old('1.0.0', '.AppImage');
  run('chmod', ['+x', portable]);
  close(await open(portable, portablePage));
  await wait(2000);
}
const visits = history();
assert.ok(visits.some((entry) => entry.path === listed), 'The previous release lost the legacy list');
assert.ok(visits.some((entry) => entry.path === previousPage && entry.at > 0), 'The previous release did not record a visit');
checkProfile(kept, settings(), [], visits);
const expectedVersion = JSON.parse(readFileSync(join(root, 'apps/desktop/package.json'), 'utf8')).version;
if (platform === 'linux') {
  installDeb(file('.deb'));
} else if (platform === 'darwin') {
  // The command from the README, fed with the image that was just built.
  const served = mkdtempSync(join(tmpdir(), 'ff-serve-'));
  const data = readFileSync(file('.dmg'));
  const n = `QuireHut-${name}.dmg`;
  writeFileSync(join(served, n), data);
  writeFileSync(join(served, 'SHA256SUMS.txt'), `${'0'.repeat(64)}  ${n}\n`);
  const install = () => installMac(served);
  const info = '/Applications/QuireHut.app/Contents/Info.plist';
  const previous = readFileSync(info);
  assert.throws(install, 'a changed download was accepted');
  assert.deepEqual(readFileSync(info), previous, 'a bad download changed the installed app');
  checkProfile(kept, settings(), visits, history());
  writeFileSync(join(served, 'SHA256SUMS.txt'), `${createHash('sha256').update(data).digest('hex')}  ${n}\n`);
  install();
  // A stale release link must not replace a newer install.
  const installedVersion = () => execFileSync('plutil', ['-extract', 'CFBundleShortVersionString', 'raw', info], { encoding: 'utf8' }).trim();
  assert.equal(installedVersion(), expectedVersion, 'installer copied a different version');
  const shipped = readFileSync(info);
  run('plutil', ['-replace', 'CFBundleShortVersionString', '-string', '9999.0.0', info]);
  const newer = readFileSync(info);
  assert.throws(install, 'a downgrade was accepted');
  assert.deepEqual(readFileSync(info), newer, 'a downgrade changed the installed app');
  writeFileSync(info, shipped);
  // Once more, as an update, and once by hand as most people do it.
  install();
  run('rm', ['-rf', '/Applications/QuireHut.app']);
  image(file('.dmg'), 'QuireHut.app');
  run('codesign', ['--verify', '--deep', '--strict', '/Applications/QuireHut.app']);
  // A working disk image alone cannot prove that the separately signed update installs the same app.
  const update = mkdtempSync(join(tmpdir(), 'ff-update-'));
  run('tar', ['-xzf', file('.app.tar.gz'), '-C', update]);
  const updated = join(update, 'QuireHut.app');
  run('codesign', ['--verify', '--deep', '--strict', updated]);
  run('diff', ['-qr', updated, '/Applications/QuireHut.app']);
  if (!process.env.FF_NOTARISED) {
    const permissions = (name) =>
      execFileSync('codesign', ['-d', '--entitlements', '-', join(updated, 'Contents/MacOS', name)], { encoding: 'utf8' });
    const worker = permissions('quirehut-worker');
    assert.match(worker, /com\.apple\.security\.cs\.disable-library-validation/);
    assert.doesNotMatch(worker, /audio-input/);
    for (const helper of ['quirehut-cli', 'quirehut-tesseract', 'quirehut-ffmpeg', 'quirehut-ffprobe'])
      assert.doesNotMatch(permissions(helper), /audio-input|disable-library-validation/);
  }
  if (process.env.FF_NOTARISED) {
    // The same question a Mac asks before it opens a download.
    run('xcrun', ['stapler', 'validate', '/Applications/QuireHut.app']);
    run('spctl', ['--assess', '--type', 'execute', '--verbose', '/Applications/QuireHut.app']);
  }
  assert.equal(installedVersion(), expectedVersion, 'the disk image has a different version');
} else {
  run(file('-setup.exe'), ['/S']);
  for (let i = 0; i < 60 && !existsSync(join(dir, 'quirehut-cli.exe')); i++) await wait(1000);
  const registered = JSON.parse(execFileSync('powershell', ['-NoProfile', '-Command', String.raw`
    $app = 'HKCU:\Software\Classes\Applications\QuireHut.exe'
    @{
      command = (Get-Item "$app\shell\open\command").GetValue('')
      types = (Get-Item "$app\SupportedTypes").GetValueNames()
    } | ConvertTo-Json
  `], { encoding: 'utf8' }));
  assert.equal(registered.command, `"${app}" "%1"`);
  const config = JSON.parse(readFileSync(join(root, 'apps/desktop/src-tauri/tauri.conf.json'), 'utf8'));
  const extensions = config.bundle.fileAssociations.flatMap((type) => type.ext.map((ext) => `.${ext}`));
  assert.deepEqual(registered.types.sort(), extensions.sort());
}
console.log(readdirSync(dir).filter((f) => /quirehut/i.test(f)));
assert.equal(execFileSync(cli, ['--version'], { encoding: 'utf8' }).trim(), `quirehut-cli ${expectedVersion}`);
checkProfile(kept, settings(), visits, history());

// The engine, the worker and the fonts must all be found from the installed place.
const work = mkdtempSync(join(tmpdir(), 'ff-try-'));
const page = join(root, 'crates/pdf/tests/made/browser.pdf');
const before = readFileSync(page);
run(cli, ['inspect', page]);
run(cli, ['compress', page, '-o', work]);
run(cli, ['convert', '--to', 'png', join(root, 'docs/screenshots/home-light.webp'), '-o', work]);
// Reading a scan needs nothing but the installer: no system engine and no language files.
const scan = join(work, 'scan');
mkdirSync(scan);
run(cli, ['recognise', join(root, 'docs/screenshots/home-light.webp'), '--to', 'text', '-o', scan]);
const words = readFileSync(join(scan, readdirSync(scan)[0]), 'utf8');
assert.match(words, /PDF/, 'the words of a picture were not read');
// Video and sound need nothing but the installer either.
const media = join(work, 'media');
mkdirSync(media);
const ffmpeg = join(dir, `quirehut-ffmpeg${exe}`);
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
  const told = execFileSync(join(dir, `quirehut-ffprobe${exe}`), ['-v', 'error', '-of', 'json', '-show_streams', join(to, result)], { encoding: 'utf8' });
  const codecs = JSON.parse(told).streams.map((s) => s.codec_name);
  assert.deepEqual(codecs, [video, sound].filter(Boolean), `${format} holds ${codecs}`);
}
const made = readdirSync(work);
assert.ok(made.some((f) => f.endsWith('.pdf')) && made.some((f) => f.endsWith('.png')), `missing results: ${made}`);
assert.ok(readFileSync(page).equals(before), 'the original changed');

// The window opens and stays open.
mkdirSync(join(root, 'tried'), { recursive: true });
const shot = join(root, 'tried', `${name}.png`);
/** Ends the application, and on Linux the virtual screen around it. */
function close(child) {
  if (platform === 'linux') process.kill(-child.pid);
  else child.kill();
}
/** What a Linux computer was doing when the file did not open, and which part of the desktop held it up. */
async function why(f, a, opened) {
  const tell = (c) => console.log(execFileSync('bash', ['-c', `${c} 2>&1 || true`], { encoding: 'utf8' }));
  tell(`ls -la ${config} /dev/dri; env | grep -E 'XDG|DBUS|WEBKIT'; ps -eo pid,etimes,stat,wchan:20,cmd | grep -iE 'quirehut|webkit|portal|dbus' | cut -c1-200`);
  for (const env of [{ WEBKIT_DISABLE_DMABUF_RENDERER: '1' }, { DBUS_SESSION_BUS_ADDRESS: 'disabled:' }, { GTK_USE_PORTAL: '0', GDK_DEBUG: 'no-portals' }]) {
    const since = Date.now();
    const child = spawn(f, a, { stdio: 'inherit', detached: true, env: { ...process.env, APPIMAGE_EXTRACT_AND_RUN: '1', ...env } });
    while (Date.now() - since < 30000 && !opened(since)) await wait(500);
    console.log(env, opened(since) ? `opened after ${Date.now() - since} ms` : 'did not open');
    close(child);
    await wait(2000);
  }
}
/** Starts the application with files, waits until all are open, and leaves it alone for a while. */
async function open(app, ...files) {
  const opened = (since) => {
    const entries = history();
    return files.every((path) => entries.some((e) => e.path === path && e.at >= Math.floor(since / 1000)));
  };
  const [f, a] = platform === 'linux' ? ['xvfb-run', ['-a', app, ...files]] : [app, files];
  // Without FUSE, an AppImage unpacks itself first.
  const child = spawn(f, a, { stdio: 'inherit', detached: platform === 'linux', env: { ...process.env, APPIMAGE_EXTRACT_AND_RUN: '1' } });
  let ended = null;
  child.once('exit', (c, s) => (ended = `${c ?? s}`));
  child.once('error', (e) => (ended = e.message));
  const since = Date.now();
  while (Date.now() - since < 90000 && ended === null && !opened(since)) await wait(500);
  const took = Date.now() - since;
  if (ended === null && !opened(since) && platform === 'linux') {
    close(child);
    await why(f, a, opened);
  }
  assert.equal(ended, null, `the application ended on its own (${ended})`);
  assert.ok(opened(since), `the file was not open after ${took} ms`);
  console.log(`The file was open after ${took} ms.`);
  await wait(10000);
  assert.equal(ended, null, `the application ended on its own (${ended})`);
  return child;
}
if (platform === 'linux') {
  run('chmod', ['+x', file('.AppImage')]);
  close(await open(file('.AppImage'), page));
  await wait(2000);
  checkProfile(kept, settings(), visits, history());
}
const child = await open(app, page);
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
try {
  if (platform === 'darwin') await measureIdle(child);
  if (platform === 'win32') {
    const note = join(work, 'Second launch #1.md');
    writeFileSync(note, '# Another window\n');
    run(app, [note], { timeout: 30000 });
    for (let i = 0; i < 60 && !history().some((e) => e.path === note); i++) await wait(500);
    assert.ok(history().some((e) => e.path === note), 'The running application missed a Markdown file');
    assert.equal(child.exitCode, null, 'The first window closed');
  }
} finally {
  close(child);
}
await wait(2000);
checkProfile(kept, settings(), visits, history());
const seen = history().map((e) => e.path);
assert.ok(seen.includes(page) && seen.includes(listed), `the update lost the history: ${seen}`);
// Exercise the candidate's legacy importer too. The published app already migrated the first fixture.
const backup = mkdtempSync(join(base, 'quirehut-upgrade-'));
renameSync(config, join(backup, 'upgraded'));
try {
  mkdirSync(config);
  writeFileSync(join(config, 'settings.json'), JSON.stringify(kept));
  writeFileSync(join(config, 'recents.json'), JSON.stringify([listed]));
  const note = join(work, 'First launch #1.md');
  writeFileSync(note, '# First launch\n');
  close(await open(app, page, note));
  assert.equal(readFileSync(note, 'utf8'), '# First launch\n');
  await wait(2000);
  checkProfile(kept, settings(), [], history());
  assert.ok(history().some((entry) => entry.path === listed), 'The candidate lost the legacy list');
} finally {
  if (existsSync(config)) renameSync(config, join(backup, 'migrated'));
  renameSync(join(backup, 'upgraded'), config);
}
for (const [path, bytes] of originals) assert.ok(readFileSync(path).equals(bytes), 'An existing file changed during the upgrade');
console.log(`Updated from 0.4.0 through 1.0.0 to ${expectedVersion} with settings and history, converted, opened and stayed open.`);
process.exit(0);
