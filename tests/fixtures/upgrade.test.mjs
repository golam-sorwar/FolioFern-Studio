import { test } from 'node:test';
import { rejects, throws } from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { checkProfile, manifests, verifyInstaller } from './upgrade.mjs';

const digest = (data) => createHash('sha256').update(data).digest('hex');
test('only the exact previous installer from the pinned checksum list can run', async () => {
  const file = 'QuireHut-linux-x64.deb';
  const data = Buffer.from('synthetic package');
  const line = `${digest(data)}  ${file}\n`;
  await verifyInstaller(file, [data.subarray(0, 3), data.subarray(3)], line, digest(line));
  for (const manifest of Object.values(manifests)) await rejects(verifyInstaller(file, [data], line, manifest));
  for (const sums of [line + line, line.trim() + '.sig\n', line.replace('  ', ' ')])
    await rejects(verifyInstaller(file, [data], sums, digest(sums)));
  await rejects(verifyInstaller(file, [data.subarray(0, -1)], line, digest(line)));
});

test('new settings and visits can be added without losing old settings or history', () => {
  const settings = { theme: 'dark', keepRecents: true };
  const entry = { id: 'one', path: 'example.pdf', at: 100, what: 'opened' };
  const another = { ...entry, path: 'another.pdf', id: 'two' };
  checkProfile(settings, { ...settings, motion: 'system' }, [entry], [another, entry]);
  for (const changed of [{}, { ...settings, keepRecents: false }])
    throws(() => checkProfile(settings, changed, [entry], [entry]));
  for (const changed of [[], [entry, entry], [{ ...entry, at: 0 }], [{ ...entry, id: 'other' }]])
    throws(() => checkProfile(settings, settings, [entry], changed));
});
