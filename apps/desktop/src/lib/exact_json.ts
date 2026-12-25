/** JSON taken apart without reading numbers as floating point or dropping names that are written twice. */

/** Deeper than this, laying the text out would need more room than the page has. */
const DEEPEST = 256;

export type JsonNode =
  | { kind: 'object'; entries: [name: string, value: JsonNode][] }
  | { kind: 'array'; items: JsonNode[] }
  | { kind: 'string'; value: string }
  /** The digits exactly as written. */
  | { kind: 'number'; text: string }
  | { kind: 'boolean'; value: boolean }
  | { kind: 'null' };

export type JsonRead =
  /** `tokens` are the pieces of the text as written; `repeated` the names that one object holds twice. */
  | { ok: true; root: JsonNode; tokens: string[]; repeated: string[] }
  | { ok: false; error: string; line?: number; column?: number };

export interface JsonSyntaxError {
  line: number;
  column: number;
  message: string;
}

/** Finds the 1-based line and column of the first JSON syntax error independently of the JS engine. */
export function locateJsonError(input: string): JsonSyntaxError | null {
  let at = 0;
  let line = 1;
  let column = 1;
  const len = input.length;

  const fail = (message: string): JsonSyntaxError => ({ line, column, message });

  const advance = () => {
    const ch = input[at]!;
    at += 1;
    if (ch === '\r') {
      if (at < len && input[at] === '\n') at += 1;
      line += 1;
      column = 1;
    } else if (ch === '\n') {
      line += 1;
      column = 1;
    } else {
      column += 1;
    }
  };

  const skipSpace = () => {
    while (at < len) {
      const ch = input[at]!;
      if (ch === ' ' || ch === '\t' || ch === '\n' || ch === '\r') advance();
      else break;
    }
  };

  const isHex = (ch: string) => (ch >= '0' && ch <= '9') || (ch >= 'a' && ch <= 'f') || (ch >= 'A' && ch <= 'F');

  const isDigit = (ch: string) => ch >= '0' && ch <= '9';

  const parseString = (): JsonSyntaxError | null => {
    advance(); // opening "
    while (at < len) {
      const ch = input[at]!;
      const code = input.charCodeAt(at);
      if (ch === '"') {
        advance();
        return null;
      }
      if (code < 0x20) {
        return fail('Unescaped control character in string');
      }
      if (ch === '\\') {
        advance();
        if (at >= len) return fail('Unterminated escape sequence in string');
        const esc = input[at]!;
        if ('"\\/bfnrt'.includes(esc)) {
          advance();
        } else if (esc === 'u') {
          advance();
          for (let i = 0; i < 4; i += 1) {
            if (at >= len) return fail('Incomplete Unicode escape sequence');
            if (!isHex(input[at]!)) return fail(`Invalid Unicode escape digit '${input[at]!}'`);
            advance();
          }
        } else {
          return fail(`Invalid escape character '\\${esc}'`);
        }
      } else {
        advance();
      }
    }
    return fail('Unterminated string');
  };

  const parseNumber = (): JsonSyntaxError | null => {
    if (input[at] === '-') {
      advance();
      if (at >= len || !isDigit(input[at]!)) return fail("Expected digit after '-'");
    }
    if (at >= len || !isDigit(input[at]!)) return fail('Expected digit in number');
    if (input[at] === '0') {
      advance();
      if (at < len && isDigit(input[at]!)) return fail('Leading zeros are not allowed in JSON numbers');
    } else {
      while (at < len && isDigit(input[at]!)) advance();
    }
    if (at < len && input[at] === '.') {
      advance();
      if (at >= len || !isDigit(input[at]!)) return fail('Expected digit after decimal point');
      while (at < len && isDigit(input[at]!)) advance();
    }
    if (at < len && (input[at] === 'e' || input[at] === 'E')) {
      advance();
      if (at < len && (input[at] === '+' || input[at] === '-')) advance();
      if (at >= len || !isDigit(input[at]!)) return fail('Expected digit in exponent');
      while (at < len && isDigit(input[at]!)) advance();
    }
    return null;
  };

  const parseKeyword = (word: string): JsonSyntaxError | null => {
    for (let i = 0; i < word.length; i += 1) {
      if (at >= len || input[at] !== word[i]) {
        return fail(`Unexpected token while reading '${word}'`);
      }
      advance();
    }
    return null;
  };

  const parseValue = (depth: number): JsonSyntaxError | null => {
    skipSpace();
    if (at >= len) return fail('Unexpected end of JSON input');
    const ch = input[at]!;
    if (ch === '{') {
      if (depth >= DEEPEST) return fail(`This JSON is nested more than ${DEEPEST} levels deep`);
      advance();
      skipSpace();
      if (at >= len) return fail('Unexpected end of JSON input in object');
      if (input[at] === '}') {
        advance();
        return null;
      }
      while (true) {
        skipSpace();
        if (at >= len) return fail('Unexpected end of JSON input in object');
        const next = input[at]!;
        if (next === '}') return fail("Trailing comma before '}'");
        if (next === "'") return fail('Single quotes are not valid in JSON; use double quotes');
        if (next !== '"') return fail('Expected double-quoted property name');
        const keyErr = parseString();
        if (keyErr) return keyErr;
        skipSpace();
        if (at >= len || input[at] !== ':') return fail("Expected ':' after property name");
        advance();
        const valErr = parseValue(depth + 1);
        if (valErr) return valErr;
        skipSpace();
        if (at >= len) return fail('Unexpected end of JSON input in object');
        if (input[at] === '}') {
          advance();
          return null;
        }
        if (input[at] === ',') {
          advance();
          continue;
        }
        return fail("Expected ',' or '}' in object");
      }
    }
    if (ch === '[') {
      if (depth >= DEEPEST) return fail(`This JSON is nested more than ${DEEPEST} levels deep`);
      advance();
      skipSpace();
      if (at >= len) return fail('Unexpected end of JSON input in array');
      if (input[at] === ']') {
        advance();
        return null;
      }
      while (true) {
        skipSpace();
        if (at >= len) return fail('Unexpected end of JSON input in array');
        if (input[at] === ']') return fail("Trailing comma before ']'");
        const itemErr = parseValue(depth + 1);
        if (itemErr) return itemErr;
        skipSpace();
        if (at >= len) return fail('Unexpected end of JSON input in array');
        if (input[at] === ']') {
          advance();
          return null;
        }
        if (input[at] === ',') {
          advance();
          continue;
        }
        return fail("Expected ',' or ']' in array");
      }
    }
    if (ch === '"') return parseString();
    if (ch === '-' || isDigit(ch)) return parseNumber();
    if (ch === 't') return parseKeyword('true');
    if (ch === 'f') return parseKeyword('false');
    if (ch === 'n') return parseKeyword('null');
    if (ch === "'") return fail('Single quotes are not valid in JSON; use double quotes');
    return fail(`Unexpected character '${ch}'`);
  };

  const err = parseValue(0);
  if (err) return err;
  skipSpace();
  if (at < len) return fail('Unexpected trailing content');
  return null;
}

export function readJson(input: string): JsonRead {
  try {
    // Only for the check and its message. The values are taken from the text itself.
    JSON.parse(input);
  } catch (e) {
    const located = locateJsonError(input);
    if (located) {
      return {
        ok: false,
        error: `Line ${located.line}, column ${located.column}: ${located.message}`,
        line: located.line,
        column: located.column,
      };
    }
    return { ok: false, error: e instanceof Error ? e.message : 'Invalid JSON' };
  }
  const tokens = input.match(/"[^"\\]*(?:\\.[^"\\]*)*"|[{}[\]:,]|[^\s{}[\]:,"]+/g) ?? [];
  const repeated = new Set<string>();
  let at = 0;
  const value = (depth: number): JsonNode | null => {
    const token = tokens[at++]!;
    if (token === '{' || token === '[') {
      if (depth >= DEEPEST) return null;
      const end = token === '{' ? '}' : ']';
      const entries: [string, JsonNode][] = [];
      const items: JsonNode[] = [];
      const names = new Set<string>();
      while (tokens[at] !== end) {
        let name = '';
        if (token === '{') {
          name = JSON.parse(tokens[at]!) as string;
          if (names.has(name)) repeated.add(name);
          names.add(name);
          at += 2;
        }
        const child = value(depth + 1);
        if (!child) return null;
        if (token === '{') entries.push([name, child]);
        else items.push(child);
        if (tokens[at] === ',') at += 1;
      }
      at += 1;
      return token === '{' ? { kind: 'object', entries } : { kind: 'array', items };
    }
    if (token.startsWith('"')) return { kind: 'string', value: JSON.parse(token) as string };
    if (token === 'true' || token === 'false') return { kind: 'boolean', value: token === 'true' };
    return token === 'null' ? { kind: 'null' } : { kind: 'number', text: token };
  };
  const root = value(0);
  return root
    ? { ok: true, root, tokens, repeated: [...repeated] }
    : { ok: false, error: `This JSON is nested more than ${DEEPEST} levels deep.` };
}

/** Lays tokens out again; `indent` 0 puts everything on one line. */
export function writeJson(tokens: string[], indent: number): string {
  let out = '';
  let depth = 0;
  const line = () => (indent ? `\n${' '.repeat(indent * depth)}` : '');
  for (let i = 0; i < tokens.length; i += 1) {
    const token = tokens[i]!;
    if (token === '{' || token === '[') {
      const next = tokens[i + 1];
      if (next === '}' || next === ']') {
        out += token + next;
        i += 1;
      } else {
        depth += 1;
        out += token + line();
      }
    } else if (token === '}' || token === ']') {
      depth -= 1;
      out += line() + token;
    } else if (token === ',') out += token + line();
    else if (token === ':') out += indent ? ': ' : ':';
    else out += token;
  }
  return out;
}

/** A value written on one line, with its digits unchanged. */
export function compactJson(node: JsonNode): string {
  switch (node.kind) {
    case 'object':
      return `{${node.entries.map(([name, value]) => `${JSON.stringify(name)}:${compactJson(value)}`).join(',')}}`;
    case 'array':
      return `[${node.items.map(compactJson).join(',')}]`;
    case 'number':
      return node.text;
    case 'null':
      return 'null';
    default:
      return JSON.stringify(node.value);
  }
}

export type JsonDiffKind = 'added' | 'removed' | 'changed';

export interface JsonDiffEntry {
  kind: JsonDiffKind;
  /** RFC 6901 JSON Pointer path ("" for root, "/added", "/nested/key", "/items/0"). */
  path: string;
  left?: string;
  right?: string;
}

export type JsonSemanticCompare =
  | {
      ok: true;
      equal: boolean;
      diffs: JsonDiffEntry[];
      leftRepeated: string[];
      rightRepeated: string[];
    }
  | {
      ok: false;
      side: 'left' | 'right';
      error: string;
      line?: number;
      column?: number;
    };

function stripBom(text: string): string {
  return text.charCodeAt(0) === 0xfeff ? text.slice(1) : text;
}

function joinPointer(base: string, segment: string | number): string {
  const escaped = String(segment).replace(/~/g, '~0').replace(/\//g, '~1');
  return `${base}/${escaped}`;
}

/** Exact decimal representation of a JSON number so large integers and exponents never lose precision. */
function canonicalJsonNumber(text: string): string {
  let s = text;
  let negative = false;
  if (s.startsWith('-')) {
    negative = true;
    s = s.slice(1);
  }
  const eIdx = s.search(/[eE]/);
  let mantissa = s;
  let exp = 0n;
  if (eIdx !== -1) {
    mantissa = s.slice(0, eIdx);
    exp = BigInt(s.slice(eIdx + 1));
  }
  const dotIdx = mantissa.indexOf('.');
  let digits = mantissa;
  if (dotIdx !== -1) {
    const fracLen = mantissa.length - dotIdx - 1;
    digits = mantissa.slice(0, dotIdx) + mantissa.slice(dotIdx + 1);
    exp -= BigInt(fracLen);
  }
  digits = digits.replace(/^0+/, '');
  if (digits.length === 0) return '0';
  const trimmed = digits.replace(/0+$/, '');
  exp += BigInt(digits.length - trimmed.length);
  return `${negative ? '-' : ''}${trimmed}e${exp.toString()}`;
}

function diffNodes(left: JsonNode, right: JsonNode, path: string, out: JsonDiffEntry[]) {
  if (left.kind !== right.kind) {
    out.push({ kind: 'changed', path, left: compactJson(left), right: compactJson(right) });
    return;
  }
  switch (left.kind) {
    case 'null':
      return;
    case 'boolean':
      if (left.value !== (right as { kind: 'boolean'; value: boolean }).value) {
        out.push({ kind: 'changed', path, left: compactJson(left), right: compactJson(right) });
      }
      return;
    case 'string':
      if (left.value !== (right as { kind: 'string'; value: string }).value) {
        out.push({ kind: 'changed', path, left: compactJson(left), right: compactJson(right) });
      }
      return;
    case 'number': {
      const rightNum = right as { kind: 'number'; text: string };
      if (canonicalJsonNumber(left.text) !== canonicalJsonNumber(rightNum.text)) {
        out.push({ kind: 'changed', path, left: left.text, right: rightNum.text });
      }
      return;
    }
    case 'array': {
      const rightArr = right as { kind: 'array'; items: JsonNode[] };
      const shared = Math.min(left.items.length, rightArr.items.length);
      for (let i = 0; i < shared; i += 1) {
        diffNodes(left.items[i]!, rightArr.items[i]!, joinPointer(path, i), out);
      }
      for (let i = shared; i < left.items.length; i += 1) {
        out.push({ kind: 'removed', path: joinPointer(path, i), left: compactJson(left.items[i]!) });
      }
      for (let i = shared; i < rightArr.items.length; i += 1) {
        out.push({ kind: 'added', path: joinPointer(path, i), right: compactJson(rightArr.items[i]!) });
      }
      return;
    }
    case 'object': {
      const rightObj = right as { kind: 'object'; entries: [string, JsonNode][] };
      const leftMap = new Map<string, JsonNode>(left.entries);
      const rightMap = new Map<string, JsonNode>(rightObj.entries);
      for (const [key, leftVal] of leftMap) {
        const nextPath = joinPointer(path, key);
        if (!rightMap.has(key)) {
          out.push({ kind: 'removed', path: nextPath, left: compactJson(leftVal) });
        } else {
          diffNodes(leftVal, rightMap.get(key)!, nextPath, out);
        }
      }
      for (const [key, rightVal] of rightMap) {
        if (!leftMap.has(key)) {
          out.push({ kind: 'added', path: joinPointer(path, key), right: compactJson(rightVal) });
        }
      }
      return;
    }
  }
}

/** Compares two JSON documents structurally, ignoring object key order while preserving exact numbers. */
export function compareJsonSemantic(leftText: string, rightText: string): JsonSemanticCompare {
  const left = readJson(stripBom(leftText));
  if (!left.ok) {
    return { ok: false, side: 'left', error: left.error, line: left.line, column: left.column };
  }
  const right = readJson(stripBom(rightText));
  if (!right.ok) {
    return { ok: false, side: 'right', error: right.error, line: right.line, column: right.column };
  }
  const diffs: JsonDiffEntry[] = [];
  diffNodes(left.root, right.root, '', diffs);
  return {
    ok: true,
    equal: diffs.length === 0,
    diffs,
    leftRepeated: left.repeated,
    rightRepeated: right.repeated,
  };
}
