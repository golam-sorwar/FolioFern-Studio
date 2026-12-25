import { readJson, type JsonNode } from '../exact_json';

export const defaults = {
  layout: 'Beautify',
  indent: 2,
  order: 'Preserve',
  recursive: false,
  inline: false,
  newline: false,
  eol: 'LF',
  unicode: 'Preserve',
  compare: 'Semantic',
  ignoreSpace: false,
  matchKey: '',
  patch: false,
  from: 'json',
  to: 'yaml',
  delimiter: ',',
  header: true,
  flatten: false,
  nullText: '',
  root: 'root',
  target: 'TypeScript',
  name: 'InvoiceRecord',
  alias: false,
  immutable: false,
  nested: true,
  methods: false,
  copyWith: false,
  namespace: '',
  casing: 'Original',
  dialect: 'PostgreSQL',
  sql: 'Insert',
  primary: '',
  schema: '',
  scope: -1,
};
export type Options = typeof defaults;
export const limit = 2 * 1024 * 1024;
export const bytes = (s: string) => new TextEncoder().encode(s).length;
export function checkSize(text: string) {
  if (text.length > limit || bytes(text) > limit) throw Error('Choose up to 2 MiB of UTF-8 text.');
}
export function parse(text: string) {
  checkSize(text);
  // Reject wide input before allocating a node for every value.
  if (text.length > 100000) {
    let containers = 0;
    for (const token of text.matchAll(/"(?:[^"\\]|\\.)*"|[,{[]/g)) {
      if (!token[0].startsWith('"') && ++containers > 200000) throw Error('Choose a smaller document with fewer values.');
    }
  }
  const result = readJson(text);
  if (!result.ok) throw Error(result.error);
  return result;
}
export interface Branch {
  id: number;
  parent: number;
  key: string;
  keyStart: number;
  start: number;
  end: number;
  depth: number;
  kind: JsonNode['kind'];
  count: number;
  preview: string;
  last: number;
  duplicate: boolean;
}
export function path(rows: Branch[], row: Branch, jsonPath = false) {
  const parts: string[] = [];
  while (row.parent >= 0) {
    const parent = rows[row.parent]!;
    parts.unshift(
      jsonPath
        ? parent.kind === 'array'
          ? '[' + row.key + ']'
          : '[' + JSON.stringify(row.key) + ']'
        : '/' + row.key.replaceAll('~', '~0').replaceAll('/', '~1'),
    );
    row = parent;
  }
  return (jsonPath ? '$' : '') + parts.join('');
}
export function indexDocument(source: string, doc: ReturnType<typeof parse>) {
  const rows: Branch[] = [];
  let pos = 0,
    token = 0;
  function take() {
    const t = doc.tokens[token++]!;
    const start = source.indexOf(t, pos);
    pos = start + t.length;
    return start;
  }
  function visit(value: JsonNode, parent: number, key: string, depth: number, keyStart = -1, duplicate = false) {
    if (rows.length >= 100000) throw Error('This view supports up to 100,000 values.');
    const start = take();
    const count = value.kind === 'object' ? value.entries.length : value.kind === 'array' ? value.items.length : 0;
    const row: Branch = {
      id: rows.length,
      parent,
      key,
      keyStart,
      start,
      end: pos,
      depth,
      kind: value.kind,
      count,
      preview: count ? String(count) : source.slice(start, Math.min(pos, start + 100)),
      last: 0,
      duplicate,
    };
    rows.push(row);
    if (value.kind === 'object') {
      const seen = new Set<string>();
      value.entries.forEach(([k, v], i) => {
        if (i) take();
        const at = take();
        take();
        visit(v, row.id, k, depth + 1, at, seen.has(k));
        seen.add(k);
      });
      take();
    } else if (value.kind === 'array') {
      value.items.forEach((v, i) => {
        if (i) take();
        visit(v, row.id, String(i), depth + 1);
      });
      take();
    }
    row.end = pos;
    row.last = rows.length - 1;
    if (!count) row.preview = source.slice(start, Math.min(pos, start + 100));
  }
  visit(doc.root, -1, '$', 0);
  return rows;
}
export function format(doc: ReturnType<typeof parse>, o: Options) {
  const min = o.layout === 'Minify',
    pretty = o.layout === 'Beautify';
  const unit = o.indent === 0 ? '\t' : ' '.repeat(Math.min(8, Math.max(1, o.indent || 2)));
  const space = min ? '' : ' ';
  const string = (raw: string) => {
    if (o.unicode === 'Preserve') return raw;
    const s = JSON.stringify(JSON.parse(raw));
    return o.unicode === 'Escape' ? s.replace(/[^\x00-\x7f]/g, (c) => '\\u' + c.charCodeAt(0).toString(16).padStart(4, '0')) : s;
  };
  let at = 0,
    budget = 0;
  function render(value: JsonNode, level: number): string {
    const first = doc.tokens[at++]!;
    if (value.kind !== 'object' && value.kind !== 'array') return value.kind === 'string' ? string(first) : first;
    const flat =
      !pretty ||
      (o.inline &&
        value.kind === 'array' &&
        value.items.length <= 6 &&
        value.items.every((v) => !['object', 'array'].includes(v.kind)));
    const line = flat ? space : '\n' + unit.repeat(level + 1);
    const count = value.kind === 'object' ? value.entries.length : value.items.length;
    budget += count * line.length;
    if (budget > 4 * limit) throw Error('Indented output is too large. Try Compact.');
    const entries: { key: string; text: string }[] = [];
    if (value.kind === 'object') {
      value.entries.forEach(([key, v], i) => {
        if (i) at++;
        const raw = doc.tokens[at++]!;
        at++;
        entries.push({ key, text: string(raw) + ':' + space + render(v, level + 1) });
      });
      if (o.order !== 'Preserve' && (!level || o.recursive))
        entries.sort((a, b) => (a.key === b.key ? 0 : a.key < b.key ? -1 : 1) * (o.order === 'Ascending' ? 1 : -1));
    } else
      value.items.forEach((v, i) => {
        if (i) at++;
        entries.push({ key: '', text: render(v, level + 1) });
      });
    const end = doc.tokens[at++]!;
    return (
      first +
      (count && !flat ? line : '') +
      entries.map((e) => e.text).join(',' + line) +
      (count && !flat ? '\n' + unit.repeat(level) : '') +
      end
    );
  }
  return endings(render(doc.root, 0), o);
}
export function endings(text: string, o: Options) {
  const out = text + (o.newline ? '\n' : '');
  return o.eol === 'CRLF' ? out.replace(/\r?\n/g, '\r\n') : out;
}

/** Scan quoted strings before considering comments, literals or punctuation. */
export function repair(source: string) {
  checkSize(source);
  if (source.length > 131072) throw Error('Review fixes on up to 131,072 UTF-16 code units at a time.');
  const changes = new Set<string>();
  const tokens: string[] = [];
  let at = 0;
  const word = /[\w$.+-]+/y;
  while (at < source.length) {
    const ch = source[at++]!;
    if (ch === '"' || ch === "'") {
      let s = '"',
        closed = false;
      if (ch === "'") changes.add('Use double quotes');
      while (at < source.length) {
        const c = source[at++]!;
        if (c === ch) {
          closed = true;
          break;
        }
        if (c === '\\') {
          const next = source[at++];
          if (!next) break;
          s += next === "'" && ch === "'" ? "'" : '\\' + next;
        } else if (c === '"') s += '\\"';
        else if (c.charCodeAt(0) < 32) {
          s += JSON.stringify(c).slice(1, -1);
          changes.add('Escape control characters');
        } else s += c;
      }
      if (!closed) throw Error('Close the unfinished string first.');
      tokens.push(s + '"');
    } else if (ch === '/' && ['/', '*'].includes(source[at] ?? '')) {
      const block = source[at++] === '*';
      if (block) {
        const end = source.indexOf('*/', at);
        if (end < 0) throw Error('Close the unfinished comment first.');
        at = end + 2;
      } else while (at < source.length && !/[\r\n]/.test(source[at]!)) at++;
      changes.add('Remove comments');
    } else if (!/\s/.test(ch)) {
      word.lastIndex = at - 1;
      const m = word.exec(source);
      if (m) {
        tokens.push(m[0]);
        at = word.lastIndex;
      } else tokens.push(ch);
    }
  }
  let out = '';
  for (let i = 0; i < tokens.length; i++) {
    let t = tokens[i]!;
    const next = tokens[i + 1],
      prev = tokens[i - 1];
    if (t === ',' && (next === '}' || next === ']')) {
      changes.add('Remove trailing commas');
      continue;
    }
    if (next === ':' && /^[\w$.-]+$/.test(t)) {
      changes.add('Quote property names');
      t = JSON.stringify(t);
    } else if (/^(true|false|null)$/i.test(t) && t !== t.toLowerCase()) {
      changes.add('Lowercase literals');
      t = t.toLowerCase();
    }
    if (prev && next === ':' && t.startsWith('"') && !['{', ',', ':', '['].includes(prev)) {
      changes.add('Separate properties');
      out += ',';
    }
    // Keep adjacent tokens separate so a broken number or literal cannot become a different value.
    out += ' ' + t;
  }
  if (!changes.size) throw Error('No safe fixes were found.');
  const doc = parse(out);
  return { output: format(doc, defaults), changes: [...changes] };
}
