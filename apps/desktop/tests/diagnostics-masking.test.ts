import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import { inspectHar, isSecretEnvValue, maskLogLine } from '@/lib/devtools';
import { maskWithCustomKeys, maskedEventJson, maskedMessage, parseLogEntries } from '@/lib/devtools/diagnostics';
import DiagnosticsWorkspace from '@/components/devtools/DiagnosticsWorkspace.vue';

const mockBridge = vi.hoisted(() => ({
  calls: [] as [string, any][],
  copied: [] as string[],
  logPages: [] as any[],
}));

vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string, args: any) => {
    mockBridge.calls.push([name, args]);
    if (name === 'pickSave') return Promise.resolve({ grant: 'save-grant' });
    if (name === 'pickFiles') {
      return Promise.resolve([{ handle: 'log-h1', name: 'app.log', bytes: 100, revision: '1' }]);
    }
    if (name === 'runTool' && args?.kind === 'devtools.logPage') {
      const next = mockBridge.logPages.shift();
      return Promise.resolve(next ?? { text: '', encoding: 'utf-8', next: 0, total: 0, lines: 0 });
    }
    if (name === 'runTool' && args?.kind === 'devtools.save') {
      return Promise.resolve({ bytes: args.params.content.length });
    }
    return Promise.resolve(null);
  },
}));

vi.mock('@/lib/clipboard', () => ({
  copyText: (text: string) => {
    mockBridge.copied.push(text);
    return Promise.resolve(true);
  },
}));

afterEach(() => {
  mockBridge.calls.length = 0;
  mockBridge.copied.length = 0;
  mockBridge.logPages.length = 0;
});

describe('R1: custom secret masking in logs and masked event JSON', () => {
  it('masks a custom key with a short ordinary value in a JSON log line', () => {
    const raw = '{"level":"ERROR","Depot":"blue door"}';
    const events = parseLogEntries(raw, ['Depot']);
    expect(events).toHaveLength(1);

    const out = maskedEventJson(events[0]!, ['Depot']);
    expect(out).not.toContain('blue door');

    const parsed = JSON.parse(out) as { message: string; raw: string[] };
    expect(parsed.message).not.toContain('blue door');
    expect(parsed.raw[0]).not.toContain('blue door');
    expect(JSON.parse(parsed.raw[0]!)).toEqual({
      level: 'ERROR',
      Depot: '•••••••• (masked)',
    });
  });

  it('masks case variants, spacing around colon, and single-quoted keys', () => {
    for (const line of [
      '{"level":"ERROR","depot":"blue door"}',
      '{"level":"ERROR","DEPOT":"blue door"}',
      '{"level":"ERROR","DePoT" : "blue door"}',
      "{'level':'ERROR','Depot': 'blue door'}",
    ]) {
      const masked = maskWithCustomKeys(line, ['Depot']);
      expect(masked, line).not.toContain('blue door');
      expect(masked, line).toContain('ERROR');
    }
  });

  it('masks unicode-escaped JSON keys matching a custom secret key', () => {
    const masked = maskWithCustomKeys('{"level":"ERROR","\\u0044epot":"blue door","ok":true}', ['Depot']);
    expect(masked).not.toContain('blue door');
    expect(JSON.parse(masked)).toMatchObject({ level: 'ERROR', ok: true });
  });

  it('handles escaped quotes and trailing escaped backslashes inside values', () => {
    const line1 = '{"level":"ERROR","Depot":"blue \\"door\\"","note":"keep"}';
    const masked1 = maskWithCustomKeys(line1, ['Depot']);
    expect(masked1).not.toContain('blue');
    expect(masked1).not.toContain('door');
    expect(JSON.parse(masked1)).toEqual({
      level: 'ERROR',
      Depot: '•••••••• (masked)',
      note: 'keep',
    });

    const line2 = '{"Depot":"trail\\\\","note":"keep"}';
    const masked2 = maskWithCustomKeys(line2, ['Depot']);
    expect(masked2).not.toContain('trail');
    expect(JSON.parse(masked2)).toEqual({
      Depot: '•••••••• (masked)',
      note: 'keep',
    });
  });

  it('masks nested objects, arrays, and repeated keys without breaking JSON or losing large integers', () => {
    const nested =
      '{"id":9007199254740993,"delta":-0,"ctx":{"Depot":"secret one","ok":1},' +
      '"Depot":{"user":"alice","pin":42},"Depot":["blue","door",99],' +
      '"items":[{"Depot":"first"},{"Depot":"second","keep":"yes"}]}';
    const masked = maskWithCustomKeys(nested, ['Depot']);
    for (const secret of ['secret one', 'alice', 'blue', 'door', 'first', 'second']) {
      expect(masked).not.toContain(secret);
    }
    expect(masked).toContain('9007199254740993');
    expect(masked).toContain('-0');
    expect(masked).toContain('"keep":"yes"');
    expect(masked).toContain('"ok":1');
    expect(() => JSON.parse(masked)).not.toThrow();
  });

  it('masks custom secrets inside embedded JSON and key=value messages while preserving large integers', () => {
    const raw = '{"level":"ERROR","id":9007199254740993,"message":"{\\"Depot\\":\\"blue door\\",\\"ok\\":true}"}';
    const events = parseLogEntries(raw, ['Depot']);
    const out = maskedEventJson(events[0]!, ['Depot']);
    expect(out).not.toContain('blue door');
    expect(out).toContain('9007199254740993');

    const kv = '{"level":"ERROR","id":9007199254740993,"message":"Depot=blue door"}';
    const kvOut = maskedEventJson(parseLogEntries(kv, ['Depot'])[0]!, ['Depot']);
    expect(kvOut).not.toContain('Depot=blue');
    expect(kvOut).toContain('9007199254740993');
  });

  it('masks malformed and truncated JSON lines', () => {
    const cases = [
      '{"level":"ERROR","Depot":"blue door',
      '{"Depot":"blue \\"door',
      '{"Depot":["blue","door',
      '{"Depot":{"a":"blue","b":"door"',
      '{"Depot":"first","ok":1,"Depot":"second',
      '2026-01-15T10:00:00Z ERROR {"Depot":"blue door","id":9007199254740993}',
    ];
    for (const line of cases) {
      const masked = maskWithCustomKeys(line, ['Depot']);
      expect(masked, line).not.toContain('blue');
      expect(masked, line).not.toContain('door');
      expect(masked, line).not.toContain('first');
      expect(masked, line).not.toContain('second');
    }
    expect(maskWithCustomKeys('2026-01-15T10:00:00Z ERROR {"Depot":"blue door","id":9007199254740993}', ['Depot'])).toContain(
      '9007199254740993',
    );
  });

  it('masks plain key=value, key: value, and multiline quoted values', () => {
    expect(maskWithCustomKeys('Depot=blue next=ok', ['Depot'])).toBe('Depot=•••••••• (masked) next=ok');
    expect(maskWithCustomKeys('Depot="blue door" next=ok', ['Depot'])).toBe('Depot=•••••••• (masked) next=ok');
    expect(maskWithCustomKeys("Depot='blue door' next=ok", ['Depot'])).toBe('Depot=•••••••• (masked) next=ok');
    expect(maskWithCustomKeys('Depot: "blue \\"door\\"" next=ok', ['Depot'])).toBe('Depot: •••••••• (masked) next=ok');
    expect(maskWithCustomKeys('Depot="line 1\nline 2" next=ok', ['Depot'])).toBe('Depot=•••••••• (masked) next=ok');
    expect(maskWithCustomKeys('Depot = "unterminated secret', ['Depot'])).toBe('Depot = •••••••• (masked)');
  });

  it('handles custom keys containing punctuation and regex metacharacters', () => {
    const keys = ['x.secret[0]', 'auth+token', 'depot(main)', 'a$b^c', 'foo/bar'];
    for (const key of keys) {
      const jsonLine = `{"${key}":"blue door","keep":"ok"}`;
      expect(maskWithCustomKeys(jsonLine, keys), jsonLine).not.toContain('blue door');
      expect(maskWithCustomKeys(jsonLine, keys), jsonLine).toContain('"keep":"ok"');

      const kvLine = `${key}=blue_door keep=ok`;
      expect(maskWithCustomKeys(kvLine, keys), kvLine).not.toContain('blue_door');
      // A name that is itself suspicious may hide more of the line than its value.
      if (!key.includes('secret')) expect(maskWithCustomKeys(kvLine, keys), kvLine).toContain('keep=ok');
    }
  });

  it('does not corrupt unrelated words that merely contain the custom key as a suffix', () => {
    const line = 'spinning=fast opinion: good Depot=secret';
    const masked = maskWithCustomKeys(line, ['pin', 'Depot']);
    expect(masked).toContain('spinning=fast');
    expect(masked).toContain('opinion: good');
    expect(masked).not.toContain('secret');
  });

  it('keeps built-in secret masking active alongside custom keys and respects reveal', () => {
    const line = '{"level":"ERROR","Depot":"blue door","token":"sk_test_example_9988"}';
    const masked = maskWithCustomKeys(line, ['Depot'], false);
    expect(masked).not.toContain('blue door');
    expect(masked).not.toContain('sk_test_example_9988');
    expect(maskWithCustomKeys(line, ['Depot'], true)).toBe(line);
  });

  it('preserves large numeric IDs in raw output while masking numeric values under a custom key', () => {
    const line = '{"id":9007199254740993,"Depot":9007199254740995}';
    const masked = maskWithCustomKeys(line, ['Depot']);
    expect(masked).toContain('9007199254740993');
    expect(masked).not.toContain('9007199254740995');
  });

  it('keeps custom secrets masked across preview, copy, masked JSON, save, reveal toggle, and mode switches', async () => {
    const w = mount(DiagnosticsWorkspace, { props: { activeMode: 'logs' } });
    await w.get('#u05-logs').setValue('{"level":"ERROR","Depot":"blue door","id":9007199254740993}');
    await w
      .findAll('button')
      .find((b) => b.text().includes('Options'))!
      .trigger('click');
    await w.get('input[placeholder="X_CUSTOM_TOKEN, MY_KEY"]').setValue('Depot');
    await nextTick();

    // Preview is masked by default.
    expect(w.get('[data-testid="preview-output"]').text()).not.toContain('blue door');
    expect(w.get('[data-testid="preview-output"]').text()).toContain('9007199254740993');

    // Temporary reveal shows the secret locally, while Copy, masked JSON, and Save stay masked.
    await w.get('[data-testid="env-reveal-checkbox"]').setValue(true);
    expect(w.get('[data-testid="preview-output"]').text()).toContain('blue door');

    await w.get('[data-testid="copy-output-btn"]').trigger('click');
    await w
      .findAll('button')
      .find((b) => b.text() === 'Copy masked JSON')!
      .trigger('click');
    await w.get('[data-testid="save-output-btn"]').trigger('click');
    await flushPromises();

    expect(mockBridge.copied).toHaveLength(2);
    for (const text of mockBridge.copied) {
      expect(text).not.toContain('blue door');
      expect(text).toContain('9007199254740993');
    }
    const saveCall = mockBridge.calls.find(([name, args]) => name === 'runTool' && args?.kind === 'devtools.save');
    expect(saveCall?.[1].params.content).not.toContain('blue door');
    expect(saveCall?.[1].params.content).toContain('9007199254740993');

    // Switching modes conceals local reveal.
    await w.setProps({ activeMode: 'env-compare' });
    await nextTick();
    expect((w.vm as any).revealSecrets).toBe(false);
    await w.setProps({ activeMode: 'logs' });
    await nextTick();
    expect(w.get('[data-testid="preview-output"]').text()).not.toContain('blue door');
    w.unmount();
  });

  it('masks custom secrets in full-file report export and aborts if the file size changes mid-scan', async () => {
    const w = mount(DiagnosticsWorkspace, { props: { activeMode: 'logs' } });
    await w
      .findAll('button')
      .find((b) => b.text().includes('Options'))!
      .trigger('click');
    await w.get('input[placeholder="X_CUSTOM_TOKEN, MY_KEY"]').setValue('Depot');

    const p1 = '{"level":"ERROR","Depot":"blue door","id":9007199254740993}\n';
    const p2 = '{"level":"INFO","Depot":"red door"}\n';
    mockBridge.logPages.push(
      { text: p1, encoding: 'utf-8', next: p1.length, total: p1.length + p2.length, lines: 1 },
      { text: p1, encoding: 'utf-8', next: p1.length, total: p1.length + p2.length, lines: 1 },
      { text: p2, encoding: 'utf-8', next: p1.length + p2.length, total: p1.length + p2.length, lines: 1 },
    );

    await w.get('button[aria-label="Open"]').trigger('click');
    await flushPromises();
    await w
      .findAll('button')
      .find((b) => b.text() === 'Save all matches…')!
      .trigger('click');
    await flushPromises();

    const saveCall = mockBridge.calls.find(([name, args]) => name === 'runTool' && args?.kind === 'devtools.save');
    expect(saveCall?.[1].params.content).not.toContain('blue door');
    expect(saveCall?.[1].params.content).not.toContain('red door');
    expect(saveCall?.[1].params.content).toContain('9007199254740993');

    // File replacement changing total size must abort cleanly without saving.
    mockBridge.calls.length = 0;
    mockBridge.logPages.push({ text: p2, encoding: 'utf-8', next: p2.length, total: p2.length + 99, lines: 1 });
    await w
      .findAll('button')
      .find((b) => b.text() === 'Next section')!
      .trigger('click');
    await flushPromises();

    expect(w.get('[data-testid="devtools-status"]').text()).toContain('file changed');
    expect(mockBridge.calls.some(([name, args]) => name === 'runTool' && args?.kind === 'devtools.save')).toBe(false);
    w.unmount();
  });

  it('masks built-in secret keys in JSON log lines without wiping compact non-secret JSON or large integers', () => {
    for (const line of [
      '{"level":"ERROR","password":"blue door"}',
      '{"level":"ERROR","api_key":"blue door"}',
      '{"level":"ERROR","password":"blue \\"door\\""}',
      '{"level":"ERROR","nested":{"password":"blue door"}}',
    ]) {
      const masked = maskLogLine(line, false);
      expect(masked, line).not.toContain('blue');
      expect(masked, line).not.toContain('door');
      expect(() => JSON.parse(masked)).not.toThrow();
    }

    const safeLine = '{"id":9007199254740993,"level":"INFO","ok":true}';
    expect(maskLogLine(safeLine, false)).toBe(safeLine);

    const opaqueLine = '{"level":"ERROR","note":"aB3dE6fG9hI2jK5lM8nO1pQ4"}';
    const maskedOpaque = maskLogLine(opaqueLine, false);
    expect(maskedOpaque).not.toContain('aB3dE6fG9hI2jK5lM8nO1pQ4');
    expect(JSON.parse(maskedOpaque)).toEqual({ level: 'ERROR', note: '•••••••• (masked)' });
  });

  it('never lets prose apostrophes, two-apostrophe spans, or unclosed quotes bypass masking', () => {
    const customCases = [
      "2026-01-15 ERROR User's request failed Depot=blue_door",
      '2026-01-15 ERROR Can\'t connect {"Depot":"blue door"}',
      'Can\'t reach {"Depot":"blue door"} because it\'s down',
      "Can't open Depot=blue_door because it's down",
      'ERROR msg="oops Depot=blue_door',
      '{"msg":\'{"Depot":"blue door"}\'}',
    ];
    for (const line of customCases) {
      const masked = maskWithCustomKeys(line, ['Depot']);
      expect(masked, line).not.toContain('blue');
      expect(masked, line).not.toContain('door');
    }

    const builtinCases = [
      '2026-01-15 ERROR Can\'t connect {"password":"blue door"}',
      'Can\'t reach {"password":"blue door"} because it\'s down',
      'ERROR msg="oops {"api_key":"blue door"}',
    ];
    for (const line of builtinCases) {
      const masked = maskLogLine(line, false);
      expect(masked, line).not.toContain('blue');
      expect(masked, line).not.toContain('door');
    }
  });

  it('masks built-in secret keys inside JSON-escaped embedded strings and preserves valid JSON', () => {
    const embeddedCases = [
      '{"level":"ERROR","message":"{\\"password\\":\\"blue door\\"}"}',
      '{"level":"ERROR","message":"{\\"api_key\\":\\"blue door\\"}"}',
      '{"arr":["{\\"password\\":\\"blue door\\"}"]}',
      '{"msg":"password=\\"blue door\\" ok"}',
    ];
    for (const line of embeddedCases) {
      const masked = maskLogLine(line, false);
      expect(masked, line).not.toContain('blue');
      expect(masked, line).not.toContain('door');
      expect(() => JSON.parse(masked), masked).not.toThrow();

      const ev = parseLogEntries(line)[0]!;
      const evJson = maskedEventJson(ev);
      expect(evJson, line).not.toContain('blue');
      expect(evJson, line).not.toContain('door');
    }

    const escapedSingle = "{ '\\u0070assword': 'blue door' }";
    expect(maskLogLine(escapedSingle, false)).not.toContain('blue door');
  });

  it('follows JSON inside JSON however often it was wrapped', () => {
    const wrap = (inner: string) => {
      for (let k = 0; k < 10; k += 1) inner = JSON.stringify({ m: inner });
      return inner;
    };
    const plain = wrap('{"a":"hello world"}');
    expect(maskLogLine(plain)).toBe(plain);
    expect(maskLogLine(wrap('{"password":"blue door"}'))).not.toContain('blue');
    expect(maskWithCustomKeys(wrap('Depot=blue_door'), ['Depot'])).not.toContain('blue');
  });

  it('answers quickly for one very long line, whole, cut off or broken', () => {
    const n = 100_000;
    const fill = (piece: string) => piece.repeat(n / piece.length);
    for (const line of [
      `{"message":"${fill('{\\"a\\":\\"b\\"},')}`,
      '{"a":'.repeat(n / 6) + '1' + '}'.repeat(n / 6),
      fill('{"a":'),
      fill('{"'),
      fill('\\'),
      fill('\\\\"'),
      fill('password="'),
      fill(' :'),
      fill('a'),
    ]) {
      const start = performance.now();
      maskWithCustomKeys(line, ['Depot']);
      expect(performance.now() - start, line.slice(0, 20)).toBeLessThan(4000);
    }
  });

  it('hides JSON that is nested too deeply to follow', () => {
    const deep = '{"a":'.repeat(400) + '{"password":"blue door"}' + '}'.repeat(400);
    expect(maskLogLine(deep)).toBe('•••••••• (masked)');
  });

  it('judges what is inside braces and quotes in lines that are not JSON', () => {
    const opaque = 'aB3dE6fG9hI2jK5lM8nO1pQ4';
    for (const line of [
      `ERROR Upload{user=7, ref=${opaque}}`,
      `config: {ref: ${opaque}}`,
      `{"level":"ERROR","ref":${opaque}}`,
      `{"level":"ERROR","ref":"${opaque}`,
    ]) {
      expect(maskLogLine(line), line).not.toContain(opaque);
    }
    for (const value of [`{${opaque}}`, 'aB3dE6fG9h"I2jK5lM8nO1pQ4', `'${opaque}'`])
      expect(isSecretEnvValue(value), value).toBe(true);
  });

  it('hides the whole credential after a hidden name, not only its first word', () => {
    for (const [line, rest] of [
      ['Depot: Bearer abc123def', 'abc123def'],
      ['Depot=Basic dXNlcjpwYXNz', 'dXNlcjpwYXNz'],
      ['Depot: password is hunter2', 'hunter2'],
      ['Depot = -----BEGIN KEY----- abcd -----END KEY-----', 'abcd'],
      ["'Authorization': Bearer abc123def", 'abc123def'],
      ['"authorization"=Basic dXNlcjpwYXNz', 'dXNlcjpwYXNz'],
      ['\'api_key\'=\\"Bearer blue_door\\"', 'blue_door'],
      ['password=\\"blue door\\" ok', 'door'],
    ] as const) {
      expect(maskWithCustomKeys(line, ['Depot']), line).not.toContain(rest);
    }
  });

  it('masks escaped names in a line that was cut off or holds raw control characters', () => {
    for (const key of ['password', 'Depot']) {
      for (const line of [
        `{"level":"ERROR","message":"{\\"${key}\\":\\"blue door\\"`,
        `msg={\\"${key}\\":\\"blue door\\"}`,
        `{"message":"\t\u001b[31m{\\"${key}\\":\\"blue door\\"}"}`,
        `{"message":"{\\"m\\":\\"{\\\\\\"${key}\\\\\\":\\\\\\"blue door\\\\\\"}`,
      ]) {
        const masked = maskWithCustomKeys(line, ['Depot']);
        expect(masked, line).not.toContain('blue');
        expect(masked, line).not.toContain('door');
      }
    }
  });

  it('masks a hidden name inside quotes, as a JSON name and at the end of a longer name', () => {
    for (const line of [
      '"Depot=blue_door": not found',
      '{"Depot=blue_door":1}',
      'db_Depot=blue_door',
      'myDepot=blue_door',
      '{"db_Depot":"blue_door"}',
      'Depot={"a":"blue_door"} ok',
    ]) {
      expect(maskWithCustomKeys(line, ['Depot']), line).not.toContain('blue_door');
    }
  });

  it('masks fields that a masked event takes out of the line by their own names', () => {
    const event = (line: string) => parseLogEntries(line)[0]!;
    const token = JSON.parse(maskedEventJson(event('{"ts":"sk_live_example_9988","message":"x"}'))) as { timestamp: string };
    expect(token.timestamp).toBe('•••••••• (masked)');
    const line = '{"time":"2026-01-15T10:20:01Z","message":"blue door"}';
    expect(maskedEventJson(event(line), ['time'])).not.toContain('2026-01-15');
    expect(maskedEventJson(event(line), ['message'])).not.toContain('blue door');
    expect(maskedEventJson(event(line))).toContain('blue door');
  });

  it('preserves ISO-8601 timestamps in plain, JSON, env, and HAR diagnostics without over-redacting', () => {
    const cleanLines = [
      '2026-01-15T10:20:01Z INFO Server started on port 8080',
      '{"timestamp":"2026-01-15T10:20:01Z","level":"INFO","message":"ok"}',
      '2026-01-15T10:20:01.123+05:30 WARN retry=2',
      '2026-01-15T10:20:01.456789-04:00 ERROR failed',
      '2026-01-15 10:20:01Z INFO started',
      '2026-09-18T14:37:56.8294135Z INFO high entropy fractional timestamp',
      '[2026-09-18T14:37:56.8294135Z] INFO bracketed timestamp',
      'level=info timestamp=2026-01-15T10:20:01Z msg="ok"',
    ];
    for (const line of cleanLines) {
      expect(maskLogLine(line, false), line).toBe(line);
      expect(maskWithCustomKeys(line, ['Depot'], false), line).toBe(line);
    }

    const ev = parseLogEntries('{"timestamp":"2026-01-15T10:20:01Z","level":"INFO","message":"ok"}')[0]!;
    const evOut = JSON.parse(maskedEventJson(ev)) as { timestamp: string; raw: string[] };
    expect(evOut.timestamp).toBe('2026-01-15T10:20:01Z');
    expect(evOut.raw[0]).toBe('{"timestamp":"2026-01-15T10:20:01Z","level":"INFO","message":"ok"}');

    expect(isSecretEnvValue('2026-01-15T10:20:01Z')).toBe(false);
    expect(isSecretEnvValue('2026-01-15T10:20:01.123+05:30')).toBe(false);
    expect(isSecretEnvValue('2026-09-18T14:37:56.8294135Z')).toBe(false);

    const har = inspectHar(
      JSON.stringify({
        log: {
          entries: [
            {
              request: {
                method: 'GET',
                url: 'https://example.test/api',
                headers: [{ name: 'X-Timestamp', value: '2026-01-15T10:20:01Z' }],
              },
              response: {
                status: 200,
                headers: [],
                content: { text: '{"timestamp":"2026-01-15T10:20:01Z","ok":true}' },
              },
            },
          ],
        },
      }),
      { revealBodies: true },
    );
    expect(har.ok).toBe(true);
    expect(har.entries[0]?.requestHeaders[0]).toEqual({
      name: 'X-Timestamp',
      value: '2026-01-15T10:20:01Z',
      masked: false,
    });
    expect(har.entries[0]?.responseBody).toBe('{"timestamp":"2026-01-15T10:20:01Z","ok":true}');
  });

  it('still masks built-in, custom, and timestamp-prefixed secrets alongside ISO-8601 timestamps', () => {
    const pwdLine = maskLogLine('2026-01-15T10:20:01Z ERROR password=blue_door', false);
    expect(pwdLine).toBe('2026-01-15T10:20:01Z ERROR password=•••••••• (masked)');

    const customLine = maskWithCustomKeys('2026-01-15T10:20:01Z {"Depot":"blue door"}', ['Depot'], false);
    expect(customLine).toBe('2026-01-15T10:20:01Z {"Depot":"•••••••• (masked)"}');

    const jsonLine = maskLogLine('{"timestamp":"2026-01-15T10:20:01Z","password":"blue door"}', false);
    expect(jsonLine).toBe('{"timestamp":"2026-01-15T10:20:01Z","password":"•••••••• (masked)"}');

    const bigIntLine = maskLogLine('2026-01-15T10:20:01.123+05:30 {"id":9007199254740993,"token":"sk_live_example_1234"}', false);
    expect(bigIntLine).toContain('2026-01-15T10:20:01.123+05:30');
    expect(bigIntLine).toContain('9007199254740993');
    expect(bigIntLine).not.toContain('sk_live_example_1234');

    const prefixedSecrets: [string, string][] = [
      ['2026-01-15T10_sk_live_example_9988 INFO bad', 'sk_live_example_9988'],
      ['2026-01-15T10_aB3dE6fG9hI2jK5lM8nO1pQ4 INFO bad', 'aB3dE6fG9hI2jK5lM8nO1pQ4'],
      ['2026-01-15T10:20:01Z-S3cr3tValue09_2mX5 INFO bad', 'S3cr3tValue09_2mX5'],
      ['2026-01-15T10:aB3dE6fG9hI2jK5lM8nO1pQ4 INFO bad', 'aB3dE6fG9hI2jK5lM8nO1pQ4'],
      ['2026-01-15T10:20:01Z:password=blue_door', 'blue_door'],
      ['password=2026-01-15T10:20:01Z INFO bad', '2026-01-15T10:20:01Z'],
      ['{"password":"2026-01-15T10:20:01Z"}', '2026-01-15T10:20:01Z'],
    ];
    for (const [line, secret] of prefixedSecrets) {
      expect(maskLogLine(line, false), line).not.toContain(secret);
    }
  });

  it('never lets a bullet substring bypass secret masking in JSON, custom keys, or plain lines', () => {
    const nestedObj = '{"credentials":{"card":"••••4242","token":"sk_live_example_9988"}}';
    const maskedObj = maskLogLine(nestedObj, false);
    expect(maskedObj).not.toContain('sk_live_example_9988');
    expect(JSON.parse(maskedObj)).toEqual({ credentials: '•••••••• (masked)' });

    const customBullet = '{"Depot":"••••blue_door"}';
    const maskedCustom = maskWithCustomKeys(customBullet, ['Depot'], false);
    expect(maskedCustom).not.toContain('blue_door');
    expect(JSON.parse(maskedCustom)).toEqual({ Depot: '•••••••• (masked)' });

    const plainBullet = 'password=••••hunter2';
    expect(maskLogLine(plainBullet, false)).not.toContain('hunter2');

    const suffixAfterPlaceholder = 'password="•••••••• (masked) real_secret_99"';
    expect(maskLogLine(suffixAfterPlaceholder, false)).not.toContain('real_secret_99');

    const unclosedBullet = '{"password":"••••x';
    expect(maskLogLine(unclosedBullet, false)).not.toContain('••••x');
    const unclosedEscaped = '{"password":\\"••••xy';
    expect(maskLogLine(unclosedEscaped, false)).not.toContain('••••xy');
  });

  it('never throws when masking a JSON message containing private-use sentinel characters and a secret', () => {
    const raw = '{"level":"ERROR","message":"\uE000 aB3dE6fG9hI2jK5lM8nO1pQ4"}';
    const ev = parseLogEntries(raw)[0]!;
    expect(() => maskedMessage(ev, [])).not.toThrow();
    expect(maskedMessage(ev, [])).not.toContain('aB3dE6fG9hI2jK5lM8nO1pQ4');
    expect(() => maskedEventJson(ev, [])).not.toThrow();
    expect(maskedEventJson(ev, [])).not.toContain('aB3dE6fG9hI2jK5lM8nO1pQ4');
  });
});
