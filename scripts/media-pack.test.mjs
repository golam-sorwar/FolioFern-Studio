import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { mediaResources } from './media-pack.mjs';

test('default build has no media payload', async () => {
  assert.deepEqual(await mediaResources('unused', 'unused', undefined), {});
});

test('pin the exact local payload and reject restricted builds', { skip: process.platform !== 'linux' }, async (t) => {
  const root = mkdtempSync(join(tmpdir(), 'ff-pack-'));
  t.after(() => rmSync(root, { force: true, recursive: true }));
  const target = 'x86_64-unknown-linux-gnu';
  const dir = join(root, 'vendor/ffmpeg', target);
  mkdirSync(dir, { recursive: true });
  const sha256 = {};
  const write = (name, data) => {
    writeFileSync(join(dir, name), data, { mode: 0o700 });
    return createHash('sha256').update(data).digest('hex');
  };
  for (const name of ['LICENSES.txt', 'SOURCE.tar.gz', 'sbom.cdx.json']) sha256[name] = write(name, 'fixture');
  const fixture = (flags, license = 'LGPL-2.1-or-later') => {
    for (const name of ['ffmpeg', 'ffprobe']) {
      sha256[name] = write(name, `#!/bin/sh\necho '${name} version 1 test'\necho 'configuration: ${flags}'\n`);
    }
    const manifest = { target, version: '1', redistributionReviewed: true, license, sha256 };
    return write('manifest.json', JSON.stringify(manifest));
  };
  const load = (digest) => mediaResources(root, target, digest);
  const pin = fixture('--disable-network');
  assert.equal(Object.keys(await load(pin)).length, 6);
  await assert.rejects(load('invalid'), /digest mismatch/);
  write('ffprobe', 'changed');
  await assert.rejects(load(pin), /digest mismatch/);
  await assert.rejects(load(fixture('--disable-network --enable-nonfree')), /redistributable/);
  await assert.rejects(load(fixture('--enable-network')), /redistributable/);
  await assert.rejects(load(fixture('--disable-network --enable-gpl')), /licence/);
  assert.equal(Object.keys(await load(fixture('--disable-network --enable-gpl', 'GPL-2.0-or-later'))).length, 6);
});
