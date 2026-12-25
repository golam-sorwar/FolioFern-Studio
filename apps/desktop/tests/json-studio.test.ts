import { describe, it, expect, vi, afterEach } from 'vitest';
import { mount, flushPromises } from '@vue/test-utils';
import { defineComponent, nextTick } from 'vue';
import { defaults, format, indexDocument, parse, path, repair, type Options } from '@/lib/studio/document';
import { processDocument, type Mode } from '@/lib/studio/engine';
import { session } from '@/lib/studio/session';
import { languages } from '@/lib/studio/models';
import { compare, csv, readCsv } from '@/lib/studio/transform';
import { directAction } from '@/lib/navigate';
import { searchDevTools } from '@/lib/devtools';
import DevToolsView from '@/views/DevToolsView.vue';
import JsonStudio from '@/components/studio/JsonStudio.vue';

const run = (source: string, mode: Mode = 'Format', options: Partial<Options> = {}, secondary = '') =>
  processDocument({ source, mode, secondary, options: { ...defaults, ...options } });
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('one exact source', () => {
  it('changes layout without changing the spelling or order of scalar tokens', () => {
    const raw = String.raw`{"z":1e400,"b":[9007199254740993,-0,1.00],"a":"\u0041","a":"🌳"}`;
    for (const layout of ['Beautify', 'Compact', 'Minify']) {
      const r = run(raw, 'Format', { layout, indent: 0, eol: 'CRLF', newline: true, inline: true });
      expect(r.error).toBe('');
      expect(parse(r.output).tokens).toEqual(parse(raw).tokens);
      expect(r.output.endsWith('\r\n')).toBe(true);
      expect(r.issues[0]).toContain('/a');
      expect(r.locations[0]).toBe(raw.lastIndexOf('"a"'));
    }
  });
  it('sorts only on request, preserves repeated key order and escapes Unicode explicitly', () => {
    const raw = '{"z":{"c":3,"b":2},"a":"🍏","a":1}';
    const o = { ...defaults, layout: 'Minify', order: 'Ascending', unicode: 'Escape' };
    expect(format(parse(raw), o)).toBe(String.raw`{"a":"\ud83c\udf4f","a":1,"z":{"c":3,"b":2}}`);
    expect(format(parse(raw), { ...o, recursive: true })).toContain('"z":{"b":2,"c":3}');
  });
  it('locates the selected duplicate and escapes pointer segments', () => {
    const src = '{"a/b~": [1, {"key":"A","key":"B"}]}';
    const rows = indexDocument(src, parse(src)),
      last = rows.at(-1)!;
    expect(src.slice(last.start, last.end)).toBe('"B"');
    expect(path(rows, last)).toBe('/a~1b~0/1/key');
    expect(path(rows, last, true)).toBe('$["a/b~"][1]["key"]');
    expect(last.duplicate).toBe(true);
  });
  it('does not repair comments, keywords or trailing commas inside strings', () => {
    const sample = String.raw`{text:'https://demo.test/TRUE,}', /* explanation */ enabled:True, count:1.00,}`;
    const proposed = repair(sample);
    expect(proposed.output).toContain('"https://demo.test/TRUE,}"');
    expect(proposed.output).toContain('1.00');
    expect(JSON.parse(proposed.output).enabled).toBe(true);
    expect(() => repair('{a:"unfinished}')).toThrow();
    expect(() => repair('[1 2]')).toThrow();
    expect(() => repair('{"a":1e 2}')).toThrow();
  });
  it('rejects large, deep or overly wide documents without returning partial output', () => {
    for (const bad of ['"' + 'x'.repeat(2097152) + '"', '['.repeat(257) + ']'.repeat(257), '[' + '0,'.repeat(100000) + '0]']) {
      const r = run(bad);
      expect(r.error).toBeTruthy();
      expect(r.output).toBe('');
    }
  });
  it('checks nested local schema keywords and refuses references and unknown rules', () => {
    const schema = JSON.stringify({
      type: 'array',
      items: { type: 'object', properties: { qty: { type: 'integer' } }, required: ['qty'], additionalProperties: false },
    });
    expect(run('[{"qty":1.0}]', 'Format', { schema }).issues).toEqual([]);
    expect(run('[{"qty":1.1},{"other":3}]', 'Format', { schema }).issues).toHaveLength(3);
    for (const s of ['{"$ref":"https://example.test/"}', '{"pattern":"a"}', '{"type":"bad"}'])
      expect(run('{}', 'Format', { schema: s }).error).toBeTruthy();
  });
  it('reports the schema text limit separately from repeated schema names and rules', () => {
    const error = (schema: string) => run('{}', 'Format', { schema }).error;
    expect(error(' '.repeat(65534) + '{}')).toBe('');
    expect(error(' '.repeat(65535) + '{}')).toContain('65,536');
    expect(error('{"type":"object","type":"null"}')).toContain('unique keys');
    expect(error('{"type":["object","object"]}')).toContain('Invalid type');
    expect(error('{"required":["id","id"]}')).toContain('Invalid required');
  });
});
describe('compare and convert', () => {
  it('clearly separates numeric equivalence, spelling and whitespace', () => {
    const a = '{"n":1.0}',
      b = '{ "n": 1 }';
    expect(compare(a, b, defaults).diffs).toEqual([]);
    expect(compare(a, b, { ...defaults, compare: 'As written', ignoreSpace: true }).diffs).toHaveLength(1);
    expect(compare(b, '{"n":1}', { ...defaults, compare: 'As written', ignoreSpace: true }).diffs).toHaveLength(0);
    expect(run('{"x":1,"x":2}', 'Compare', {}, '{}').error).toContain('ambiguous');
    expect(run('{}', 'Compare', {}, '{!').error).toContain('Right input');
  });
  it('matches arrays by a distinct key, refusing missing and duplicate values', () => {
    const a = '[{"id":2},{"id":1}]';
    expect(run(a, 'Compare', { matchKey: 'id' }, '[{"id":1},{"id":2}]').diffs).toHaveLength(0);
    expect(run(a, 'Compare', { matchKey: 'id' }, '[{"id":1},{"id":1}]').error).toContain('unique');
    expect(run(a, 'Compare', { matchKey: 'id' }, '[{}]').error).toBeTruthy();
    expect(run(a, 'Compare', { patch: true }, '[1e400]').output).toBe('[{"op":"replace","path":"","value":[1e400]}]');
  });
  it('protects spreadsheet cells, parses multiline quoted values and rejects duplicate headers', () => {
    expect(csv({ columns: ['x'], rows: [[' =SUM(A1)'], ['a"b']] }, defaults)).toBe('"x"\n"\' =SUM(A1)"\n"a""b"');
    expect(JSON.parse(readCsv('a,b\r\n"1,2","c\nd"\r\n', defaults))).toEqual([{ a: '1,2', b: 'c\nd' }]);
    expect(() => readCsv('x,x\n1,2', defaults)).toThrow();
    expect(run('[{"a":{"b":2},"a.b":3}]', 'Table', { flatten: true }).error).toContain('share a name');
  });
  it('applies chosen CSV record endings only between records and preserves embedded line breaks', () => {
    const data = {
      columns: ['col\nname', 'note'],
      rows: [
        ['lf', 'line1\nline2'],
        ['cr', 'line1\rline2'],
        ['crlf', 'line1\r\nline2'],
      ],
    };
    for (const eol of ['LF', 'CRLF'] as const) {
      const sep = eol === 'CRLF' ? '\r\n' : '\n';
      for (const newline of [false, true]) {
        const raw = csv(data, { ...defaults, eol, newline });
        expect(raw).toBe(
          `"col\nname","note"${sep}"lf","line1\nline2"${sep}"cr","line1\rline2"${sep}"crlf","line1\r\nline2"${newline ? sep : ''}`,
        );
        expect(JSON.parse(readCsv(raw, defaults))).toEqual([
          { 'col\nname': 'lf', note: 'line1\nline2' },
          { 'col\nname': 'cr', note: 'line1\rline2' },
          { 'col\nname': 'crlf', note: 'line1\r\nline2' },
        ]);
      }
      expect(csv(data, { ...defaults, eol, header: false, newline: false })).toBe(
        `"lf","line1\nline2"${sep}"cr","line1\rline2"${sep}"crlf","line1\r\nline2"`,
      );
    }
  });
  it('handles quotes, delimiters, Unicode, blank and trailing empty cells without mutating text', () => {
    const data = {
      columns: ['text', 'trail'],
      rows: [
        ['say "hi",বাংলা,مرحبا,🌳', ''],
        ['', ''],
      ],
    };
    for (const delimiter of [',', ';', '\t']) {
      const raw = csv(data, { ...defaults, delimiter, eol: 'CRLF', newline: true });
      expect(raw).toBe(`"text"${delimiter}"trail"\r\n"say ""hi"",বাংলা,مرحبا,🌳"${delimiter}""\r\n""${delimiter}""\r\n`);
      expect(JSON.parse(readCsv(raw, { ...defaults, delimiter }))).toEqual([
        { text: 'say "hi",বাংলা,مرحبا,🌳', trail: '' },
        { text: '', trail: '' },
      ]);
    }
  });
  it('keeps formula-like cells prefixed while leaving plain negative numbers unprefixed', () => {
    const data = {
      columns: ['v'],
      rows: [
        ['=cmd'],
        ['+1+1'],
        ['@SUM(A1)'],
        ['\t=1'],
        ['\r=1'],
        ['\n=1'],
        ['\uFEFF=1'],
        ['-SUM(A1)'],
        [' -42'],
        ['-42'],
        ['-123.45'],
        ['-0'],
      ],
    };
    expect(csv(data, { ...defaults, eol: 'CRLF', newline: false })).toBe(
      [
        '"v"',
        '"\'=cmd"',
        '"\'+1+1"',
        '"\'@SUM(A1)"',
        '"\'\t=1"',
        '"\'\r=1"',
        '"\'\n=1"',
        '"\'\uFEFF=1"',
        '"\'-SUM(A1)"',
        '"\' -42"',
        '"-42"',
        '"-123.45"',
        '"-0"',
      ].join('\r\n'),
    );
  });
  it('does not trip the 250,000-cell guard on a trailing newline at the exact cell limit', () => {
    const cols = Array.from({ length: 20 }, (_, i) => String.fromCharCode(97 + i)).join(',');
    const row = ','.repeat(19);
    const input = cols + '\n' + Array(12499).fill(row).join('\n') + '\n';
    expect(() => readCsv(input, defaults)).not.toThrow(/250,000/);
    expect(() => readCsv(input + row + '\n', defaults)).toThrow(/250,000/);
  });
  it('converts a 250,000-cell CSV without tripping JSON input limits and enforces the 8 MiB output cap', () => {
    const cols = Array.from({ length: 20 }, (_, i) => String.fromCharCode(97 + i)).join(',');
    const row = ','.repeat(19);
    const input = cols + '\n' + Array(12499).fill(row).join('\n') + '\n';
    const pretty = readCsv(input, defaults);
    expect(pretty.startsWith('[\n  {\n    "a": ""')).toBe(true);
    const parsed = JSON.parse(pretty) as Record<string, string>[];
    expect(parsed).toHaveLength(12499);
    expect(Object.keys(parsed[0]!)).toHaveLength(20);
    const minified = readCsv(input, { ...defaults, layout: 'Minify' });
    expect(minified.startsWith('[{"a":"","b":""')).toBe(true);
    expect(minified).not.toContain('\n');
    const converted = run(input, 'Convert', { from: 'csv', to: 'json', layout: 'Minify' });
    expect(converted.error).toBe('');
    expect(converted.output).toBe(minified);

    const wideCols = Array.from({ length: 20 }, (_, i) => `column_${String(i).padStart(2, '0')}_${'k'.repeat(25)}`).join(',');
    const oversize = wideCols + '\n' + Array(12000).fill(row).join('\n');
    expect(() => readCsv(oversize, defaults)).toThrow(/8 MiB/);
    expect(() => readCsv(oversize, defaults)).not.toThrow(/2 MiB|fewer values/);

    // A document that fits under 8 MiB when minified can still exceed 8 MiB when beautified with wide indentation.
    const mediumCols = Array.from({ length: 20 }, (_, i) => `c${String(i).padStart(2, '0')}_${'k'.repeat(12)}`).join(',');
    const medium = mediumCols + '\n' + Array(12000).fill(row).join('\n');
    expect(readCsv(medium, { ...defaults, layout: 'Minify' }).startsWith('[{"c00_')).toBe(true);
    expect(() => readCsv(medium, { ...defaults, layout: 'Beautify', indent: 8 })).toThrow(/8 MiB/);
  });
  it('honors layout, indent, unicode escaping, line endings and final newline when reading CSV', () => {
    const sample = 'clé,item\n"é","🍏"\n"x","y"';
    expect(readCsv(sample, { ...defaults, layout: 'Minify' })).toBe('[{"clé":"é","item":"🍏"},{"clé":"x","item":"y"}]');
    expect(readCsv(sample, { ...defaults, layout: 'Compact' })).toBe('[{"clé": "é", "item": "🍏"}, {"clé": "x", "item": "y"}]');
    expect(readCsv(sample, { ...defaults, layout: 'Minify', unicode: 'Escape', eol: 'CRLF', newline: true })).toBe(
      String.raw`[{"cl\u00e9":"\u00e9","item":"\ud83c\udf4f"},{"cl\u00e9":"x","item":"y"}]` + '\r\n',
    );
    expect(readCsv(sample, { ...defaults, layout: 'Beautify', indent: 0, eol: 'CRLF', newline: true })).toBe(
      [
        '[',
        '\t{',
        '\t\t"clé": "é",',
        '\t\t"item": "🍏"',
        '\t},',
        '\t{',
        '\t\t"clé": "x",',
        '\t\t"item": "y"',
        '\t}',
        ']',
        '',
      ].join('\r\n'),
    );
    for (const layout of ['Beautify', 'Compact', 'Minify'] as const) {
      for (const indent of [0, 2, 4]) {
        for (const unicode of ['Preserve', 'Escape', 'Unescape'] as const) {
          for (const eol of ['LF', 'CRLF'] as const) {
            for (const newline of [false, true]) {
              const o = { ...defaults, layout, indent, unicode, eol, newline };
              expect(readCsv(sample, o)).toBe(format(parse('[{"clé":"é","item":"🍏"},{"clé":"x","item":"y"}]'), o));
            }
          }
        }
      }
    }
    expect(readCsv('1,2\n3,4', { ...defaults, header: false, layout: 'Minify' })).toBe(
      '[{"column1":"1","column2":"2"},{"column1":"3","column2":"4"}]',
    );
    expect(() => readCsv('a,b\n1', defaults)).toThrow(/same number of columns/);
    expect(() => readCsv('a\n"open', defaults)).toThrow(/Close the quoted CSV field/);
    expect(() => readCsv('a\n"ok"extra', defaults)).toThrow(/Unexpected quote or text/);
  });
  it('distinguishes large integers, negative zero spellings, overflow exponents and leading-zero strings', () => {
    expect(compare('9007199254740993', '9007199254740992', defaults).diffs).toHaveLength(1);
    expect(compare('1e400', '1e401', defaults).diffs).toHaveLength(1);
    expect(compare('"00123"', '123', defaults).diffs).toHaveLength(1);
    expect(compare('-0', '0', defaults).diffs).toHaveLength(0);
    expect(compare('-0', '0', { ...defaults, compare: 'As written', ignoreSpace: true }).diffs).toHaveLength(1);
  });
  it('round trips JSON Lines without rounding and refuses a malformed record', () => {
    const source = '[{"x":1e400},{"id":9007199254740993}]';
    const lines = run(source, 'Convert', { to: 'jsonl' }).output;
    expect(run(lines, 'Convert', { from: 'jsonl', to: 'json', layout: 'Minify' }).output).toBe(source);
    expect(run(lines + '\n!', 'Convert', { from: 'jsonl', to: 'json' }).error).toContain('Record 3');
  });
});
describe('generation', () => {
  it('infers nested optional fields across every selected row', () => {
    const input = '{"data":[{"item":{"n":1}},{"item":{"a":true}}]}';
    const r = run(input, 'Generate Code', { scope: 1, immutable: true, alias: true });
    expect(r.output).toContain('export type InvoiceRecord =');
    expect(r.output).toContain('readonly n?: number;');
    expect(r.output).toContain('readonly a?: boolean;');
    expect(run(input, 'Generate Code', { target: 'Dart', scope: 1, methods: true, copyWith: true }).output).toContain(
      'InvoiceRecord_1_item.fromJson(',
    );
    expect(run(input, 'Generate Code', { target: 'PHP', scope: 1, namespace: 'Demo', methods: true }).output).toContain(
      'namespace Demo;',
    );
  });
  it('quotes SQL names for each dialect and never uses an inferred primary key', () => {
    const o = { target: 'SQL INSERT', sql: 'Both' };
    for (const dialect of ['PostgreSQL', 'SQLite', 'MySQL']) {
      const output = run('{"id":1,"name":"O\'Reilly"}', 'Generate Code', { ...o, dialect, primary: 'id' }).output;
      expect(output).toContain(dialect === 'MySQL' ? '\x60id\x60 BIGINT PRIMARY KEY' : '"id" BIGINT PRIMARY KEY');
      expect(output).toContain("'O''Reilly'");
    }
    expect(run('{"id":1}', 'Generate Code', o).output).not.toContain('PRIMARY KEY');
  });
  it('produces a model for each advertised target and rejects repeated keys', () => {
    for (const target of languages) {
      const r = run('[{"id":1,"name":"Ada"},{"id":2,"name":null}]', 'Generate Code', { target });
      expect(r.error, target).toBe('');
      expect(r.output, target).toMatch(/name/i);
      expect(run('{"n":1,"n":2}', 'Generate Code', { target }).error, target).toBeTruthy();
    }
  });
});
describe('workspace integration', () => {
  it('keeps old search phrases and one catalogue entry', () => {
    for (const phrase of [
      'JSON Studio',
      'JSON formatter',
      'JSON validator',
      'JSON diff',
      'Code from JSON',
      'Structured Data',
      'JSON to TypeScript',
    ]) {
      expect(
        searchDevTools(phrase).map((t) => t.id),
        phrase,
      ).toEqual(['structured']);
      expect(directAction(phrase)?.tool, phrase).toBe('developer-tools');
    }
  });
  it('keeps source data when switching modes and developer tools, with one active set of controls', async () => {
    const w = mount(DevToolsView);
    const src = '{"a":1}';
    await w.get('#u01-input').setValue(src);
    await w.get('[data-testid="tool-tab-text"]').trigger('click');
    expect(w.findAll('[data-testid="copy-output-btn"]')).toHaveLength(1);
    await w.get('[data-testid="tool-tab-structured"]').trigger('click');
    expect((w.get('#u01-input').element as HTMLTextAreaElement).value).toBe(src);
    await w
      .get('nav.modes')
      .findAll('button')
      .find((b) => b.text() === 'Generate Code')!
      .trigger('click');
    expect((w.get('#u02-input').element as HTMLTextAreaElement).value).toBe(src);
    w.unmount();
  });
  it('names every mode for a narrow window, where only its icon is drawn', () => {
    const w = mount(JsonStudio, { props: { initial: 'structured' } });
    for (const b of w.get('nav.modes').findAll('button')) {
      expect(b.attributes('aria-label')).toBe(b.text());
      expect(b.attributes('title')).toBe(b.text());
      expect(b.find('svg').exists()).toBe(true);
    }
    w.unmount();
  });
  it('colours what a comparison added and removed without changing its text', async () => {
    const w = mount(JsonStudio, { props: { initial: 'compare' } });
    await w.get('#u01-input').setValue('{"a":1,"b":2}');
    await w.get('#u01-secondary').setValue('{"a":1,"b":3}');
    await vi.waitFor(() => expect(w.findAll('[data-testid="preview-output"] .less')).toHaveLength(1));
    const shown = w.get('[data-testid="preview-output"]');
    expect(shown.findAll('.more')).toHaveLength(1);
    expect(shown.element.textContent!.trimEnd()).toBe(run('{"a":1,"b":2}', 'Compare', {}, '{"a":1,"b":3}').output.trimEnd());
    w.unmount();
  });
  it('cancels a superseded preview and discards late answers', async () => {
    vi.useFakeTimers();
    const workers: { terminate: ReturnType<typeof vi.fn>; onmessage: (e: unknown) => void }[] = [];
    vi.stubGlobal(
      'Worker',
      class {
        terminate = vi.fn();
        onmessage = () => {};
        constructor() {
          workers.push(this);
        }
        postMessage() {}
      },
    );
    const w = mount(JsonStudio, { props: { initial: 'structured' } });
    await w.get('#u01-input').setValue('"' + 'a'.repeat(4500) + '"');
    await vi.advanceTimersByTimeAsync(230);
    await w.get('#u01-input').setValue('{"ok":1}');
    await nextTick();
    expect(workers[0]!.terminate).toHaveBeenCalled();
    workers[0]!.onmessage({ data: run('null') });
    await flushPromises();
    expect(w.get('[data-testid="preview-output"]').text()).toContain('"ok"');
    w.unmount();
  });
  it('switches from inline execution at 4,095 characters to debounced worker execution at 4,096 and 4,097', async () => {
    vi.useFakeTimers();
    const workers: { terminate: ReturnType<typeof vi.fn>; onmessage: (e: unknown) => void }[] = [];
    vi.stubGlobal(
      'Worker',
      class {
        terminate = vi.fn();
        onmessage = () => {};
        constructor() {
          workers.push(this);
        }
        postMessage() {}
      },
    );
    const w = mount(JsonStudio, { props: { initial: 'structured' } });
    const makeJson = (len: number) => '"' + 'a'.repeat(len - 2) + '"';
    await w.get('#u01-input').setValue(makeJson(4095));
    await nextTick();
    expect(workers).toHaveLength(0);
    expect(w.get('[data-testid="preview-output"]').text()).toContain('a'.repeat(10));

    await w.get('#u01-input').setValue(makeJson(4096));
    await nextTick();
    expect(workers).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(220);
    expect(workers).toHaveLength(1);

    await w.get('#u01-input').setValue(makeJson(4097));
    await nextTick();
    expect(workers[0]!.terminate).toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(220);
    expect(workers).toHaveLength(2);
    w.unmount();
  });
  it('debounces rapid edits in Table mode and discards late worker answers and errors', async () => {
    vi.useFakeTimers();
    const workers: {
      terminate: ReturnType<typeof vi.fn>;
      postMessage: ReturnType<typeof vi.fn>;
      onmessage: ((e: unknown) => void) | null;
      onerror: (() => void) | null;
    }[] = [];
    vi.stubGlobal(
      'Worker',
      class {
        terminate = vi.fn();
        postMessage = vi.fn();
        onmessage: ((e: unknown) => void) | null = null;
        onerror: (() => void) | null = null;
        constructor() {
          workers.push(this);
        }
      },
    );
    let s!: ReturnType<typeof session>;
    const host = mount(
      defineComponent({
        setup() {
          s = session(false);
          return () => null;
        },
      }),
    );
    s.mode.value = 'Table';
    await nextTick();

    for (const text of ['[{"a":1}]', '[{"a":12}]', '[{"a":123}]']) {
      s.source.value = text;
      await nextTick();
      await vi.advanceTimersByTimeAsync(100);
    }
    expect(workers).toHaveLength(0);
    expect(s.busy.value).toBe(true);
    expect(s.result.value.output).toBe('');
    expect(s.result.value.data).toBeNull();

    await vi.advanceTimersByTimeAsync(120);
    expect(workers).toHaveLength(1);
    expect(workers[0]!.postMessage).toHaveBeenCalledWith(expect.objectContaining({ source: '[{"a":123}]', mode: 'Table' }));

    // Newer edit while worker is running must clear output, terminate worker and ignore late replies/errors.
    const firstWorker = workers[0]!;
    s.source.value = '[{"a":999}]';
    await nextTick();
    expect(firstWorker.terminate).toHaveBeenCalledTimes(1);
    firstWorker.onmessage?.({ data: run('[{"a":123}]', 'Table') });
    firstWorker.onerror?.();
    await flushPromises();
    expect(s.result.value.output).toBe('');
    expect(s.result.value.error).toBe('');
    expect(s.result.value.data).toBeNull();

    await vi.advanceTimersByTimeAsync(220);
    expect(workers).toHaveLength(2);
    const secondWorker = workers[1]!;
    secondWorker.onmessage?.({ data: run('[{"a":999}]', 'Table') });
    await flushPromises();
    expect(s.busy.value).toBe(false);
    expect(s.result.value.output).toBe('"a"\n"999"');
    expect(s.result.value.data?.rows).toEqual([['999']]);

    // Switching mode while a Table worker is pending must discard its late response.
    s.source.value = '[{"b":2}]';
    await nextTick();
    await vi.advanceTimersByTimeAsync(220);
    expect(workers).toHaveLength(3);
    const thirdWorker = workers[2]!;
    s.mode.value = 'Format';
    await nextTick();
    expect(thirdWorker.terminate).toHaveBeenCalledTimes(1);
    thirdWorker.onmessage?.({ data: run('[{"b":2}]', 'Table') });
    await flushPromises();
    expect(s.result.value.data).toBeNull();
    expect(s.result.value.output).toContain('"b": 2');

    // Same-tick edit before Vue flushes watchers must also reject an arriving worker reply.
    s.mode.value = 'Table';
    await nextTick();
    expect(workers).toHaveLength(3);
    s.run(true);
    expect(workers).toHaveLength(4);
    const fourthWorker = workers[3]!;
    s.source.value = '[{"b":3}]';
    fourthWorker.onmessage?.({ data: run('[{"b":2}]', 'Table') });
    expect(s.result.value.output).toBe('');
    expect(s.result.value.data).toBeNull();
    await nextTick();
    expect(fourthWorker.terminate).toHaveBeenCalledTimes(1);

    // Cancelling clears pending timers and discards late replies.
    s.cancel();
    await vi.advanceTimersByTimeAsync(300);
    expect(workers).toHaveLength(4);
    fourthWorker.onmessage?.({ data: run('[{"b":2}]', 'Table') });
    await flushPromises();
    expect(s.busy.value).toBe(false);
    expect(s.result.value.output).toBe('');
    expect(s.result.value.data).toBeNull();
    host.unmount();
  });
  it('keeps copy and save disabled while Table mode is debouncing or cancelled', async () => {
    vi.useFakeTimers();
    const workers: {
      terminate: ReturnType<typeof vi.fn>;
      onmessage: ((e: unknown) => void) | null;
    }[] = [];
    vi.stubGlobal(
      'Worker',
      class {
        terminate = vi.fn();
        onmessage: ((e: unknown) => void) | null = null;
        constructor() {
          workers.push(this);
        }
        postMessage() {}
      },
    );
    const w = mount(JsonStudio, { props: { initial: 'structured' } });
    await w
      .get('nav.modes')
      .findAll('button')
      .find((b) => b.text() === 'Table')!
      .trigger('click');
    await w.get('#u01-input').setValue('[{"a":1}]');
    await nextTick();
    expect(workers).toHaveLength(0);
    expect((w.get('[data-testid="copy-output-btn"]').element as HTMLButtonElement).disabled).toBe(true);
    expect((w.get('[data-testid="save-output-btn"]').element as HTMLButtonElement).disabled).toBe(true);

    await vi.advanceTimersByTimeAsync(220);
    expect(workers).toHaveLength(1);
    expect((w.get('[data-testid="copy-output-btn"]').element as HTMLButtonElement).disabled).toBe(true);

    workers[0]!.onmessage?.({ data: run('[{"a":1}]', 'Table') });
    await flushPromises();
    expect((w.get('[data-testid="copy-output-btn"]').element as HTMLButtonElement).disabled).toBe(false);
    expect((w.get('[data-testid="save-output-btn"]').element as HTMLButtonElement).disabled).toBe(false);

    // Editing again immediately clears stale output and disables copy/save until the new worker replies.
    await w.get('#u01-input').setValue('[{"a":2}]');
    await nextTick();
    expect((w.get('[data-testid="copy-output-btn"]').element as HTMLButtonElement).disabled).toBe(true);
    expect((w.get('[data-testid="save-output-btn"]').element as HTMLButtonElement).disabled).toBe(true);

    // Cancelling while debouncing marks the preview paused and never spawns the cancelled worker.
    await w
      .findAll('button')
      .find((b) => b.text() === 'Cancel')!
      .trigger('click');
    await vi.advanceTimersByTimeAsync(300);
    expect(workers).toHaveLength(1);
    expect((w.get('[data-testid="copy-output-btn"]').element as HTMLButtonElement).disabled).toBe(true);
    expect((w.get('[data-testid="save-output-btn"]').element as HTMLButtonElement).disabled).toBe(true);
    w.unmount();
  });
});
