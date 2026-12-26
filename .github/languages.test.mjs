import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { languageFile } from '../scripts/languages.mjs';

const data = Buffer.from('synthetic model');
const pin = { bytes: data.length, sha: createHash('sha256').update(data).digest('hex') };

function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), 'language-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = join(dir, 'ara.traineddata');
  const waits = [];
  let count = 0;
  const get = (...responses) =>
    languageFile('ara', 'https://example.invalid/ara', file, pin, async (url, options) => {
      count++;
      assert.equal(url, 'https://example.invalid/ara');
      assert.ok(options.signal instanceof AbortSignal);
      const response = responses.shift();
      if (response instanceof Error) throw response;
      assert.ok(response, 'unexpected request');
      return response;
    }, async (ms) => waits.push(ms));
  return { file, waits, get, calls: () => count };
}

test('Arabic OCR survives a 503, a rate limit and an interrupted connection, then reuses verified bytes', async (t) => {
  const { get, waits, file, calls } = fixture(t);
  const reset = new TypeError('fetch failed', { cause: { code: 'ECONNRESET' } });
  await get(new Response(null, { status: 503 }), new Response(null, { status: 429 }), reset, new Response(data));
  assert.deepEqual(waits, [1000, 2000, 4000]);
  assert.deepEqual(readFileSync(file), data);
  await get();
  assert.equal(calls(), 4);
});

test('timeouts and server requests to wait stay within the retry budget', async (t) => {
  const { get, waits } = fixture(t);
  const timeout = new DOMException('Timed out', 'TimeoutError');
  const limited = new Response(null, { status: 429, headers: { 'Retry-After': '3600' } });
  await get(timeout, limited, new Response(data));
  assert.deepEqual(waits, [1000, 30000]);
});

test('persistent outages stop after three retries without publishing a partial file', async (t) => {
  const { get, file, calls } = fixture(t);
  await assert.rejects(get(...[500, 502, 504, 503].map((status) => new Response(null, { status }))), /ara: 503/);
  assert.equal(calls(), 4);
  assert.equal(existsSync(file), false);
  assert.equal(existsSync(file + '.part'), false);
});

test('a damaged cache is replaced only after the new model matches both pins', async (t) => {
  const { get, file, waits } = fixture(t);
  const damaged = Buffer.alloc(pin.bytes);
  writeFileSync(file, damaged);
  for (const body of [damaged, data.subarray(1), Buffer.concat([data, data])]) {
    await assert.rejects(get(new Response(body)), /differs from the published file/);
    assert.deepEqual(readFileSync(file), damaged);
  }
  await get(new Response(data));
  assert.deepEqual(readFileSync(file), data);
  assert.deepEqual(waits, []);
});

test('permanent HTTP, TLS and unknown failures are never retried', async (t) => {
  const { get, waits } = fixture(t);
  for (const status of [400, 401, 403, 404]) await assert.rejects(get(new Response(null, { status })), new RegExp('ara: ' + status));
  for (const code of ['CERT_HAS_EXPIRED', 'UNKNOWN']) {
    await assert.rejects(get(new TypeError('fetch failed', { cause: { code } })), /fetch failed/);
  }
  assert.deepEqual(waits, []);
});
