/** Pure offline text transforms, Unicode inspection, line operations, statistics and safe pipelines. */

const utf8Encoder = new TextEncoder();
const utf8Decoder = new TextDecoder('utf-8', { fatal: true });

export function utf8Bytes(text: string): number {
  return utf8Encoder.encode(text).byteLength;
}

export interface TextOpResult {
  ok: boolean;
  output: string;
  error: string | null;
  errorOffset: number | null;
  warnings: string[];
}

const okResult = (output: string, warnings: string[] = []): TextOpResult => ({
  ok: true,
  output,
  error: null,
  errorOffset: null,
  warnings,
});

const errResult = (error: string, errorOffset: number | null = null, warnings: string[] = []): TextOpResult => ({
  ok: false,
  output: '',
  error,
  errorOffset,
  warnings,
});

/* ─────────────────────────── URL & query editor ─────────────────────────── */

export interface QueryPair {
  key: string;
  value: string;
  hasEquals: boolean;
}

export interface ParsedQuery {
  prefix: string;
  pairs: QueryPair[];
  fragment: string;
}

function rfc3986EncodeByte(b: number): string {
  return '%' + b.toString(16).toUpperCase().padStart(2, '0');
}

export function encodeUrlComponentStrict(input: string, formPlus = false): string {
  const bytes = utf8Encoder.encode(input);
  let out = '';
  for (const b of bytes) {
    if (
      (b >= 0x41 && b <= 0x5a) ||
      (b >= 0x61 && b <= 0x7a) ||
      (b >= 0x30 && b <= 0x39) ||
      b === 0x2d ||
      b === 0x5f ||
      b === 0x2e ||
      b === 0x7e
    ) {
      out += String.fromCharCode(b);
    } else if (formPlus && b === 0x20) {
      out += '+';
    } else {
      out += rfc3986EncodeByte(b);
    }
  }
  return out;
}

export function decodeUrlComponentStrict(input: string, formPlus = false): TextOpResult {
  const bytes: number[] = [];
  for (let i = 0; i < input.length; i += 1) {
    const ch = input[i]!;
    if (formPlus && ch === '+') {
      bytes.push(0x20);
      continue;
    }
    if (ch === '%') {
      if (i + 2 >= input.length) {
        return errResult(`Incomplete percent-escape at character ${i + 1}.`, i);
      }
      const hex = input.slice(i + 1, i + 3);
      if (!/^[0-9a-fA-F]{2}$/.test(hex)) {
        return errResult(`Invalid percent-escape '%${hex}' at character ${i + 1}.`, i);
      }
      bytes.push(Number.parseInt(hex, 16));
      i += 2;
      continue;
    }
    for (const b of utf8Encoder.encode(ch)) bytes.push(b);
  }
  try {
    return okResult(utf8Decoder.decode(new Uint8Array(bytes)));
  } catch {
    return errResult('Decoded URL bytes are not valid UTF-8 text.');
  }
}

export function runUrlTransform(input: string, direction: 'encode' | 'decode', formPlus = false): TextOpResult {
  if (!input) return okResult('');
  if (direction === 'encode') {
    const warnings = formPlus ? ['Spaces encoded as + (form style). Literal + signs are encoded as %2B.'] : [];
    return okResult(encodeUrlComponentStrict(input, formPlus), warnings);
  }
  return decodeUrlComponentStrict(input, formPlus);
}

/** Parses a query string or full URL's query while preserving repeated keys, blank values, ordering and fragments. */
export function parseQueryString(input: string, formPlus = true): ParsedQuery {
  const hashIdx = input.indexOf('#');
  const beforeHash = hashIdx >= 0 ? input.slice(0, hashIdx) : input;
  const fragment = hashIdx >= 0 ? input.slice(hashIdx + 1) : '';
  const qIdx = beforeHash.indexOf('?');
  const prefix = qIdx >= 0 ? beforeHash.slice(0, qIdx) : '';
  const rawQuery = qIdx >= 0 ? beforeHash.slice(qIdx + 1) : beforeHash;
  if (!rawQuery) return { prefix, pairs: [], fragment };
  const pairs: QueryPair[] = rawQuery.split('&').map((part) => {
    const eq = part.indexOf('=');
    const rawKey = eq >= 0 ? part.slice(0, eq) : part;
    const rawVal = eq >= 0 ? part.slice(eq + 1) : '';
    const dk = decodeUrlComponentStrict(rawKey, formPlus);
    const dv = decodeUrlComponentStrict(rawVal, formPlus);
    return {
      key: dk.ok ? dk.output : rawKey,
      value: dv.ok ? dv.output : rawVal,
      hasEquals: eq >= 0,
    };
  });
  return { prefix, pairs, fragment };
}

export function buildQueryString(parsed: ParsedQuery, formPlus = false): string {
  const encodedPairs = parsed.pairs.map((p) => {
    const k = encodeUrlComponentStrict(p.key, formPlus);
    if (!p.hasEquals && !p.value) return k;
    return `${k}=${encodeUrlComponentStrict(p.value, formPlus)}`;
  });
  const query = encodedPairs.join('&');
  const base = parsed.prefix ? (query ? `${parsed.prefix}?${query}` : parsed.prefix) : query;
  return parsed.fragment ? `${base}#${parsed.fragment}` : base;
}

/* ─────────────────────────── HTML entities ─────────────────────────── */

const NAMED_ENTITIES: Record<string, string> = {
  amp: '&',
  lt: '<',
  gt: '>',
  quot: '"',
  apos: "'",
  nbsp: '\u00a0',
  copy: '\u00a9',
  reg: '\u00ae',
  trade: '\u2122',
  ndash: '\u2013',
  mdash: '\u2014',
  lsquo: '\u2018',
  rsquo: '\u2019',
  ldquo: '\u201c',
  rdquo: '\u201d',
  hellip: '\u2026',
  laquo: '\u00ab',
  raquo: '\u00bb',
  euro: '\u20ac',
  pound: '\u00a3',
  yen: '\u00a5',
  cent: '\u00a2',
  deg: '\u00b0',
  plusmn: '\u00b1',
  times: '\u00d7',
  divide: '\u00f7',
  sect: '\u00a7',
  para: '\u00b6',
  bull: '\u2022',
  middot: '\u00b7',
};

export function runHtmlEntities(input: string, direction: 'escape' | 'unescape'): TextOpResult {
  if (!input) return okResult('');
  if (direction === 'escape') {
    const out = input.replace(/[&<>"'\u00a0]/g, (ch) => {
      switch (ch) {
        case '&':
          return '&amp;';
        case '<':
          return '&lt;';
        case '>':
          return '&gt;';
        case '"':
          return '&quot;';
        case "'":
          return '&#39;';
        case '\u00a0':
          return '&nbsp;';
        default:
          return ch;
      }
    });
    return okResult(out);
  }
  const unknown: string[] = [];
  const out = input.replace(/&(#x[0-9a-fA-F]+|#\d+|[A-Za-z][A-Za-z0-9]*);/g, (full, body: string) => {
    if (body.startsWith('#x') || body.startsWith('#X')) {
      const code = Number.parseInt(body.slice(2), 16);
      if (Number.isInteger(code) && code >= 0 && code <= 0x10ffff && !(code >= 0xd800 && code <= 0xdfff)) {
        return String.fromCodePoint(code);
      }
      if (!unknown.includes(full)) unknown.push(full);
      return full;
    }
    if (body.startsWith('#')) {
      const code = Number.parseInt(body.slice(1), 10);
      if (Number.isInteger(code) && code >= 0 && code <= 0x10ffff && !(code >= 0xd800 && code <= 0xdfff)) {
        return String.fromCodePoint(code);
      }
      if (!unknown.includes(full)) unknown.push(full);
      return full;
    }
    const mapped = NAMED_ENTITIES[body];
    if (mapped !== undefined) return mapped;
    if (!unknown.includes(full)) unknown.push(full);
    return full;
  });
  const warnings: string[] = [];
  if (unknown.length) {
    warnings.push(
      `Left ${unknown.length} unknown entit${unknown.length === 1 ? 'y' : 'ies'} as written: ${unknown.slice(0, 6).join(', ')}.`,
    );
  }
  if (/[<>]/.test(out)) {
    warnings.push('Decoded markup is shown strictly as plain text and is never rendered.');
  }
  return okResult(out, warnings);
}

/* ─────────────────────────── Unicode inspection & normalization ─────────────────────────── */

export type UnicodeNormalizationForm = 'none' | 'NFC' | 'NFD' | 'NFKC' | 'NFKD';

export interface UnicodeCharDetail {
  char: string;
  codePoint: string;
  utf8Hex: string;
  utf16Hex: string;
  flags: string[];
}

const ZERO_WIDTH_RE = /[\u200B\u200C\u200D\u2060\uFEFF]/;
const BIDI_RE = /[\u061C\u200E\u200F\u202A-\u202E\u2066-\u2069]/;
const COMBINING_RE = /^\p{M}$/u;

export function inspectUnicodeText(input: string, form: UnicodeNormalizationForm = 'none', limit = 256): TextOpResult {
  if (!input) return okResult('');
  const warnings: string[] = [];
  if (form !== 'none') {
    const normalized = input.normalize(form);
    const changed = normalized !== input;
    const beforeCp = Array.from(input).length;
    const afterCp = Array.from(normalized).length;
    if (changed) {
      warnings.push(
        `Applied ${form}: ${beforeCp} → ${afterCp} code point${afterCp === 1 ? '' : 's'} (${utf8Bytes(input)} → ${utf8Bytes(normalized)} UTF-8 bytes).`,
      );
    } else {
      warnings.push(`Text is already in ${form} form.`);
    }
    return okResult(normalized, warnings);
  }

  const chars = Array.from(input);
  const shown = chars.slice(0, limit);
  let zeroWidth = 0;
  let bidi = 0;
  let combining = 0;
  const lines = shown.map((ch) => {
    const cp = ch.codePointAt(0) ?? 0;
    const codePoint = `U+${cp.toString(16).toUpperCase().padStart(4, '0')}`;
    const utf8Hex = Array.from(utf8Encoder.encode(ch), (b) => b.toString(16).toUpperCase().padStart(2, '0')).join(' ');
    const utf16Units: string[] = [];
    for (let i = 0; i < ch.length; i += 1) utf16Units.push(ch.charCodeAt(i).toString(16).toUpperCase().padStart(4, '0'));
    const flags: string[] = [];
    if (ZERO_WIDTH_RE.test(ch)) {
      flags.push('zero-width');
      zeroWidth += 1;
    }
    if (BIDI_RE.test(ch)) {
      flags.push('directional');
      bidi += 1;
    }
    if (COMBINING_RE.test(ch)) {
      flags.push('combining-mark');
      combining += 1;
    }
    if (cp < 0x20 || (cp >= 0x7f && cp <= 0x9f)) {
      flags.push('control');
    }
    const display = flags.length ? JSON.stringify(ch) : JSON.stringify(ch);
    return `${codePoint.padEnd(8)} ${utf8Hex.padEnd(11)} ${utf16Units.join(' ').padEnd(10)} ${display}${flags.length ? `  [${flags.join(', ')}]` : ''}`;
  });
  if (chars.length > limit) {
    warnings.push(`Showing first ${limit} of ${chars.length.toLocaleString('en-US')} code points.`);
  }
  const special: string[] = [];
  if (zeroWidth) special.push(`${zeroWidth} zero-width`);
  if (bidi) special.push(`${bidi} directional`);
  if (combining) special.push(`${combining} combining mark${combining === 1 ? '' : 's'}`);
  if (special.length) warnings.push(`Found ${special.join(', ')}.`);
  return okResult(lines.join('\n'), warnings);
}

/* ─────────────────────────── Line processing ─────────────────────────── */

export type LineSortMode = 'none' | 'lex-asc' | 'lex-desc' | 'natural-asc' | 'natural-desc';
export type LineEndingPolicy = 'preserve' | 'lf' | 'crlf';
export type DedupPolicy = 'none' | 'keep-first' | 'keep-last';

export interface LineOptions {
  trim: boolean;
  removeEmpty: boolean;
  dedup: DedupPolicy;
  sort: LineSortMode;
  caseSensitive: boolean;
  lineEnding: LineEndingPolicy;
  finalNewline: 'preserve' | 'add' | 'strip';
}

export const DEFAULT_LINE_OPTIONS: LineOptions = {
  trim: false,
  removeEmpty: false,
  dedup: 'keep-first',
  sort: 'lex-asc',
  caseSensitive: true,
  lineEnding: 'preserve',
  finalNewline: 'preserve',
};

function detectDominantEol(input: string): '\n' | '\r\n' {
  const crlf = (input.match(/\r\n/g) ?? []).length;
  const lf = (input.match(/(?<!\r)\n/g) ?? []).length;
  return crlf > lf ? '\r\n' : '\n';
}

function naturalCompare(a: string, b: string): number {
  const ax = a.split(/(\d+)/);
  const bx = b.split(/(\d+)/);
  const len = Math.max(ax.length, bx.length);
  for (let i = 0; i < len; i += 1) {
    const ap = ax[i] ?? '';
    const bp = bx[i] ?? '';
    if (ap === bp) continue;
    const ad = /^\d+$/.test(ap);
    const bd = /^\d+$/.test(bp);
    if (ad && bd) {
      const sa = ap.replace(/^0+/, '') || '0';
      const sb = bp.replace(/^0+/, '') || '0';
      if (sa.length !== sb.length) return sa.length - sb.length;
      if (sa !== sb) return sa < sb ? -1 : 1;
      return ap.length - bp.length;
    }
    return ap < bp ? -1 : 1;
  }
  return 0;
}

export function transformLines(input: string, options: LineOptions = DEFAULT_LINE_OPTIONS): TextOpResult {
  if (!input) return okResult('');
  const hadFinalNewline = input.endsWith('\n') || input.endsWith('\r\n');
  const eol = options.lineEnding === 'crlf' ? '\r\n' : options.lineEnding === 'lf' ? '\n' : detectDominantEol(input);

  const normalized = input.replace(/\r\n/g, '\n').replace(/\r/g, '\n');
  const rawLines = normalized.split('\n');
  if (hadFinalNewline && rawLines[rawLines.length - 1] === '') rawLines.pop();
  const inputCount = rawLines.length;

  let lines = options.trim ? rawLines.map((l) => l.trim()) : rawLines;
  const removedEmpty = options.removeEmpty ? lines.filter((l) => l.length === 0).length : 0;
  if (options.removeEmpty) lines = lines.filter((l) => l.length > 0);

  let removedDupes = 0;
  if (options.dedup === 'keep-first') {
    const seen = new Set<string>();
    const kept: string[] = [];
    for (const line of lines) {
      const key = options.caseSensitive ? line : line.toLowerCase();
      if (seen.has(key)) {
        removedDupes += 1;
        continue;
      }
      seen.add(key);
      kept.push(line);
    }
    lines = kept;
  } else if (options.dedup === 'keep-last') {
    const seen = new Set<string>();
    const kept: string[] = [];
    for (let i = lines.length - 1; i >= 0; i -= 1) {
      const line = lines[i]!;
      const key = options.caseSensitive ? line : line.toLowerCase();
      if (seen.has(key)) {
        removedDupes += 1;
        continue;
      }
      seen.add(key);
      kept.push(line);
    }
    lines = kept.reverse();
  }

  if (options.sort !== 'none') {
    lines = [...lines].sort((a, b) => {
      const la = options.caseSensitive ? a : a.toLowerCase();
      const lb = options.caseSensitive ? b : b.toLowerCase();
      let cmp: number;
      if (options.sort === 'natural-asc' || options.sort === 'natural-desc') {
        cmp = naturalCompare(la, lb);
      } else {
        cmp = la < lb ? -1 : la > lb ? 1 : 0;
      }
      if (cmp === 0 && !options.caseSensitive) cmp = a < b ? -1 : a > b ? 1 : 0;
      return options.sort === 'lex-desc' || options.sort === 'natural-desc' ? -cmp : cmp;
    });
  }

  let output = lines.join(eol);
  const wantFinal = options.finalNewline === 'add' ? true : options.finalNewline === 'strip' ? false : hadFinalNewline;
  if (wantFinal && lines.length > 0) output += eol;

  const warnings: string[] = [];
  if (inputCount !== lines.length || removedEmpty || removedDupes) {
    const parts = [`${inputCount} → ${lines.length} line${lines.length === 1 ? '' : 's'}`];
    if (removedEmpty) parts.push(`${removedEmpty} empty removed`);
    if (removedDupes) parts.push(`${removedDupes} duplicate${removedDupes === 1 ? '' : 's'} removed`);
    warnings.push(parts.join(' · '));
  }
  return okResult(output, warnings);
}

/* ─────────────────────────── Case conversion ─────────────────────────── */

export type CaseKind = 'lower' | 'upper' | 'title' | 'camel' | 'pascal' | 'snake' | 'kebab';

export function splitCaseWords(input: string): string[] {
  const words: string[] = [];
  let cur = '';
  const chars = Array.from(input);
  for (let i = 0; i < chars.length; i += 1) {
    const ch = chars[i]!;
    if (!/[\p{L}\p{N}]/u.test(ch)) {
      if (cur) {
        words.push(cur);
        cur = '';
      }
      continue;
    }
    const isUpper = ch === ch.toUpperCase() && ch !== ch.toLowerCase();
    if (cur && isUpper) {
      const prev = chars[i - 1]!;
      const next = chars[i + 1];
      const prevLower = prev === prev.toLowerCase() && prev !== prev.toUpperCase();
      const prevDigit = /\d/.test(prev);
      const prevUpper = prev === prev.toUpperCase() && prev !== prev.toLowerCase();
      const nextLower = next ? next === next.toLowerCase() && next !== next.toUpperCase() : false;
      if (prevLower || prevDigit || (prevUpper && nextLower)) {
        words.push(cur);
        cur = '';
      }
    }
    cur += ch;
  }
  if (cur) words.push(cur);
  return words;
}

const capWord = (w: string) => {
  const chars = Array.from(w);
  if (!chars.length) return '';
  return chars[0]!.toUpperCase() + chars.slice(1).join('').toLowerCase();
};

export function transformCaseText(input: string, kind: CaseKind): TextOpResult {
  if (!input) return okResult('');
  let output: string;
  switch (kind) {
    case 'lower':
      output = input.toLowerCase();
      break;
    case 'upper':
      output = input.toUpperCase();
      break;
    case 'title':
      output = input.replace(/[\p{L}\p{N}]+/gu, (word) => capWord(word));
      break;
    case 'snake':
      output = splitCaseWords(input)
        .map((w) => w.toLowerCase())
        .join('_');
      break;
    case 'kebab':
      output = splitCaseWords(input)
        .map((w) => w.toLowerCase())
        .join('-');
      break;
    case 'pascal':
      output = splitCaseWords(input).map(capWord).join('');
      break;
    case 'camel':
      output = splitCaseWords(input)
        .map((w, i) => (i === 0 ? w.toLowerCase() : capWord(w)))
        .join('');
      break;
  }
  const warnings = ['Case conversion can lose the original spelling and capitalization.'];
  return okResult(output, warnings);
}

/* ─────────────────────────── Escape / unescape (never evaluates) ─────────────────────────── */

export type EscapeFormat = 'json' | 'js';

export function transformEscape(input: string, format: EscapeFormat, direction: 'escape' | 'unescape'): TextOpResult {
  if (!input) return okResult('');
  if (direction === 'escape') {
    if (format === 'json') return okResult(JSON.stringify(input));
    const inner = input
      .replace(/\\/g, '\\\\')
      .replace(/'/g, "\\'")
      .replace(/\n/g, '\\n')
      .replace(/\r/g, '\\r')
      .replace(/\t/g, '\\t')
      .replace(/\0/g, '\\0')
      .replace(/\u2028/g, '\\u2028')
      .replace(/\u2029/g, '\\u2029');
    return okResult(`'${inner}'`);
  }

  // Unescape without calling eval or Function.
  const trimmed = input.trim();
  const isQuoted =
    trimmed.length >= 2 &&
    ((trimmed.startsWith('"') && trimmed.endsWith('"')) || (format === 'js' && trimmed.startsWith("'") && trimmed.endsWith("'")));
  const quote = isQuoted ? trimmed[0]! : format === 'json' ? '"' : '';
  const body = isQuoted ? trimmed.slice(1, -1) : input;

  let out = '';
  for (let i = 0; i < body.length; i += 1) {
    const ch = body[i]!;
    if (ch !== '\\') {
      out += ch;
      continue;
    }
    if (i + 1 >= body.length) {
      return errResult(`Trailing backslash at character ${i + (isQuoted ? 2 : 1)}.`, i + (isQuoted ? 1 : 0));
    }
    const next = body[i + 1]!;
    i += 1;
    switch (next) {
      case 'n':
        out += '\n';
        break;
      case 'r':
        out += '\r';
        break;
      case 't':
        out += '\t';
        break;
      case 'b':
        out += '\b';
        break;
      case 'f':
        out += '\f';
        break;
      case '\\':
        out += '\\';
        break;
      case '"':
        out += '"';
        break;
      case '/':
        out += '/';
        break;
      case "'":
        if (format === 'json') return errResult(`Invalid JSON escape '\\'' at character ${i + (isQuoted ? 1 : 0)}.`, i);
        out += "'";
        break;
      case '0':
        if (format === 'json') return errResult(`Invalid JSON escape '\\0' at character ${i + (isQuoted ? 1 : 0)}.`, i);
        out += '\0';
        break;
      case 'x': {
        if (format === 'json') return errResult(`Invalid JSON escape '\\x' at character ${i + (isQuoted ? 1 : 0)}.`, i);
        const hex = body.slice(i + 1, i + 3);
        if (!/^[0-9a-fA-F]{2}$/.test(hex)) {
          return errResult(`Invalid hex escape '\\x${hex}' at character ${i + (isQuoted ? 1 : 0)}.`, i);
        }
        out += String.fromCharCode(Number.parseInt(hex, 16));
        i += 2;
        break;
      }
      case 'u': {
        const hex = body.slice(i + 1, i + 5);
        if (!/^[0-9a-fA-F]{4}$/.test(hex)) {
          return errResult(`Invalid Unicode escape '\\u${hex}' at character ${i + (isQuoted ? 1 : 0)}.`, i);
        }
        out += String.fromCharCode(Number.parseInt(hex, 16));
        i += 4;
        break;
      }
      default:
        return errResult(`Unknown escape '\\${next}' at character ${i + (isQuoted ? 1 : 0)}.`, i);
    }
  }
  const warnings = !isQuoted && quote === '"' ? ['Input was treated as unquoted content.'] : [];
  return okResult(out, warnings);
}

/* ─────────────────────────── Text statistics ─────────────────────────── */

export interface TextStatistics {
  lines: number;
  nonEmptyLines: number;
  uniqueLines: number;
  words: number;
  codePoints: number;
  graphemes: number;
  utf16Units: number;
  utf8Bytes: number;
}

export function computeTextStats(input: string): TextStatistics {
  if (!input) {
    return {
      lines: 0,
      nonEmptyLines: 0,
      uniqueLines: 0,
      words: 0,
      codePoints: 0,
      graphemes: 0,
      utf16Units: 0,
      utf8Bytes: 0,
    };
  }
  const normalized = input.replace(/\r\n/g, '\n').replace(/\r/g, '\n');
  const rawLines = normalized.split('\n');
  if (normalized.endsWith('\n')) rawLines.pop();
  const nonEmptyLines = rawLines.filter((l) => l.trim().length > 0).length;
  const uniqueLines = new Set(rawLines).size;
  const words = input.trim() ? input.trim().split(/\s+/).length : 0;
  const codePoints = Array.from(input).length;
  let graphemes = codePoints;
  if (typeof Intl !== 'undefined' && typeof Intl.Segmenter === 'function') {
    const segmenter = new Intl.Segmenter(undefined, { granularity: 'grapheme' });
    graphemes = Array.from(segmenter.segment(input)).length;
  }
  return {
    lines: rawLines.length,
    nonEmptyLines,
    uniqueLines,
    words,
    codePoints,
    graphemes,
    utf16Units: input.length,
    utf8Bytes: utf8Bytes(input),
  };
}

export function formatTextStats(stats: TextStatistics): string {
  return [
    `Lines: ${stats.lines.toLocaleString('en-US')} (separated by LF or CRLF; final empty line excluded)`,
    `Non-empty lines: ${stats.nonEmptyLines.toLocaleString('en-US')}`,
    `Unique lines: ${stats.uniqueLines.toLocaleString('en-US')}`,
    `Words: ${stats.words.toLocaleString('en-US')} (whitespace-separated)`,
    `Visible characters (graphemes): ${stats.graphemes.toLocaleString('en-US')}`,
    `Unicode code points: ${stats.codePoints.toLocaleString('en-US')}`,
    `UTF-16 units: ${stats.utf16Units.toLocaleString('en-US')}`,
    `UTF-8 bytes: ${stats.utf8Bytes.toLocaleString('en-US')}`,
  ].join('\n');
}

/* ─────────────────────────── Reusable safe pipelines ─────────────────────────── */

export type PipelineStepKind =
  | 'base64-encode'
  | 'base64-decode'
  | 'url-encode'
  | 'url-decode'
  | 'html-escape'
  | 'html-unescape'
  | 'unicode-nfc'
  | 'unicode-nfd'
  | 'unicode-nfkc'
  | 'unicode-nfkd'
  | 'lines'
  | 'case'
  | 'escape-json'
  | 'unescape-json';

export interface PipelineStep {
  id: string;
  kind: PipelineStepKind;
  enabled: boolean;
  label: string;
  options?: {
    urlSafe?: boolean;
    padding?: boolean;
    lineWrap?: 0 | 64 | 76;
    strict?: boolean;
    formPlus?: boolean;
    caseKind?: CaseKind;
    lineOptions?: Partial<LineOptions>;
  };
}

export interface PipelineStepRun {
  stepId: string;
  label: string;
  enabled: boolean;
  ok: boolean;
  inputBytes: number;
  outputBytes: number;
  error: string | null;
  warnings: string[];
  preview: string;
}

export interface PipelineRunResult {
  ok: boolean;
  output: string;
  failedStepIndex: number | null;
  failedStepLabel: string | null;
  error: string | null;
  warnings: string[];
  steps: PipelineStepRun[];
}

const ALLOWED_STEP_KINDS = new Set<PipelineStepKind>([
  'base64-encode',
  'base64-decode',
  'url-encode',
  'url-decode',
  'html-escape',
  'html-unescape',
  'unicode-nfc',
  'unicode-nfd',
  'unicode-nfkc',
  'unicode-nfkd',
  'lines',
  'case',
  'escape-json',
  'unescape-json',
]);

import { runBase64 } from './base64';

export function runPipeline(input: string, steps: readonly PipelineStep[]): PipelineRunResult {
  let current = input;
  const runs: PipelineStepRun[] = [];
  const allWarnings: string[] = [];

  for (let i = 0; i < steps.length; i += 1) {
    const step = steps[i]!;
    if (!step.enabled) {
      runs.push({
        stepId: step.id,
        label: step.label,
        enabled: false,
        ok: true,
        inputBytes: utf8Bytes(current),
        outputBytes: utf8Bytes(current),
        error: null,
        warnings: [],
        preview: current.slice(0, 200),
      });
      continue;
    }
    const inBytes = utf8Bytes(current);
    let res: TextOpResult;
    const o = step.options ?? {};
    switch (step.kind) {
      case 'base64-encode':
      case 'base64-decode': {
        const b = runBase64(current, {
          direction: step.kind === 'base64-encode' ? 'encode' : 'decode',
          alphabet: o.urlSafe ? 'url-safe' : 'standard',
          padding: o.padding !== false,
          lineWrap: o.lineWrap ?? 0,
          strict: o.strict !== false,
        });
        res = { ok: b.ok, output: b.output, error: b.error, errorOffset: b.errorOffset, warnings: b.warnings };
        break;
      }
      case 'url-encode':
        res = runUrlTransform(current, 'encode', Boolean(o.formPlus));
        break;
      case 'url-decode':
        res = runUrlTransform(current, 'decode', Boolean(o.formPlus));
        break;
      case 'html-escape':
        res = runHtmlEntities(current, 'escape');
        break;
      case 'html-unescape':
        res = runHtmlEntities(current, 'unescape');
        break;
      case 'unicode-nfc':
        res = inspectUnicodeText(current, 'NFC');
        break;
      case 'unicode-nfd':
        res = inspectUnicodeText(current, 'NFD');
        break;
      case 'unicode-nfkc':
        res = inspectUnicodeText(current, 'NFKC');
        break;
      case 'unicode-nfkd':
        res = inspectUnicodeText(current, 'NFKD');
        break;
      case 'lines':
        res = transformLines(current, { ...DEFAULT_LINE_OPTIONS, ...(o.lineOptions ?? {}) });
        break;
      case 'case':
        res = transformCaseText(current, o.caseKind ?? 'lower');
        break;
      case 'escape-json':
        res = transformEscape(current, 'json', 'escape');
        break;
      case 'unescape-json':
        res = transformEscape(current, 'json', 'unescape');
        break;
    }

    if (!res.ok) {
      runs.push({
        stepId: step.id,
        label: step.label,
        enabled: true,
        ok: false,
        inputBytes: inBytes,
        outputBytes: 0,
        error: res.error,
        warnings: res.warnings,
        preview: '',
      });
      return {
        ok: false,
        output: '',
        failedStepIndex: i,
        failedStepLabel: step.label,
        error: `Step ${i + 1} (${step.label}): ${res.error}`,
        warnings: allWarnings,
        steps: runs,
      };
    }

    current = res.output;
    allWarnings.push(...res.warnings);
    runs.push({
      stepId: step.id,
      label: step.label,
      enabled: true,
      ok: true,
      inputBytes: inBytes,
      outputBytes: utf8Bytes(current),
      error: null,
      warnings: res.warnings,
      preview: current.slice(0, 200),
    });
  }

  return {
    ok: true,
    output: current,
    failedStepIndex: null,
    failedStepLabel: null,
    error: null,
    warnings: allWarnings,
    steps: runs,
  };
}

/** Exports a versioned preset containing allowlisted step types and safe settings only (no input, secrets or patterns). */
export function serializeSafePreset(name: string, steps: readonly PipelineStep[]): string {
  const safeSteps = steps
    .filter((s) => ALLOWED_STEP_KINDS.has(s.kind))
    .map((s) => {
      const safeOpts: Record<string, unknown> = {};
      if (s.options) {
        if (typeof s.options.urlSafe === 'boolean') safeOpts.urlSafe = s.options.urlSafe;
        if (typeof s.options.padding === 'boolean') safeOpts.padding = s.options.padding;
        if (s.options.lineWrap === 0 || s.options.lineWrap === 64 || s.options.lineWrap === 76) {
          safeOpts.lineWrap = s.options.lineWrap;
        }
        if (typeof s.options.strict === 'boolean') safeOpts.strict = s.options.strict;
        if (typeof s.options.formPlus === 'boolean') safeOpts.formPlus = s.options.formPlus;
        if (s.options.caseKind && ['lower', 'upper', 'title', 'camel', 'pascal', 'snake', 'kebab'].includes(s.options.caseKind)) {
          safeOpts.caseKind = s.options.caseKind;
        }
        if (s.options.lineOptions) {
          const lo = s.options.lineOptions;
          const cleanLo: Record<string, unknown> = {};
          if (typeof lo.trim === 'boolean') cleanLo.trim = lo.trim;
          if (typeof lo.removeEmpty === 'boolean') cleanLo.removeEmpty = lo.removeEmpty;
          if (lo.dedup && ['none', 'keep-first', 'keep-last'].includes(lo.dedup)) cleanLo.dedup = lo.dedup;
          if (lo.sort && ['none', 'lex-asc', 'lex-desc', 'natural-asc', 'natural-desc'].includes(lo.sort)) {
            cleanLo.sort = lo.sort;
          }
          if (typeof lo.caseSensitive === 'boolean') cleanLo.caseSensitive = lo.caseSensitive;
          if (lo.lineEnding && ['preserve', 'lf', 'crlf'].includes(lo.lineEnding)) cleanLo.lineEnding = lo.lineEnding;
          if (lo.finalNewline && ['preserve', 'add', 'strip'].includes(lo.finalNewline)) {
            cleanLo.finalNewline = lo.finalNewline;
          }
          if (Object.keys(cleanLo).length) safeOpts.lineOptions = cleanLo;
        }
      }
      return {
        kind: s.kind,
        enabled: s.enabled !== false,
        ...(Object.keys(safeOpts).length ? { options: safeOpts } : {}),
      };
    });
  return JSON.stringify(
    {
      version: 1,
      name: name.trim().slice(0, 80) || 'Text pipeline',
      steps: safeSteps,
    },
    null,
    2,
  );
}

const STEP_LABELS: Record<PipelineStepKind, string> = {
  'base64-encode': 'Base64 encode',
  'base64-decode': 'Base64 decode',
  'url-encode': 'URL encode',
  'url-decode': 'URL decode',
  'html-escape': 'HTML escape',
  'html-unescape': 'HTML unescape',
  'unicode-nfc': 'Unicode NFC',
  'unicode-nfd': 'Unicode NFD',
  'unicode-nfkc': 'Unicode NFKC',
  'unicode-nfkd': 'Unicode NFKD',
  lines: 'Process lines',
  case: 'Change case',
  'escape-json': 'JSON escape',
  'unescape-json': 'JSON unescape',
};

export function stepLabelFor(kind: PipelineStepKind): string {
  return STEP_LABELS[kind];
}

export function parseSafePreset(raw: string): { ok: true; name: string; steps: PipelineStep[] } | { ok: false; error: string } {
  if (raw.length > 64_000) return { ok: false, error: 'Preset file exceeds 64 KB.' };
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return { ok: false, error: 'Preset is not valid JSON.' };
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
    return { ok: false, error: 'Preset must be a JSON object.' };
  }
  const obj = parsed as { version?: unknown; name?: unknown; steps?: unknown };
  if (obj.version !== 1 || !Array.isArray(obj.steps)) {
    return { ok: false, error: 'Expected a version 1 pipeline preset with a steps array.' };
  }
  if (obj.steps.length > 32) {
    return { ok: false, error: 'A preset supports up to 32 steps.' };
  }
  const steps: PipelineStep[] = [];
  for (let i = 0; i < obj.steps.length; i += 1) {
    const item = obj.steps[i] as { kind?: unknown; enabled?: unknown; options?: Record<string, unknown> } | null;
    if (!item || typeof item.kind !== 'string' || !ALLOWED_STEP_KINDS.has(item.kind as PipelineStepKind)) {
      return { ok: false, error: `Step ${i + 1} uses an unsupported transform.` };
    }
    const kind = item.kind as PipelineStepKind;
    steps.push({
      id: `step-${i + 1}-${Date.now()}`,
      kind,
      enabled: item.enabled !== false,
      label: STEP_LABELS[kind],
      options: item.options && typeof item.options === 'object' ? (item.options as PipelineStep['options']) : undefined,
    });
  }
  return {
    ok: true,
    name: typeof obj.name === 'string' ? obj.name.slice(0, 80) : 'Text pipeline',
    steps,
  };
}
