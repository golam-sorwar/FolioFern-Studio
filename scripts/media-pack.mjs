// Optional local pack. Verify the independently supplied digest before trusting or running anything.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream, lstatSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

async function verify(file, expected) {
  const stat = lstatSync(file);
  if (!stat.isFile() || !stat.size) throw new Error(`Expected a non-empty regular file: ${file}`);
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  if (hash.digest('hex') !== expected) throw new Error(`Media pack digest mismatch: ${file}`);
}

export async function mediaResources(root, triple, digest) {
  if (digest === undefined) return {};
  const from = `vendor/ffmpeg/${triple}`;
  const dir = join(root, from);
  const manifest = join(dir, 'manifest.json');
  await verify(manifest, digest);
  const pack = JSON.parse(readFileSync(manifest, 'utf8'));
  if (pack.target !== triple || pack.redistributionReviewed !== true || !pack.version) {
    throw new Error('Review the media pack for this build target. See docs/media-pack.md.');
  }
  const suffix = process.platform === 'win32' ? '.exe' : '';
  const programs = ['ffmpeg', 'ffprobe'];
  const files = [...programs.map((n) => n + suffix), 'LICENSES.txt', 'SOURCE.tar.gz', 'sbom.cdx.json'];
  for (const file of files) await verify(join(dir, file), pack.sha256[file]);

  let config;
  for (const program of programs) {
    const path = join(dir, program + suffix);
    if (process.platform === 'darwin') execFileSync('/usr/bin/codesign', ['--verify', '--strict', path]);
    const version = execFileSync(path, ['-version'], { encoding: 'utf8', timeout: 15000 });
    const flags = /^configuration:\s*(.+)$/m.exec(version)?.[1];
    if (!version.startsWith(`${program} version ${pack.version} `) || !flags || (config && flags !== config)) {
      throw new Error('FFmpeg and FFprobe must share the reviewed version and build configuration.');
    }
    config = flags;
    const options = new Set(flags.split(/\s+/));
    if (options.has('--enable-nonfree') || options.has('--enable-shared') ||
        options.has('--enable-network') || !options.has('--disable-network')) {
      throw new Error('Require redistributable standalone FFmpeg tools built with --disable-network.');
    }
    const family = options.has('--enable-gpl') ? 'GPL' : 'LGPL';
    const level = options.has('--enable-version3') ? '3.0' : family === 'GPL' ? '2.0' : '2.1';
    if (pack.license !== `${family}-${level}-or-later`) throw new Error('Check the FFmpeg licence and configure flags.');
  }
  return Object.fromEntries([...files, 'manifest.json'].map((file) => [
    `../../../${from}/${file}`, `engines/ffmpeg/${file}`,
  ]));
}
