import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';

// Pin the published lists. An earlier installer will run with installation privileges.
export const manifests = {
  '0.4.0': '026a10084d5b17004cca921168cb23a7680ecd667d296c0f9999b6009f355e33',
  '1.0.0': '5f7beab8072f1a0ee931194859a3639071b377355b61c11526f75a2bdabb9aee',
};

export async function verifyInstaller(name, data, sums, expected) {
  assert.equal(createHash('sha256').update(sums).digest('hex'), expected, 'The published checksum list changed');
  const rows = sums.toString().split(/\r?\n/).filter((line) => line.slice(66) === name);
  const hash = createHash('sha256');
  for await (const chunk of data) hash.update(chunk);
  assert.deepEqual(rows, [`${hash.digest('hex')}  ${name}`], `${name} is not the published file`);
}

export function checkProfile(kept, current, previous, history) {
  for (const [key, value] of Object.entries(kept)) assert.deepEqual(current[key], value, `The update lost the setting ${key}`);
  for (const item of previous) {
    const matches = history.filter((entry) => entry.id === item.id);
    assert.deepEqual(matches, [item], 'The update changed an existing history entry');
  }
}
