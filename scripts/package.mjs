#!/usr/bin/env node
// Builds installers for this computer: `node scripts/package.mjs [bundle,…]`.
// On a Mac, Tauri signs and notarises when the owner's keys are in the environment. See docs/signing.md.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const pins = JSON.parse(readFileSync(join(root, 'packaging/engines.json'), 'utf8'));
const app = join(root, 'apps/desktop');
const shell = join(app, 'src-tauri');
const { platform } = process;
// Match release.yml on a Mac without an Apple certificate. The installer verifies the complete bundle.
if (platform === 'darwin' && !process.env.APPLE_SIGNING_IDENTITY && !process.env.APPLE_CERTIFICATE)
  process.env.APPLE_SIGNING_IDENTITY = '-';
const run = (file, args, cwd = root) => execFileSync(file, args, { cwd, stdio: 'inherit', shell: platform === 'win32' });
const triple = /host: (\S+)/.exec(execFileSync('rustc', ['-vV'], { encoding: 'utf8' }))[1];
const exe = platform === 'win32' ? '.exe' : '';

// HEIC uses the system's libheif on Linux and the codec of the system itself elsewhere.
const heif = (process.env.FF_HEIF ?? (platform === 'linux' ? '1' : '0')) === '1';

run('node', ['scripts/setup.mjs']);
run('node', ['scripts/tesseract.mjs']);
run('node', ['scripts/models.mjs', 'bundle', join('vendor', 'models'), 'restore', 'restore-gentle']);
run('node', ['scripts/ffmpeg.mjs']);
run('node', ['scripts/notices.mjs']);

// Build paths would otherwise reveal the builder's user name through panic messages.
const cargoHome = process.env.CARGO_HOME ?? join(homedir(), '.cargo');
process.env.RUSTFLAGS = [process.env.RUSTFLAGS, `--remap-path-prefix=${root}=/app`, `--remap-path-prefix=${cargoHome}=/cargo`]
  .filter(Boolean)
  .join(' ');
mkdirSync(join(shell, 'binaries'), { recursive: true });
copyFileSync(join(root, 'vendor/tesseract', `quirehut-tesseract${exe}`), join(shell, 'binaries', `quirehut-tesseract-${triple}${exe}`));

// Beside the application, where the bundler also signs them on a Mac.
const mediaPrograms = ['quirehut-ffmpeg', 'quirehut-ffprobe'];
for (const name of mediaPrograms) copyFileSync(join(root, 'vendor/ffmpeg', name + exe), join(shell, 'binaries', `${name}-${triple}${exe}`));

// Paths in the bundle configuration are relative to src-tauri.
const top = '../../../';
const resources = {
  [`${top}THIRD_PARTY_NOTICES.md`]: 'THIRD_PARTY_NOTICES.md',
  [`${top}NOTICE`]: 'NOTICE',
  [`${top}LICENSE`]: 'LICENSE',
  [`${top}assets/fonts/LICENSE-Liberation.txt`]: 'licences/Liberation.txt',
  [`${top}assets/fonts/LICENSE-Noto.txt`]: 'licences/Noto.txt',
  [`${top}vendor/pdfium/LICENSE`]: 'engines/LICENSE-pdfium',
  [`${top}vendor/models/u2netp.onnx`]: 'engines/u2netp.onnx',
  [`${top}vendor/models/LICENCES.txt`]: 'licences/Models.txt',
  [`${top}vendor/models/restore/realesr-general-x4v3.onnx`]: 'engines/realesr-general-x4v3.onnx',
  [`${top}vendor/models/restore-gentle/realesr-general-wdn-x4v3.onnx`]: 'engines/realesr-general-wdn-x4v3.onnx',
  [`${top}vendor/tesseract/LICENSE-tesseract`]: 'engines/LICENSE-tesseract',
  [`${top}vendor/tesseract/LICENSE-leptonica`]: 'engines/LICENSE-leptonica',
  [`${top}vendor/ffmpeg/LICENSES.txt`]: 'engines/ffmpeg/LICENSES.txt',
  [`${top}vendor/ffmpeg/BUILD.txt`]: 'engines/ffmpeg/BUILD.txt',
};
for (const id of pins.languages.split(' '))
  resources[`${top}vendor/tesseract/tessdata/${id}.traineddata`] = `engines/tessdata/${id}.traineddata`;
if (platform === 'linux') resources[`${top}vendor/pdfium/lib/libpdfium.so`] = 'engines/libpdfium.so';
if (platform === 'win32') resources[`${top}vendor/pdfium/bin/pdfium.dll`] = 'engines/pdfium.dll';
const programs = ['quirehut-worker', 'quirehut-cli', 'quirehut-tesseract', ...mediaPrograms];
const bundle = { externalBin: programs.map((n) => `binaries/${n}`), resources };
if (platform === 'darwin') bundle.macOS = { frameworks: [`${top}vendor/pdfium/lib/libpdfium.dylib`] };
if (platform === 'linux' && heif) bundle.linux = { deb: { depends: ['libheif1 (>= 1.17)'] } };
const config = (name, bundle) => {
  const at = join(shell, 'binaries', name);
  writeFileSync(at, JSON.stringify({ bundle }));
  return at;
};

// All programs are compiled together, so that shared parts are compiled once. The bundler's list of
// programs comes afterwards, because the application's build looks for them before they are made.
const { externalBin, ...early } = bundle;
const packages = ['ff-worker', 'ff-cli', 'quirehut-desktop'].flatMap((p) => ['-p', p]);
const features = heif ? ['--features', 'ff-worker/heif'] : [];
run('pnpm', ['tauri', 'build', '--no-bundle', '--config', config('build.json', early), '--', '--locked', ...packages, ...features], app);
for (const name of ['quirehut-worker', 'quirehut-cli']) {
  copyFileSync(join(root, 'target/release', name + exe), join(shell, 'binaries', `${name}-${triple}${exe}`));
}

const wanted = process.argv[2] ?? { linux: 'deb,appimage', darwin: 'app,dmg', win32: 'nsis' }[platform];
const requested = wanted.split(',').map((s) => s.trim()).filter(Boolean);
// A separate dmg-only Tauri call rebuilds the app, signs every helper again and then deletes the app.
const localMac = platform === 'darwin' && !process.env.APPLE_CERTIFICATE;
if (localMac && requested.includes('dmg') && !requested.includes('app')) requested.unshift('app');
run('pnpm', ['tauri', 'bundle', '--config', config('bundle.json', bundle), '--bundles', requested.join(',')], app);
if (localMac && requested.includes('app')) {
  const identity = process.env.APPLE_SIGNING_IDENTITY || '-';
  const appBundle = join(root, 'target/release/bundle/macos/QuireHut.app');
  const macosBin = join(appBundle, 'Contents/MacOS');
  const workerEntitlements = join(shell, 'entitlements-worker.plist');
  const appEntitlements = join(shell, 'entitlements.plist');
  const signArgs = (extra, target) => ['--force', '--options', 'runtime', '--sign', identity, ...extra, target];
  // Re-sign sidecars with least-privilege entitlements (Tauri applies one plist to every executable).
  run('codesign', signArgs(identity === '-' ? ['--entitlements', workerEntitlements] : [], join(macosBin, 'quirehut-worker')));
  for (const name of ['quirehut-cli', 'quirehut-tesseract', ...mediaPrograms]) {
    run('codesign', signArgs([], join(macosBin, name)));
  }
  run('codesign', signArgs(['--entitlements', appEntitlements], appBundle));
  run('codesign', ['--verify', '--deep', '--strict', appBundle]);
  if (requested.includes('dmg')) updateImage(appBundle, identity);
}

// Keep the Finder layout and licence from Tauri. Write to a shadow so the original image stays
// intact until the complete signed app is in place and the compressed replacement is ready.
function updateImage(appBundle, identity) {
  const dir = join(root, 'target/release/bundle/dmg');
  const files = readdirSync(dir).filter((file) => file.endsWith('.dmg'));
  if (files.length !== 1) throw new Error('Expected exactly one Mac disk image.');
  const image = join(dir, files[0]);
  const work = mkdtempSync(join(dir, '.repack-'));
  const shadow = join(work, 'changes');
  const mount = join(work, 'volume');
  const result = join(work, 'signed.dmg');
  mkdirSync(mount);
  execFileSync('hdiutil', ['attach', image, '-nobrowse', '-shadow', shadow, '-mountpoint', mount], {
    input: 'Y\n',
    env: { ...process.env, PAGER: 'cat' },
    stdio: ['pipe', 'inherit', 'inherit'],
  });
  try {
    const installed = join(mount, 'QuireHut.app');
    // There is no room in the image for two copies of the larger binaries. Only the shadow changes.
    rmSync(installed, { recursive: true });
    run('ditto', [appBundle, installed]);
    run('codesign', ['--verify', '--deep', '--strict', installed]);
    run('diff', ['-qr', appBundle, installed]);
  } finally {
    run('hdiutil', ['detach', mount]);
  }
  run('hdiutil', ['convert', '-shadow', shadow, '-format', 'UDZO', '-o', result, image]);
  if (identity !== '-') run('codesign', ['--force', '--sign', identity, result]);
  renameSync(result, image);
  rmSync(work, { recursive: true });
}
