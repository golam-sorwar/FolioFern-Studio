import masking from '../../../tests/fixtures/devtools-masking.json';
import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import { unsaved } from '@/lib/store';
import {
  isSecretEnvValue,
  maskLogLine,
  inspectHar,
  generateCodeFromJson,
  compareEnvTexts,
  buildVCardPayload,
  buildWifiPayload,
  DEV_TOOLS,
  htmlCheckIssues,
  htmlCheckReport,
  htmlFacts,
  htmlPreviewDocument,
  htmlTextContent,
  sanitizeInertMarkup,
  spamReport,
  splitEmailSource,
  testRegexBounded,
  type DevToolId,
} from '@/lib/devtools';
import DevToolsView from '@/views/DevToolsView.vue';

const app = vi.hoisted(() => ({ calls: [] as [string, any][], copied: [] as string[] }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string, args: any) => {
    app.calls.push([name, args]);
    if (name === 'pickSave') return Promise.resolve({ grant: 'chosen' });
    const made = args?.kind === 'devtools.code' ? { svg: `<svg>${args.params.payload}</svg>` } : null;
    return Promise.resolve(made);
  },
}));
vi.mock('@/lib/clipboard', () => ({ copyText: (text: string) => (app.copied.push(text), Promise.resolve(true)) }));

afterEach(() => {
  app.calls.length = 0;
  app.copied.length = 0;
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

type View = ReturnType<typeof mount>;

const open = (tool: DevToolId) => mount(DevToolsView, { props: { initialTool: tool } });
const preview = (w: View) => w.get('[data-testid="preview-output"]').text();
const alerts = (w: View) =>
  w
    .findAll('[role="alert"]')
    .map((a) => a.text())
    .join(' ');
const press = async (w: View, name: string) => {
  const button = w.findAll('button').find((b) => b.text() === name);
  expect(button, name).toBeTruthy();
  await button!.trigger('click');
};
const fill = async (w: View, id: string, value: string) => w.get(`#${id}`).setValue(value);
const value = (w: View, id: string) => (w.get(`#${id}`).element as HTMLInputElement).value;

/** Stands in for the browser's worker: it answers on the next turn, or never. */
function workers(answers: boolean) {
  const made: { stopped: boolean }[] = [];
  vi.stubGlobal(
    'Worker',
    class {
      stopped = false;
      onmessage: ((e: { data: unknown }) => void) | null = null;
      onerror: (() => void) | null = null;
      constructor() {
        made.push(this);
      }
      postMessage(a: { pattern: string; text: string; flags: string }) {
        if (answers)
          setTimeout(() => !this.stopped && this.onmessage?.({ data: testRegexBounded(a.pattern, a.text, a.flags) }), 0);
      }
      terminate() {
        this.stopped = true;
      }
    },
  );
  return made;
}
const settle = async () => {
  await new Promise((done) => setTimeout(done, 5));
  await nextTick();
};

describe('JSON is shown as it was written', () => {
  const written = '{"big":9007199254740993,"huge":1e400,"neg":-0,"fine":0.12345678901234567890,"one":1.0,"s":"00123"}';

  it('keeps every number and string when formatting and minifying', async () => {
    const w = open('structured');
    await fill(w, 'u01-input', written);
    for (const part of ['9007199254740993', '1e400', '-0,', '0.12345678901234567890', '1.0', '"00123"'])
      expect(preview(w)).toContain(part);
    await press(w, 'Minify');
    expect(preview(w)).toBe(written);
  });

  it('keeps a name that is written twice, in order, and says so', async () => {
    const w = open('structured');
    await fill(w, 'u01-input', '{"a":1,"b":{},"a":2}');
    await press(w, 'Minify');
    expect(preview(w)).toBe('{"a":1,"b":{},"a":2}');
    expect(w.text()).toContain('“a” is written more than once');
  });

  it('does not call two different numbers equal', async () => {
    const w = open('structured');
    await press(w, 'Compare');
    await fill(w, 'u01-input', '{"id":9007199254740993}');
    await fill(w, 'u01-secondary', '{"id":9007199254740992}');
    expect(preview(w)).toContain('- /id: 9007199254740993');
    expect(preview(w)).toContain('+ /id: 9007199254740992');
  });

  it('still reports text that is not JSON', async () => {
    const w = open('structured');
    await fill(w, 'u01-input', '{bad');
    expect(alerts(w)).not.toBe('');
  });

  it('shows token claims with their digits unchanged', async () => {
    const part = (text: string) => btoa(text).replace(/=+$/, '');
    const w = open('http-jwt');
    await fill(w, 'u06-jwt', `${part('{"alg":"none"}')}.${part('{"id":9007199254740993}')}.x`);
    expect(preview(w)).toContain('9007199254740993');
  });
});

describe('code made from records', () => {
  const uneven = '[{"id":1},{"id":2,"amount":37}]';

  async function generate(input: string, target = 'TypeScript') {
    const w = open('codegen');
    await fill(w, 'u02-input', input);
    await press(w, target);
    return w;
  }

  it('takes the fields of every record', async () => {
    const sql = preview(await generate(uneven, 'SQL INSERT'));
    expect(sql).toContain('("id", "amount") VALUES (1, NULL);');
    expect(sql).toContain('("id", "amount") VALUES (2, 37);');
    expect(preview(await generate(uneven))).toContain('amount?: number;');
    expect(preview(await generate(uneven, 'Dart'))).toContain('final int? amount;');
    expect(preview(await generate(uneven, 'PHP'))).toContain('public ?int $amount,');
  });

  it('widens a type to fit every record', async () => {
    const input = '[{"v":89,"w":"a"},{"v":249.5,"w":2},{"v":1,"w":null}]';
    expect(preview(await generate(input, 'Dart'))).toContain('final num v;');
    expect(preview(await generate(input))).toContain('w: string | number | null;');
    expect(preview(await generate(input, 'PHP'))).toContain('public float $v,');
  });

  it('quotes names and values in SQL', async () => {
    const sql = preview(await generate('[{"a\\") --":"it\'s","n":9007199254740993}]', 'SQL INSERT'));
    expect(sql).toBe('INSERT INTO "invoicerecord" ("a"") --", "n") VALUES (\'it\'\'s\', 9007199254740993);');
  });

  it('writes nested values as JSON', async () => {
    const sql = preview(await generate('{"a":{"b":9007199254740993},"c":[1,"x"]}', 'SQL INSERT'));
    expect(sql).toContain('VALUES (\'{"b":9007199254740993}\', \'[1,"x"]\');');
  });

  it('gives fields that are not identifiers a valid name', async () => {
    const input = '{"first name":"a","class":"b"}';
    expect(preview(await generate(input))).toContain('"first name": string;');
    const dart = preview(await generate(input, 'Dart'));
    expect(dart).toContain('final String first_name;');
    expect(dart).toContain('final String class_;');
    expect(preview(await generate(input, 'PHP'))).toContain('public string $first_name,');
  });

  it('keeps quoted table names as entered', async () => {
    const w = await generate('{"id":1}', 'SQL INSERT');
    await fill(w, 'u02-name', 'sales "Q1"');
    expect(preview(w)).toContain('INSERT INTO "sales ""Q1"""');
  });

  it('refuses what it would otherwise leave out', async () => {
    expect(alerts(await generate('[{"id":1},5]', 'SQL INSERT'))).toContain('Item 2 is not an object');
    expect(alerts(await generate('[{"id":1,"id":2}]', 'SQL INSERT'))).toContain('“id” is written more than once');
  });
});

describe('patterns', () => {
  async function search(pattern: string, text: string) {
    const w = open('utilities');
    await fill(w, 'u04-pattern', pattern);
    await fill(w, 'u04-input', text);
    return w;
  }

  it('finds matches apart from the page', async () => {
    const made = workers(true);
    const w = await search('b+', 'abbbc');
    await settle();
    expect(preview(w)).toContain('#1 @1: bbb');
    expect(made.length).toBeGreaterThan(0);
  });

  it('advances zero-width Unicode matches by complete code points', () => {
    const found = testRegexBounded('(?=.)', '🙂a', 'gu');
    expect(found.matches.map((m) => m.index)).toEqual([0, 2]);
    expect(found.truncated).toBe(false);
  });

  it('reports invalid flags and marks truncation only when a match was omitted', () => {
    expect(testRegexBounded('.', 'a', 'giX').ok).toBe(false);
    expect(testRegexBounded('.', 'ab', 'g', 2).truncated).toBe(false);
    expect(testRegexBounded('.', 'abc', 'g', 2).truncated).toBe(true);
  });

  it('stops a pattern that takes too long', async () => {
    vi.useFakeTimers();
    const made = workers(false);
    const w = await search('(a+)+$', 'aaaaaaaaaaaa!');
    await vi.advanceTimersByTimeAsync(2500);
    await flushPromises();
    expect(alerts(w)).toContain('takes too long');
    expect(made.every((m) => m.stopped)).toBe(true);
  });

  it('searches past the first 64,000 characters', async () => {
    workers(true);
    const w = await search('END', 'a'.repeat(64_001) + 'END');
    await settle();
    expect(preview(w)).toContain('#1 @64001: END');
  });

  it('says when only the start of the text was searched', async () => {
    workers(true);
    const w = await search('END', 'a'.repeat(1_000_001) + 'END');
    await settle();
    expect(preview(w)).toContain('Only the first 1,000,000 characters were searched.');
  });
});

describe('times', () => {
  async function time(raw: string) {
    const w = open('utilities');
    await press(w, 'Unix Time');
    await fill(w, 'u04-ts', raw);
    return w;
  }

  it('reads milliseconds as milliseconds and says so', async () => {
    const w = await time('946684800000');
    expect(preview(w)).toContain('UTC: 2000-01-01T00:00:00.000Z');
    expect(preview(w)).toContain('Read as: milliseconds');
  });

  it('reads seconds as seconds and says so', async () => {
    const w = await time('946684800');
    expect(preview(w)).toContain('UTC: 2000-01-01T00:00:00.000Z');
    expect(preview(w)).toContain('Read as: seconds');
  });

  it('lets the unit be chosen', async () => {
    const w = await time('946684800');
    await fill(w, 'u04-unit', 'milliseconds');
    expect(preview(w)).toContain('UTC: 1970-01-11');
  });

  it('keeps millisecond precision on either side of the Unix epoch', async () => {
    for (const [value, ms] of [
      ['1.001', '1001'],
      ['-0.125', '-125'],
    ] as const) {
      const shown = preview(await time(value));
      expect(shown).toContain('Seconds: ' + value);
      expect(shown).toContain('Milliseconds: ' + ms);
    }
    expect(alerts(await time('0xFF'))).not.toBe('');
  });

  it('refuses a number that is neither', async () => {
    expect(alerts(await time('1700000000000000'))).toContain('microseconds');
  });

  it('refuses cron fields that are out of range', async () => {
    const w = open('utilities');
    await press(w, 'Cron');
    for (const bad of ['99 25 45 13 9', 'a b c d e', '*/0 * * * *', '5-1 * * * *', '* * 0 * *', '1,, * * * *']) {
      await fill(w, 'u04-cron', bad);
      expect(alerts(w), bad).not.toBe('');
      expect(preview(w), bad).not.toContain('Minute:');
    }
    for (const good of ['0 9 * * 1-5', '*/15 0-23/2 1,15 jan-mar sun', '59 23 31 12 7']) {
      await fill(w, 'u04-cron', good);
      expect(alerts(w), good).toBe('');
      expect(preview(w), good).toContain('Minute:');
    }
  });
});

describe('text for Wi-Fi and contact codes', () => {
  it('carries only what was typed', async () => {
    const w = open('codes');
    await press(w, 'vCard');
    expect(w.find('[data-testid="copy-output-btn"]').attributes('disabled')).toBeDefined();
    await fill(w, 'u08-vname', 'Sam');
    expect(preview(w)).toBe('BEGIN:VCARD\nVERSION:3.0\nFN:Sam\nEND:VCARD');
    await fill(w, 'u08-vphone', '555 01');
    expect(preview(w)).toContain('TEL:555 01');
    await press(w, 'Wi-Fi');
    expect(value(w, 'u08-ssid')).toBe('');
  });

  it('keeps commas and semicolons inside one value of a contact', async () => {
    const w = open('codes');
    await press(w, 'vCard');
    await fill(w, 'u08-vname', 'Sam, the\\second');
    await fill(w, 'u08-vorg', 'Acme; Sales');
    expect(preview(w)).toContain('FN:Sam\\, the\\\\second\n');
    expect(preview(w)).toContain('ORG:Acme\\; Sales\n');
  });

  it('asks before typed text is lost, and not for an empty page', async () => {
    const w = mount(DevToolsView, { props: { id: 'tool-9', initialTool: 'codes' } });
    expect(unsaved.get('tool-9')!()).toBe(false);
    await press(w, 'Wi-Fi');
    await fill(w, 'u08-ssid', 'HomeNet');
    expect(unsaved.get('tool-9')!()).toBe(true);
    await press(w, 'Clear');
    expect(unsaved.get('tool-9')!()).toBe(false);
    w.unmount();
    expect(unsaved.has('tool-9')).toBe(false);
  });

  it('clears Wi-Fi and contact values too', async () => {
    const w = open('codes');
    await press(w, 'Wi-Fi');
    await fill(w, 'u08-ssid', 'HomeNet');
    await fill(w, 'u08-pass', 'secret');
    await press(w, 'vCard');
    await fill(w, 'u08-vname', 'Sam');
    await press(w, 'Clear');
    expect(value(w, 'u08-vname')).toBe('');
    await press(w, 'Wi-Fi');
    expect(value(w, 'u08-ssid')).toBe('');
    expect(value(w, 'u08-pass')).toBe('');
  });

  it('clears the time, the schedule and the log filter', async () => {
    const w = open('utilities');
    await press(w, 'Unix Time');
    await fill(w, 'u04-ts', '5');
    await press(w, 'Clear');
    expect(value(w, 'u04-ts')).toBe('');
    await press(w, 'Cron');
    expect(value(w, 'u04-cron')).toBe('');
    expect(alerts(w)).toBe('');
  });
});

describe('what the tools say they do', () => {
  it('names only what has a control', () => {
    const said = DEV_TOOLS.map((t) => [t.title, t.summary, t.example.label, ...t.keywords].join(' ')).join(' ');
    for (const available of [/xml/i, /yaml/i, /toml/i, /schema/i, /v7/i, /timezone/i, /\bcase\b/i])
      expect(said).toMatch(available);
    for (const absent of [/checksum/i, /sha-?256/i]) expect(said).not.toMatch(absent);
    for (const absent of [/data uri/i, /line ending/i, /stack trace/i, /svg and inert/i]) expect(said).not.toMatch(absent);
  });
});

describe('the text in a code', () => {
  it('is written as the engine writes it', () => {
    expect(buildWifiPayload('Net;1', 'left over', 'nopass')).toBe('WIFI:T:nopass;S:Net\\;1;P:;H:false;;');
    expect(buildVCardPayload({ name: ' Sam ', org: 'Acme', email: 's@example.com', phone: '555 01' })).toBe(
      'BEGIN:VCARD\nVERSION:3.0\nFN:Sam\nORG:Acme\nEMAIL:s@example.com\nTEL:555 01\nEND:VCARD',
    );
  });
});

describe('QR codes and barcodes', () => {
  const drawn = () => app.calls.filter(([n, a]) => n === 'runTool' && a.kind === 'devtools.code').map(([, a]) => a);
  const picture = (w: View) => decodeURIComponent(w.get('[data-testid="code-image"]').attributes('src')!);

  async function codes(mode: string, id: string, typed: string) {
    const w = open('codes');
    await press(w, mode);
    await fill(w, id, typed);
    await flushPromises();
    return w;
  }

  it('draws what each form holds', async () => {
    for (const [mode, id, typed, symbology, payload] of [
      ['Link or text', 'u08-url', 'https://example.com/a', 'qr', 'https://example.com/a'],
      ['Wi-Fi', 'u08-ssid', 'Net;1', 'qr', 'WIFI:T:WPA;S:Net\\;1;P:;H:false;;'],
      ['vCard', 'u08-vname', 'Sam', 'qr', 'BEGIN:VCARD\nVERSION:3.0\nFN:Sam\nEND:VCARD'],
      ['EAN-13', 'u08-ean', '4006381333931', 'ean13', '4006381333931'],
      ['Code 128', 'u08-bar', 'AB-12', 'code128', 'AB-12'],
    ] as const) {
      const w = await codes(mode, id, typed);
      expect(drawn().at(-1), mode).toMatchObject({ params: { symbology, payload } });
      expect(picture(w), mode).toContain(`<svg>${payload}</svg>`);
    }
  });

  it('saves the code that is shown, as SVG or PNG', async () => {
    const w = await codes('Link or text', 'u08-url', 'https://example.com');
    for (const format of ['svg', 'png']) {
      await w.get(`[data-testid="save-${format}-btn"]`).trigger('click');
      await flushPromises();
      expect(app.calls.find(([n, a]) => n === 'pickSave' && a.name === `qr-code.${format}`)).toBeTruthy();
      expect(drawn().at(-1)).toEqual({
        kind: 'devtools.code',
        handles: [],
        params: { symbology: 'qr', payload: 'https://example.com', format },
        saveGrant: 'chosen',
      });
    }
  });

  it('draws nothing for a wrong check digit', async () => {
    const w = await codes('EAN-13', 'u08-ean', '4006381333932');
    expect(w.find('[data-testid="code-image"]').exists()).toBe(false);
    expect(drawn()).toEqual([]);
  });
});

describe('rendered HTML preview', () => {
  it('shows sanitized HTML in a sandboxed frame and keeps active content out', async () => {
    const w = open('design');
    await press(w, 'HTML Preview');
    await fill(
      w,
      'u07-markup',
      '<style>h3{color:red}</style><h3>Offline card</h3><img src="https://example.test/pixel.png" onerror="alert(1)"><script>alert(2)</script>',
    );
    const frame = w.get('[data-testid="html-preview"]');
    expect(frame.element.tagName).toBe('IFRAME');
    expect(frame.attributes('sandbox')).toBe('');
    const srcdoc = frame.attributes('srcdoc') ?? '';
    expect(srcdoc).toContain('Content-Security-Policy');
    expect(srcdoc).toContain("default-src 'none'");
    expect(srcdoc).toContain('<h3>Offline card</h3>');
    expect(srcdoc).toContain('<style>h3{color:red}</style>');
    expect(srcdoc).not.toContain('alert');
    expect(srcdoc).not.toContain('example.test');
    expect(w.get('[data-testid="inert-strip-stats"]').text()).toContain('Scripts and remote resources blocked');
    expect(w.find('[data-testid="preview-output"]').exists()).toBe(false);
    await press(w, 'Copy');
    expect(app.copied[0]).toContain('<h3>Offline card</h3>');
    expect(app.copied[0]).not.toContain('script');
  });

  it('switches preview widths and shows text, source, checks and tech views', async () => {
    const w = open('design');
    await press(w, 'HTML Preview');
    await fill(
      w,
      'u07-markup',
      '<html lang="en"><head><title>Card</title></head><body><h1>Hello &amp; welcome</h1><p>Free urgent offer</p><img src="/local.png"><form><input></form><a href="/go">Click here</a><style>h1{color:red}</style></body></html>',
    );
    const frame = w.get('[data-testid="html-preview"]');
    expect((frame.element as HTMLIFrameElement).style.width).toBe('1024px');
    await w.get('[data-testid="u07-device-mobile"]').trigger('click');
    expect((frame.element as HTMLIFrameElement).style.width).toBe('375px');
    await w.get('[data-testid="u07-device-tablet"]').trigger('click');
    expect((frame.element as HTMLIFrameElement).style.width).toBe('768px');
    await press(w, 'HTML Source');
    expect(w.get('[data-testid="u07-html-source"]').text()).toContain('<h1>Hello &amp; welcome</h1>');
    await press(w, 'Text');
    expect(w.get('[data-testid="u07-html-text"]').text()).toBe('Hello & welcome Free urgent offer Click here');
    await w.get('[data-testid="u07-html-tab-check"]').trigger('click');
    const check = w.get('[data-testid="u07-html-check"]').text();
    expect(check).toContain('picture without alt text');
    expect(check).toContain('form cannot be submitted in the preview');
    expect(w.get('[data-testid="u07-html-features"]').text()).toContain('Form element');
    await press(w, 'Tech Info');
    const tech = w.get('[data-testid="u07-html-tech"]');
    expect(tech.findAll('dt').map((x) => x.text())).toContain('Title');
    expect(tech.findAll('dd').map((x) => x.text())).toContain('Card');
    expect(tech.findAll('dd').map((x) => x.text())).toContain('en');
    expect(tech.findAll('dd').map((x) => x.text())).toContain('1');
    expect(w.get('[data-testid="u07-html-headers"]').text()).toContain('No email headers found');
    expect(w.get('[data-testid="u07-html-smtp"]').text()).toContain('Not in the message');
    await press(w, 'Preview');
    expect(w.find('[data-testid="preview-output"]').exists()).toBe(false);
  });

  it('reads email headers for Tech Info without showing them in the rendered HTML', async () => {
    const email =
      'From: Sender <sender@example.test>\r\nSubject: Payment Approved\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<html><body><h1>Body only</h1></body></html>';
    expect(splitEmailSource(email).headers.map((h) => h.name)).toEqual(['From', 'Subject', 'Content-Type']);
    const w = open('design');
    await press(w, 'HTML Preview');
    await fill(w, 'u07-markup', email);
    const srcdoc = w.get('[data-testid="html-preview"]').attributes('srcdoc') ?? '';
    expect(srcdoc).toContain('<h1>Body only</h1>');
    expect(srcdoc).not.toContain('Payment Approved');
    await press(w, 'Tech Info');
    const headers = w.get('[data-testid="u07-html-headers"]').text();
    expect(headers).toContain('From');
    expect(headers).toContain('sender@example.test');
    expect(headers).toContain('Payment Approved');
  });

  it('adds the preview policy to a full HTML document', () => {
    const doc = htmlPreviewDocument('<html><head><title>Card</title></head><body>Hi</body></html>');
    expect(doc).toMatch(/<head><meta http-equiv="Content-Security-Policy"/);
    expect(doc).toContain('<title>Card</title>');
    expect(htmlTextContent('<style>p{color:red}</style><p>Hi &amp; bye</p>')).toBe('Hi & bye');
    expect(htmlCheckIssues('<p>Hi</p>')).toEqual(['No problems found by these checks']);
    expect(htmlFacts('<html lang="fr"><title>Bonjour</title><img src="x"></html>')).toMatchObject({
      title: 'Bonjour',
      language: 'fr',
      images: 1,
      imagesWithoutAlt: 1,
    });
    const check = htmlCheckReport('<style>.card{color:red}</style>\n<script>x</script>');
    expect(check.features.map((f) => f.name)).toContain('Script tag');
    expect(check.features.find((f) => f.name === 'Style element')?.lines).toEqual([1]);
    expect(check.score).toBeLessThan(100);
    const report = spamReport('<p>Urgent FREE offer</p><p>Unsubscribe here</p>');
    expect(report.findings.map((r) => r.rule)).toContain('HTML_MESSAGE');
    expect(report.findings.map((r) => r.rule)).toContain('WORDS_TO_REVIEW');
    expect(report.findings.map((r) => r.rule)).not.toContain('NO_UNSUBSCRIBE');
  });
});

describe('what is shown, copied and saved', () => {
  it('is the same text', async () => {
    for (const tool of DEV_TOOLS) {
      if (tool.id === 'email' || tool.id === 'design') continue;
      app.calls.length = 0;
      app.copied.length = 0;
      const w = open(tool.id);
      await press(w, 'Load example');
      if (tool.id === 'utilities') await press(w, 'Unix Time');
      await flushPromises();
      const shown = w.get('[data-testid="preview-output"]').element.textContent;
      await w.get('[data-testid="copy-output-btn"]').trigger('click');
      await w.get('[data-testid="save-output-btn"]').trigger('click');
      await flushPromises();
      const saved = app.calls.find(([n, a]) => n === 'runTool' && a.kind === 'devtools.save')?.[1].params.content;
      expect(app.copied, tool.id).toEqual([saved]);
      expect(shown, tool.id).toBe(saved);
    }
  });
});

it('keeps secrets out of relative, malformed and redirected HAR URL previews unless revealed', () => {
  const har = JSON.stringify({
    log: {
      entries: [
        {
          request: {
            url: '/path?access_token=SAMPLE',
            headers: [{ name: 'Referer', value: 'https://example.test/?apiKey=SAMPLE' }],
          },
        },
        {
          request: { url: 'https://example.test/#access_token=SAMPLE' },
          response: { headers: [{ name: 'Location', value: '/callback?code=SAMPLE' }] },
        },
        { request: { url: 'http://[invalid?password=SAMPLE' } },
      ],
    },
  });
  const masked = inspectHar(har);
  expect(masked.ok).toBe(true);
  expect(JSON.stringify(masked)).not.toContain('SAMPLE');
  expect(JSON.stringify(inspectHar(har, { revealSecrets: true }))).toContain('SAMPLE');
});

it('masks sensitive paths, webhooks, reset links and credentials under unexpected names', () => {
  const har = JSON.stringify({
    log: {
      entries: [
        {
          request: { method: 'GET', url: 'https://example.test/reset/SAMPLE_PATH_URL' },
          response: { status: 200, headers: [] },
        },
        {
          request: {
            method: 'POST',
            url: 'https://example.test/items?page=2&next=/reset/SAMPLE_QUERY',
            headers: [
              { name: 'Accept', value: 'application/json; charset=utf-8' },
              { name: 'X-Custom', value: 'https://hooks.slack.com/services/T000/B000/SAMPLE_WEBHOOK' },
              { name: 'X-Custom', value: '/reset/SAMPLE_PATH' },
              { name: 'X-Custom', value: 'sk_live_SAMPLE_TOKEN' },
              { name: 'X-Custom', value: 'postgres://user:SAMPLE_DB@db.example/app' },
            ],
            queryString: [
              { name: 'page', value: '2' },
              { name: 'next', value: '/reset/SAMPLE_QUERY_PARAM' },
            ],
            postData: {
              text: '{"status":"ok","note":"https://example.test/reset/SAMPLE_JSON","endpoint":"https://discord.com/api/webhooks/1/SAMPLE_DISCORD","value":"ghp_SAMPLE_BODY","nested":{"password":"SAMPLE_KEY"}}',
            },
          },
          response: {
            status: 200,
            headers: [{ name: 'Content-Type', value: 'text/html; charset=utf-8' }],
            content: { text: '<p>X-Custom-Token: SAMPLE_HTML</p><p>token=SAMPLE_ASSIGN</p><p>keep me</p>' },
          },
        },
      ],
    },
  });
  const masked = inspectHar(har, { revealBodies: true });
  expect(masked.ok).toBe(true);
  const text = JSON.stringify(masked);
  expect(text).not.toContain('SAMPLE');
  expect(text).toContain('page=2');
  expect(text).toContain('status');
  expect(text).toContain('keep me');
  expect(text).toContain('application/json');
  expect(JSON.stringify(inspectHar(har, { revealBodies: true, revealSecrets: true }))).toContain('SAMPLE');
});

it('masks environment values that are webhooks, reset links or credentials without telling names', () => {
  const raw = [
    'PLAIN_PAGE=https://example.test/docs?page=2',
    'NOTIFY_LINK=https://example.test/reset/SAMPLE_RESET',
    'SLACK_ENDPOINT=https://hooks.slack.com/services/T000/B000/SAMPLE_WEBHOOK',
    'SOME_FIELD=ghp_SAMPLE_TOKEN',
    'BEARER_NOTE="Bearer SAMPLE_BEARER"',
    'OTP_CODE=123456',
    'POSTGRES_TARGET=postgres://user:SAMPLE_DB@db.example/app',
  ].join('\n');
  const rows = compareEnvTexts(raw, raw);
  const text = JSON.stringify(rows);
  for (const secret of ['SAMPLE_RESET', 'SAMPLE_WEBHOOK', 'SAMPLE_TOKEN', 'SAMPLE_BEARER', 'SAMPLE_DB', '123456']) {
    expect(text).not.toContain(secret);
  }
  expect(rows.find((r) => r.key === 'PLAIN_PAGE')?.isSecret).toBe(false);
  expect(rows.find((r) => r.key === 'PLAIN_PAGE')?.leftDisplay).toBe('https://example.test/docs?page=2');
  expect(rows.find((r) => r.key === 'SOME_FIELD')?.isSecret).toBe(true);
  expect(JSON.stringify(compareEnvTexts(raw, raw, { revealSecrets: true }))).toContain('SAMPLE_RESET');
});

it('masks camel-case and hyphenated credentials in environment comparisons', () => {
  const raw = 'dbPassword=SAMPLE\nclient-secret=SAMPLE\napiToken=SAMPLE';
  expect(JSON.stringify(compareEnvTexts(raw, ''))).not.toContain('SAMPLE');
  expect(JSON.stringify(compareEnvTexts(raw, '', { revealSecrets: true }))).toContain('SAMPLE');
});

it('masks redirect chains and malformed URL values in every header and safe output', async () => {
  const w = open('http-jwt');
  await press(w, 'HAR Inspector');
  const headers = [
    { name: 'Location', value: '//host?accessKeyId=MARKER' },
    { name: 'Referer', value: '/?user_pwd=MARKER' },
    { name: 'Location', value: '/?csrf=MARKER' },
    { name: 'Location', value: '/?SAMLResponse=MARKER' },
    { name: 'X-Api.Key', value: 'MARKER' },
    { name: 'Location', value: '/?password:MARKER' },
    { name: 'X-Retry', value: 'Bearer MARKER' },
    { name: 'X-Access-Key', value: 'MARKER' },
    { name: 'Location', value: '/oauth?state=MARKER' },
    { name: 'Location', value: '/?nonce=MARKER' },
    { name: 'Referer', value: '/?password=MARKER' },
    { name: 'Location', value: '/?code_verifier=MARKER' },
    { name: 'Location', value: '/?client_assertion=MARKER' },
    { name: 'Location', value: '/?access_key_id=MARKER' },
    { name: 'Authorization: Bearer MARKER', value: '' },
    { name: 'Location', value: '/?pass=MARKER' },
    { name: 'Location', value: '/reset/token/MARKER' },
    { name: 'X-Client-Cert', value: 'MARKER' },
    { name: 'X-CSRF', value: 'MARKER' },
    { name: 'Location', value: 'http://[MARKER' },
    { name: 'Accept', value: 'text/plain' },
    { name: 'Location', value: 'https://[::1]:443/items?page=7' },
    { name: 'X-Retry', value: 'token=MARKER' },
    { name: 'X-Location', value: '%3Ftoken%3DMARKER' },
    { name: 'Location', value: '/?safe=abc:token:MARKER' },
    { name: 'Link', value: '</me?token=MARKER>; rel="next"' },
    { name: 'Refresh', value: '1;url=//user:MARKER@example.test/' },
    { name: 'Location', value: '/?next=%2Fredirect%3Fcode%3DMARKER' },
    { name: 'Referer', value: 'https://example.test/?x=1;token=MARKER' },
    { name: 'X-Callback', value: '//host/path?sid=MARKER' },
    { name: 'X-Private-Key', value: 'MARKER' },
    { name: 'Content-Location', value: 'token=MARKER' },
    { name: 'Location', value: '/?%74oken=MARKER' },
    { name: 'Location', value: '/path?page=2&code=MARKER' },
  ];
  const raw = JSON.stringify({
    log: {
      entries: [
        {
          request: { url: '/a?token=MARKER', headers, postData: { text: 'MARKER' } },
          response: { headers, content: { text: 'MARKER' } },
        },
      ],
    },
  });
  await fill(w, 'u06-har', raw);
  const masked = preview(w);
  expect(masked).toContain('page=2');
  expect(masked).toContain('text/plain');
  expect(masked).toContain('https://[::1]:443/items?page=7');
  expect(masked.includes('MARKER')).toBe(false);
  await w.get('[data-testid="har-reveal-secrets"]').setValue(true);
  await w.get('[data-testid="har-reveal-bodies"]').setValue(true);
  expect(preview(w)).toContain('MARKER');
  await press(w, 'Copy');
  await press(w, 'Save…');
  await flushPromises();
  expect(app.copied).toEqual([masked]);
  expect(app.calls.find(([, p]) => p.kind === 'devtools.save')?.[1].params.content).toBe(masked);
  await fill(w, 'u06-har', raw + ' ');
  expect(preview(w)).toBe(masked);
});

it('masks fourteen synthetic secrets in paths, header names, bodies and redirects and keeps plain values', () => {
  const secrets = [
    'S3cr3tReqHdr01_9fK2mQ7xV4pL8nR6',
    'S3cr3tResHdr02_8gJ3nP6wU5oT7mQ9',
    'S3cr3tQuery03_7hH4oQ5vT6nU8lP2',
    'S3cr3tReset04_6iG5pR4uS7mT9kO3',
    'S3cr3tInvite05_5jF6qS3tR8lV2nP4',
    'S3cr3tUsers06_4kE7rT2sQ9kU1mO5',
    'S3cr3tCreds07_3lD8sU1rP2jT3nR7',
    'S3cr3tCookie08_2mC9tV0qO1iS4mQ8',
    'S3cr3tJson09_1nB0uW9pN2hR5lS3',
    'S3cr3tForm10_0oA1vX8oM3gQ6kP4',
    'S3cr3tText11_9pZ2wY7nL4fP7jO5',
    'S3cr3tCustom12_8qY3xZ6mK5eO8iN2',
    'S3cr3tRedirect13_7rX4aW5jJ6dN9hM1',
    'S3cr3tStatus14_6sW5bV4iI7cM0gL2',
  ] as const;
  const [
    reqHdr,
    resHdr,
    query,
    pathReset,
    pathInvite,
    pathUser,
    urlCred,
    cookie,
    jsonBody,
    formBody,
    textBody,
    customField,
    responseRedirect,
    customStatus,
  ] = secrets;
  const har = JSON.stringify({
    log: {
      version: '1.2',
      entries: [
        {
          startedDateTime: `2026-12-24T00:00:00.000Z-${customStatus}`,
          time: 12,
          request: {
            method: 'POST',
            url: `https://api.example.invalid/users/${pathUser}/profile?page=2&api_key=${query}&next=https://example.test/reset/${pathReset}`,
            headers: [
              { name: 'Accept', value: 'application/json' },
              { name: 'Authorization', value: `Bearer ${reqHdr}` },
              { name: 'Cookie', value: `sid=${cookie}` },
              { name: 'X-Custom', value: `https://example.test/invite/${pathInvite}` },
              { name: `X-Custom-${customField}`, value: 'plain' },
            ],
            queryString: [
              { name: 'page', value: '2' },
              { name: 'api_key', value: query },
              { name: 'view', value: `https://example.test/reset/${pathReset}` },
            ],
            postData: {
              mimeType: 'application/json',
              text: JSON.stringify({
                order: 42,
                status: 'ok',
                custom_unexpected: jsonBody,
                nested: { note: `https://example.test/users/${pathUser}/items` },
              }),
            },
            customRequestField: { secret: customStatus },
          },
          response: {
            status: 302,
            statusText: `OK ${customStatus}`,
            headers: [
              { name: 'Content-Type', value: 'text/html; charset=utf-8' },
              { name: 'Set-Cookie', value: `sid=${resHdr}; HttpOnly` },
              { name: 'Location', value: `https://example.test/callback?code=${responseRedirect}` },
            ],
            content: {
              mimeType: `text/html; marker=${customStatus}`,
              text: `<p>Keep me</p><a href="https://example.test/reset/${pathReset}">x</a><p>token=${textBody}</p>`,
            },
            redirectURL: `https://example.test/callback?secret=${responseRedirect}`,
          },
          customEntryField: customStatus,
        },
        {
          startedDateTime: '2026-12-24T00:00:01.000Z',
          time: 5,
          request: {
            method: 'POST',
            url: `https://svc:${urlCred}@api.example.invalid/plain/items?page=3`,
            headers: [{ name: 'Accept', value: 'text/plain' }],
            postData: {
              mimeType: 'application/x-www-form-urlencoded',
              text: `note=hello&custom_field=${formBody}&count=7`,
            },
          },
          response: {
            status: 200,
            statusText: 'OK',
            headers: [{ name: 'Content-Type', value: 'application/json; charset=utf-8' }],
            content: {
              mimeType: 'application/json',
              text: JSON.stringify({ status: 'accepted', note: 'keep me', unexpected: jsonBody }),
            },
          },
        },
        {
          startedDateTime: '2026-12-24T00:00:02.000Z',
          time: 3,
          request: {
            method: 'GET',
            url: 'https://example.test/docs/start?page=2&sort=asc',
            headers: [{ name: 'Accept', value: 'application/json' }],
          },
          response: {
            status: 200,
            statusText: 'OK',
            headers: [{ name: 'Content-Type', value: 'text/plain' }],
            content: { mimeType: 'text/plain', text: 'keep me' },
          },
        },
      ],
    },
  });

  for (const options of [{}, { revealBodies: true }]) {
    const masked = inspectHar(har, options);
    expect(masked.ok).toBe(true);
    const text = JSON.stringify(masked);
    for (const secret of secrets) expect(text).not.toContain(secret);
    expect(JSON.stringify(JSON.parse(text))).not.toContain('S3cr3t');
    const plain = masked.entries[2]!;
    expect(plain.url).toContain('/docs/start?page=2&sort=asc');
    expect(plain.requestHeaders[0]).toEqual({ name: 'Accept', value: 'application/json', masked: false });
    expect(plain.responseHeaders[0]).toEqual({ name: 'Content-Type', value: 'text/plain', masked: false });
    expect(masked.entries[0]!.requestHeaders[0]).toEqual({
      name: 'Accept',
      value: 'application/json',
      masked: false,
    });
    if (options.revealBodies) {
      expect(masked.entries[1]!.requestBody).toContain('note=hello');
      expect(masked.entries[1]!.requestBody).toContain('count=7');
      expect(masked.entries[1]!.responseBody).toContain('keep me');
      expect(masked.entries[0]!.responseBody).toContain('Keep me');
      expect(masked.entries[2]!.responseBody).toBe('keep me');
    }
  }
  const revealed = inspectHar(har, { revealBodies: true, revealSecrets: true });
  expect(JSON.stringify(revealed)).toContain(reqHdr);
  expect(JSON.stringify(revealed)).toContain(pathUser);
});

it('counts and pages every HAR entry while copying all headers and entries', async () => {
  const w = open('http-jwt');
  await press(w, 'HAR Inspector');
  const entries = Array.from({ length: 501 }, (_, i) => ({
    request: {
      url: '/page/' + i,
      headers: i === 500 ? Array.from({ length: 201 }, (_, j) => ({ name: 'X-Index', value: String(j) })) : [],
    },
  }));
  await fill(w, 'u06-har', JSON.stringify({ log: { entries } }));
  expect(w.get('[data-testid="har-mask-summary"]').text()).toContain('501 entries');
  expect(preview(w)).not.toContain('/page/500');
  for (let i = 0; i < 5; i++) await press(w, 'Next');
  expect(preview(w)).toContain('/page/500');
  await press(w, 'Copy');
  const result = JSON.parse(app.copied[0] ?? 'null');
  expect(result).toHaveLength(501);
  expect(result[500].requestHeaders[200].value).toBe('200');
});

it('renames reserved type names without changing the original keys', () => {
  for (const [language, name] of [
    ['typescript', 'class'],
    ['typescript', 'number'],
    ['dart', 'class'],
    ['dart', 'String'],
    ['php', 'ClAsS'],
    ['php', 'readonly'],
  ] as const) {
    const result = generateCodeFromJson('{"class":1,"id":"007"}', language, name);
    expect(result.ok).toBe(true);
    expect(result.output).toContain(` ${name}Item`);
    expect(result.output).toContain('class');
    expect(result.output).toContain('id');
  }
});

it('masks custom header query strings, percent-encoded reset links and prose secrets in HAR captures', () => {
  // Joined here, so that scanners of the source don't take them for real secrets.
  const made = (...parts: string[]) => parts.join('-');
  const password = made('QH8HDR', 'PASSWORD', '111');
  const token = made('QH8HDR', 'TOKEN', '222');
  const prose = made('QH8HDR', 'PROSE', '444');
  const link = made('QH8BODY', 'ENCODED', '333');
  const bodyProse = made('QH8BODY', 'PROSE', '222');
  const har = JSON.stringify({
    log: {
      version: '1.2',
      entries: [
        {
          request: {
            method: 'POST',
            url: 'https://example.test/items?page=2&sort=asc',
            headers: [
              { name: 'Accept', value: 'application/json' },
              { name: 'Cache-Control', value: 'no-cache' },
              { name: 'X-Custom', value: `user=foo&password=${password}` },
              { name: 'X-Custom', value: `user=foo&token=${token}` },
              { name: 'X-Custom', value: `The password is ${prose}` },
            ],
            postData: {
              text: `<p>id name widget</p><a href="/%72eset/${link}">reset</a><p>The password is ${bodyProse}</p>`,
            },
          },
          response: {
            status: 200,
            headers: [{ name: 'Content-Type', value: 'text/html' }],
            content: {
              text: `<p>keep me</p><a href="/%72eset/short">link</a><p>The password is ${bodyProse}</p>`,
            },
          },
        },
      ],
    },
  });
  const masked = inspectHar(har, { revealBodies: true });
  expect(masked.ok).toBe(true);
  const text = JSON.stringify(masked);
  for (const secret of [password, token, prose, link, bodyProse, '/%72eset/short']) {
    expect(text).not.toContain(secret);
  }
  for (const plain of ['page=2', 'sort=asc', 'Accept', 'no-cache', 'id', 'name', 'widget', 'keep me']) {
    expect(text).toContain(plain);
  }
});

it('masks credentials in Log Filter preview, copy and save by default', async () => {
  const bearer = ['QH17', 'LOG', 'BEARER', '999'].join('-');
  const pass = ['QH17', 'LOG', 'PASS', '888'].join('-');
  const w = open('logs-env');
  await press(w, 'Log Filter');
  expect(w.get('[data-testid="env-privacy-badge"]').text()).toContain('Secrets masked by default');
  await fill(
    w,
    'u05-logs',
    [
      '2026-12-24 INFO Request started id=42',
      `2026-12-24 ERROR Authorization: Bearer ${bearer}`,
      `2026-12-24 ERROR login failed user=alice password=${pass}`,
    ].join('\n'),
  );
  const shown = preview(w);
  expect(shown).toContain('Request started id=42');
  expect(shown).not.toContain(bearer);
  expect(shown).not.toContain(pass);

  await w.get('[data-testid="copy-output-btn"]').trigger('click');
  await w.get('[data-testid="save-output-btn"]').trigger('click');
  await flushPromises();
  const saved = app.calls.find(([n, a]) => n === 'runTool' && a.kind === 'devtools.save')?.[1].params.content;
  expect(app.copied[0]).toBe(shown);
  expect(saved).toBe(shown);
  expect(saved).not.toContain(bearer);
  expect(saved).not.toContain(pass);

  await w.get('[data-testid="env-reveal-checkbox"]').setValue(true);
  expect(w.get('[data-testid="env-privacy-badge"]').text()).toContain('Secrets revealed locally');
  expect(preview(w)).toContain(bearer);
  expect(preview(w)).toContain(pass);
});

it('blocks slash-separated event handlers, entity-encoded javascript URIs and legacy background URLs', () => {
  const slashImg = sanitizeInertMarkup('<img/src=x/onerror=alert(1)>');
  expect(slashImg.blockedEvents).toBeGreaterThan(0);
  expect(slashImg.html.toLowerCase()).not.toContain('onerror');
  expect(slashImg.html.toLowerCase()).not.toContain('alert');

  const slashSvg = sanitizeInertMarkup('<svg/onload=alert(1)>');
  expect(slashSvg.blockedEvents).toBeGreaterThan(0);
  expect(slashSvg.html.toLowerCase()).not.toContain('onload');
  expect(slashSvg.html.toLowerCase()).not.toContain('alert');

  const entityJs = sanitizeInertMarkup('<a href="&#106;avascript:alert(1)">x</a>');
  expect(entityJs.blockedRemoteRefs).toBeGreaterThan(0);
  expect(entityJs.html.toLowerCase()).not.toContain('javascript');
  expect(entityJs.html.toLowerCase()).not.toContain('alert');

  const hexEntityJs = sanitizeInertMarkup('<a href="&#x6a;avascript:alert(1)">x</a>');
  expect(hexEntityJs.blockedRemoteRefs).toBeGreaterThan(0);
  expect(hexEntityJs.html.toLowerCase()).not.toContain('alert');

  const bodyBg = sanitizeInertMarkup('<body background="https://evil.test/x"><p>ok</p></body>');
  expect(bodyBg.blockedRemoteRefs).toBeGreaterThan(0);
  expect(bodyBg.html).not.toContain('evil.test');
  expect(bodyBg.html).toContain('<p>ok</p>');
});

it('compares JSON structurally in DevToolsView and reports line and column on invalid input', async () => {
  const w = open('structured');
  await press(w, 'Compare');
  const base: Record<string, number> = {};
  for (let i = 1; i <= 20; i += 1) base[`k${String(i).padStart(2, '0')}`] = i;
  const withAdded = { added: 'new', ...base };
  await fill(w, 'u01-input', JSON.stringify(base));
  await fill(w, 'u01-secondary', JSON.stringify(withAdded));
  expect(preview(w)).toBe('+ /added: "new"');

  await fill(w, 'u01-input', '{"a":1,"b":2}');
  await fill(w, 'u01-secondary', '{"b":2,"a":1}');
  expect(preview(w)).toBe('No differences.');

  await fill(w, 'u01-input', '{\n  "a": @\n}');
  const alert = w.get('[role="alert"]').text();
  expect(alert).toContain('Line 2, column 8');
});

it('matches the shared HAR cases in requests and responses without hiding support data', () => {
  const headers = [...masking.secretHeaders, ...masking.plainHeaders].map(([name, value]) => ({ name, value }));
  const entries = [...masking.secretUrls, ...masking.plainUrls].map((url, i) => ({
    request: { method: 'GET', url, headers: i === 0 ? headers : [] },
    response: { status: 200, headers: i === 0 ? headers : [] },
  }));
  const raw = JSON.stringify({ log: { version: '1.2', entries } });
  const report = inspectHar(raw);
  expect(report.ok).toBe(true);
  expect(report.entries).toHaveLength(entries.length);
  expect(JSON.stringify(report)).not.toMatch(/MARKER|abcdefghi/);
  expect(report.entries[0]!.url).toMatch(/^https:\/\/example\.test\/login\//);
  expect(report.entries.slice(masking.secretUrls.length).map((e) => e.url)).toEqual(masking.plainUrls);
  for (const side of [report.entries[0]!.requestHeaders, report.entries[0]!.responseHeaders]) {
    expect(side).toHaveLength(headers.length);
    expect(side.slice(masking.secretHeaders.length).map((h) => [h.name, h.value])).toEqual(masking.plainHeaders);
  }
  expect(JSON.stringify(inspectHar(raw, { revealSecrets: true }))).toContain('MARKER');
});

it('judges shared texts as the engine does', () => {
  for (const text of masking.secretTexts) expect(isSecretEnvValue(text), text).toBe(true);
  for (const text of masking.plainTexts) expect(isSecretEnvValue(text), text).toBe(false);
  for (const text of masking.plainTexts) expect(maskLogLine(text), text).toBe(text);
});

it('matches the shared env cases and keeps every quoted private line under its original key', () => {
  const raw = [
    'PRIVATE_KEY="begin\nMARKER=secret\nend"',
    ...masking.secretEnv.map((key) => key + '=MARKER'),
    ...Object.entries(masking.plainEnv).map(([k, v]) => k + '=' + v),
  ].join('\n');
  const hidden = compareEnvTexts(raw, '');
  expect(hidden).toHaveLength(masking.secretEnv.length + Object.keys(masking.plainEnv).length + 1);
  expect(JSON.stringify(hidden)).not.toContain('MARKER');
  for (const [key, value] of Object.entries(masking.plainEnv))
    expect(hidden.find((row) => row.key === key)?.leftDisplay).toBe(value);
  expect(compareEnvTexts(raw, '', { revealSecrets: true }).find((row) => row.key === 'PRIVATE_KEY')?.leftDisplay).toBe(
    'begin\nMARKER=secret\nend',
  );
});

it('checks every remote candidate in URL lists and keeps local content', () => {
  for (const tag of [
    '<img srcset="local.png 1x, https://remote.invalid/tracker 2x">',
    '<a ping="/here https://remote.invalid/beacon">label</a>',
    '<img src="file:///MARKER">',
    '<a href="wss://remote.invalid/connect">socket</a>',
  ]) {
    const safe = sanitizeInertMarkup(tag + '<a href="#here">stay</a>');
    expect(safe.blockedRemoteRefs, tag).toBeGreaterThan(0);
    expect(safe.html).not.toMatch(/remote\.invalid|MARKER/);
    expect(safe.html).toContain('<a href="#here">stay</a>');
  }
});

it('keeps filtered utilities reachable without switching the open panel', async () => {
  const w = mount(DevToolsView, { props: { initialTool: 'structured' } });
  await w.get('#devtools-search').setValue('Email Sandbox');
  const tab = w.get('#devtool-tab-email');
  expect(tab.attributes('tabindex')).toBe('0');
  expect(tab.attributes('aria-selected')).toBe('false');
  const panel = w.get('[role="tabpanel"]');
  expect(panel.attributes('id')).toBe(tab.attributes('aria-controls'));
  expect(panel.attributes('aria-labelledby')).toBe(panel.get('h2').attributes('id'));
  await tab.trigger('click');
  expect(tab.attributes('aria-selected')).toBe('true');
  w.unmount();
});

it('reopens the requested utility after manually choosing a different one', async () => {
  const w = mount(DevToolsView, { props: { initialTool: 'codes', routeSerial: 1 } });
  await w.get('[data-testid="tool-tab-text"]').trigger('click');
  await w.setProps({ routeSerial: 2 });
  expect(w.get('[data-testid="tool-tab-codes"]').attributes('aria-selected')).toBe('true');
  expect(w.get('h1').text()).toBe('Developer Tools');
  w.unmount();
});

describe('workspace size', () => {
  it('keeps the active tool visible without a hide panel action', () => {
    const w = open('structured');
    expect(w.find('.devtools-header button').exists()).toBe(false);
    expect(w.get('#devtool-panel').isVisible()).toBe(true);
    w.unmount();
  });
  for (const tool of DEV_TOOLS) {
    it('expands and restores ' + tool.title + ' without replacing its controls', async () => {
      const w = open(tool.id);
      const panel = w.get('#devtool-panel');
      const first = panel.find('input, textarea, select, button').element;
      await panel.get('button[aria-label="Expand workspace"]').trigger('click');
      expect(panel.classes()).toContain('expanded');
      expect(w.get('.devtools-sidebar').attributes('inert')).toBeDefined();
      await panel.get('button[aria-label="Restore workspace"]').trigger('click');
      expect(panel.classes()).not.toContain('expanded');
      await panel.get('button[aria-label="Expand workspace"]').trigger('click');
      await panel.trigger('keydown', { key: 'Escape' });
      expect(panel.classes()).not.toContain('expanded');
      expect(panel.find('input, textarea, select, button').element).toBe(first);
      w.unmount();
    });
  }
  it('keeps the document and closes JSON options before restoring the workspace', async () => {
    const w = open('structured');
    await fill(w, 'u01-input', '{"kept":true}');
    await w.get('button[aria-label="Expand workspace"]').trigger('click');
    await press(w, 'Options');
    await w.get('#u01-input').trigger('keydown', { key: 'Escape' });
    expect(w.get('#devtool-panel').classes()).toContain('expanded');
    await w.get('#u01-input').trigger('keydown', { key: 'Escape' });
    expect(w.get('#devtool-panel').classes()).not.toContain('expanded');
    expect(value(w, 'u01-input')).toBe('{"kept":true}');
    w.unmount();
  });
});
