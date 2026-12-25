import { describe, expect, it } from 'vitest';
import { compareJsonSemantic, locateJsonError, readJson } from '@/lib/exact_json';

describe('readJson reports exact 1-based line and column for invalid JSON', () => {
  const cases: { name: string; input: string; line: number; column: number }[] = [
    { name: 'empty input', input: '', line: 1, column: 1 },
    { name: 'trailing comma in object', input: '{\n  "a": 1,\n}', line: 3, column: 1 },
    { name: 'missing colon', input: '{\n  "a" 1\n}', line: 2, column: 7 },
    { name: 'unquoted key', input: '{\n  a: 1\n}', line: 2, column: 3 },
    { name: 'single quotes', input: "{'a': 1}", line: 1, column: 2 },
    { name: 'raw newline in unterminated string', input: '{\n  "a": "hello\n"}', line: 2, column: 14 },
    { name: 'invalid escape \\q', input: '{\n  "a": "\\q"\n}', line: 2, column: 10 },
    { name: 'leading zero 01', input: '{\n  "a": 01\n}', line: 2, column: 9 },
    { name: 'trailing garbage', input: '{"a": 1}\ntrailing', line: 2, column: 1 },
    { name: 'unexpected @ token', input: '{\n  "a": 1,\n  "b": @\n}', line: 3, column: 8 },
    { name: 'invalid unicode escape \\u12G4', input: '{"a":"\\u12G4"}', line: 1, column: 11 },
  ];

  for (const tc of cases) {
    it(`locates ${tc.name} at line ${tc.line}, column ${tc.column}`, () => {
      const located = locateJsonError(tc.input);
      expect(located).not.toBeNull();
      expect(located?.line).toBe(tc.line);
      expect(located?.column).toBe(tc.column);

      const res = readJson(tc.input);
      expect(res.ok).toBe(false);
      if (!res.ok) {
        expect(res.line).toBe(tc.line);
        expect(res.column).toBe(tc.column);
        expect(res.error).toContain(`Line ${tc.line}, column ${tc.column}:`);
      }
    });
  }

  it('locates trailing comma in arrays and handles CRLF line endings', () => {
    const arr = readJson('[\r\n  1,\r\n  2,\r\n]');
    expect(arr.ok).toBe(false);
    if (!arr.ok) {
      expect(arr.line).toBe(4);
      expect(arr.column).toBe(1);
    }
  });
});

describe('compareJsonSemantic performs structural comparison', () => {
  it('reports 1 added key when inserting at the start of a 20-key object', () => {
    const baseEntries: Record<string, number> = {};
    for (let i = 1; i <= 20; i += 1) baseEntries[`k${i}`] = i;
    const left = JSON.stringify(baseEntries, null, 2);
    const right = JSON.stringify({ added: 'new', ...baseEntries }, null, 2);

    const cmp = compareJsonSemantic(left, right);
    expect(cmp.ok).toBe(true);
    if (cmp.ok) {
      expect(cmp.equal).toBe(false);
      expect(cmp.diffs).toEqual([{ kind: 'added', path: '/added', right: '"new"' }]);
    }
  });

  it('treats reordered object keys as equal', () => {
    const cmp = compareJsonSemantic('{"a": 1, "b": {"x": true, "y": null}}', '{"b": {"y": null, "x": true}, "a": 1}');
    expect(cmp.ok).toBe(true);
    if (cmp.ok) {
      expect(cmp.equal).toBe(true);
      expect(cmp.diffs).toEqual([]);
    }
  });

  it('distinguishes large integers beyond Number.MAX_SAFE_INTEGER and equates equivalent decimals', () => {
    const diff = compareJsonSemantic('{"id": 9007199254740993}', '{"id": 9007199254740992}');
    expect(diff.ok).toBe(true);
    if (diff.ok) {
      expect(diff.equal).toBe(false);
      expect(diff.diffs).toEqual([{ kind: 'changed', path: '/id', left: '9007199254740993', right: '9007199254740992' }]);
    }

    const equiv = compareJsonSemantic('{"a": 1, "b": 12.00e-1, "z": -0}', '{"a": 1.0, "b": 1.2, "z": 0}');
    expect(equiv.ok).toBe(true);
    if (equiv.ok) {
      expect(equiv.equal).toBe(true);
      expect(equiv.diffs).toEqual([]);
    }
  });

  it('reports nested path changes and array additions/removals/changes', () => {
    const nested = compareJsonSemantic(
      '{"user": {"name": "Ada", "roles": ["admin", "ops"]}, "a/b~c": 1}',
      '{"user": {"name": "Grace", "roles": ["admin", "dev", "qa"]}, "a/b~c": 2}',
    );
    expect(nested.ok).toBe(true);
    if (nested.ok) {
      expect(nested.equal).toBe(false);
      expect(nested.diffs).toEqual([
        { kind: 'changed', path: '/user/name', left: '"Ada"', right: '"Grace"' },
        { kind: 'changed', path: '/user/roles/1', left: '"ops"', right: '"dev"' },
        { kind: 'added', path: '/user/roles/2', right: '"qa"' },
        { kind: 'changed', path: '/a~1b~0c', left: '1', right: '2' },
      ]);
    }
  });

  it('preserves duplicate key notes and handles BOM and CRLF', () => {
    const dups = compareJsonSemantic('{"a": 1, "a": 2}', '{"a": 2}');
    expect(dups.ok).toBe(true);
    if (dups.ok) {
      expect(dups.equal).toBe(true);
      expect(dups.leftRepeated).toEqual(['a']);
      expect(dups.rightRepeated).toEqual([]);
    }

    const bomCrlf = compareJsonSemantic('\uFEFF{\r\n  "msg": "hi 👋",\r\n  "n": 1\r\n}', '{\n  "n": 1,\n  "msg": "hi 👋"\n}');
    expect(bomCrlf.ok).toBe(true);
    if (bomCrlf.ok) {
      expect(bomCrlf.equal).toBe(true);
      expect(bomCrlf.diffs).toEqual([]);
    }
  });

  it('reports which side failed with line and column on invalid JSON', () => {
    const badRight = compareJsonSemantic('{"a": 1}', '{\n  "a": @\n}');
    expect(badRight.ok).toBe(false);
    if (!badRight.ok) {
      expect(badRight.side).toBe('right');
      expect(badRight.line).toBe(2);
      expect(badRight.column).toBe(8);
      expect(badRight.error).toContain('Line 2, column 8:');
    }
  });
});
