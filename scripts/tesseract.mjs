#!/usr/bin/env node
// Builds the recognition engine for the installers from its pinned source: `node scripts/tesseract.mjs`.
// The application hands it plain pixels, so no picture, archive or network library is compiled in.
// Needs CMake and a C++ compiler. The result is vendor/tesseract, with the languages listed in engines.json.
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { availableParallelism, tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const pins = JSON.parse(readFileSync(join(root, 'packaging/engines.json'), 'utf8'));
const windows = process.platform === 'win32';
const out = join(root, 'vendor/tesseract');
const engine = join(out, `quirehut-tesseract${windows ? '.exe' : ''}`);
const run = (f, a, o = {}) => execFileSync(f, a, { stdio: 'inherit', ...o });

/** Unpacks a source archive after comparing it with its recorded digest. */
function source(name, project, at) {
  const { version, sha256 } = pins[name];
  const file = join(at, `${name}.tgz`);
  run('curl', ['-fsSL', '--retry', '3', '-o', file, `https://github.com/${project}/archive/refs/tags/${version}.tar.gz`]);
  const got = createHash('sha256').update(readFileSync(file)).digest('hex');
  if (got !== sha256) throw new Error(`${name} ${version} does not match its recorded digest (got ${got}).`);
  run('tar', ['-xzf', `${name}.tgz`], { cwd: at });
  return `${name}-${version}`;
}

const mark = JSON.stringify([pins.tesseract, pins.leptonica]);
if (!existsSync(engine) || !existsSync(join(out, '.built')) || readFileSync(join(out, '.built'), 'utf8') !== mark) {
  // A short neutral folder, since parts of its name end up in messages of the engine.
  const at = join(windows ? tmpdir() : '/tmp', 'ff-engine');
  if (existsSync(at)) throw new Error(`${at} exists already. Another build may be running; remove it if not.`);
  mkdirSync(at);
  try {
    const off = (...names) => names.map((n) => `-D${n}=OFF`);
    const common = ['-DCMAKE_BUILD_TYPE=Release', `-DCMAKE_PREFIX_PATH=${join(at, 'made')}`, ...off('BUILD_SHARED_LIBS', 'SW_BUILD')];
    if (windows) common.push('-DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded', '-DCMAKE_POLICY_DEFAULT_CMP0091=NEW');
    if (process.platform === 'darwin') common.push('-DCMAKE_OSX_DEPLOYMENT_TARGET=12.0');
    const make = (dir, args, goal) => {
      run('cmake', ['-S', dir, '-B', `${dir}-build`, ...common, ...args], { cwd: at });
      run('cmake', ['--build', `${dir}-build`, '--config', 'Release', '--target', goal, '-j', String(availableParallelism())], { cwd: at });
    };
    const codecs = ['ZLIB', 'PNG', 'GIF', 'JPEG', 'TIFF', 'WEBP', 'OPENJPEG'].map((c) => `ENABLE_${c}`);
    make(source('leptonica', 'DanBloomberg/leptonica', at), [`-DCMAKE_INSTALL_PREFIX=${join(at, 'made')}`, ...off('BUILD_PROG', ...codecs)], 'install');
    const link = process.platform === 'linux' ? ['-DCMAKE_EXE_LINKER_FLAGS=-static-libstdc++ -static-libgcc -s'] : [];
    const without = ['DISABLE_ARCHIVE', 'DISABLE_CURL', 'DISABLE_TIFF', 'GRAPHICS_DISABLED'].map((d) => `-D${d}=ON`);
    const dir = source('tesseract', 'tesseract-ocr/tesseract', at);
    if (windows) without.push('-DWIN32_MT_BUILD=ON');
    make(dir, [...without, ...link, ...off('BUILD_TRAINING_TOOLS', 'BUILD_TESTS', 'OPENMP_BUILD', 'ENABLE_LTO')], 'tesseract');
    rmSync(out, { recursive: true, force: true });
    mkdirSync(out, { recursive: true });
    const made = ['bin/tesseract', 'bin/tesseract.exe', 'bin/Release/tesseract.exe'].map((f) => join(at, `${dir}-build`, f));
    copyFileSync(
      made.find((f) => existsSync(f)),
      engine,
    );
    copyFileSync(join(at, dir, 'LICENSE'), join(out, 'LICENSE-tesseract'));
    copyFileSync(join(at, `leptonica-${pins.leptonica.version}`, 'leptonica-license.txt'), join(out, 'LICENSE-leptonica'));
    writeFileSync(join(out, '.built'), mark);
  } finally {
    rmSync(at, { recursive: true, force: true });
  }
}
run('node', [join(root, 'scripts/languages.mjs'), 'bundle', 'fast', join(out, 'tessdata'), ...pins.languages.split(' ')]);
run(engine, ['--version']);
