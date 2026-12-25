import { compactJson, compareJsonSemantic, type JsonNode, type JsonDiffEntry } from '../exact_json';
import { parse, format, endings, bytes, type Options, limit } from './document';

export type Table = { columns: string[]; rows: string[][] };
export function table(root: JsonNode, options: Options): Table {
  let expanded = 0;
  const items = root.kind === 'array' ? root.items : [root];
  if (!items.length) throw Error('Provide at least one record.');
  const names = new Set<string>();
  const rows = items.map((item) => {
    if (item.kind !== 'object') throw Error('Choose an object or an array of records.');
    const row = new Map<string, string>();
    const add = (name: string, value: JsonNode) => {
      if ((expanded += name.length) > limit * 2) throw Error('Flattened keys exceed the display limit.');
      if (options.flatten && value.kind === 'object' && value.entries.length) {
        for (const [k, v] of value.entries) add(name + '.' + k, v);
        return;
      }
      if (row.has(name)) throw Error('Two columns share a name. Check duplicate keys or turn off flattening.');
      names.add(name);
      row.set(name, value.kind === 'string' ? value.value : value.kind === 'null' ? options.nullText : compactJson(value));
    };
    item.entries.forEach(([k, v]) => add(k, v));
    return row;
  });
  if (!names.size || names.size > 1024 || rows.length * names.size > 250000)
    throw Error('Choose 1–1,024 fields and up to 250,000 cells.');
  const columns = [...names];
  return { columns, rows: rows.map((r) => columns.map((c) => r.get(c) ?? '')) };
}
export function csv(data: Table, o: Options) {
  let budget = 0;
  const cell = (value: string) => {
    // Spreadsheet programs may evaluate cells even when the file quotes them.
    const safe = /^[\s\uFEFF]*[=+@-]|^[\t\r\n]/.test(value) && !/^-[0-9]+(?:\.[0-9]+)?$/.test(value) ? "'" + value : value;
    budget += safe.length + 3;
    if (budget > limit * 4) throw Error('CSV output is too large.');
    return '"' + safe.replaceAll('"', '""') + '"';
  };
  // Apply the chosen ending only at record boundaries so embedded breaks inside fields stay intact.
  const eol = o.eol === 'CRLF' ? '\r\n' : '\n';
  const rows = (o.header ? [data.columns, ...data.rows] : data.rows).map((row) => row.map(cell).join(o.delimiter));
  return rows.join(eol) + (o.newline ? eol : '');
}
export function readCsv(text: string, o: Options) {
  const lines: string[][] = [];
  let field = '',
    row: string[] = [],
    quoted = false,
    closed = false,
    cells = 0;
  for (let i = 0; i <= text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"') {
        if (text[i + 1] === '"') {
          field += '"';
          i++;
        } else {
          quoted = false;
          closed = true;
        }
      } else if (c === undefined) throw Error('Close the quoted CSV field.');
      else field += c;
    } else if (c === o.delimiter || c === '\n' || c === '\r' || c === undefined) {
      if (c === undefined && !row.length && !field && !closed) break;
      if (++cells > 250000) throw Error('CSV supports up to 250,000 cells.');
      row.push(field);
      field = '';
      closed = false;
      if (c !== o.delimiter) {
        lines.push(row);
        row = [];
        if (c === '\r' && text[i + 1] === '\n') i++;
      }
    } else if (closed || (c === '"' && field)) throw Error('Unexpected quote or text after a CSV field.');
    else if (c === '"') quoted = true;
    else field += c;
  }
  const keys = o.header ? lines.shift() : lines[0]?.map((_, i) => 'column' + (i + 1));
  if (!keys || !lines.length || keys.some((k) => !k) || new Set(keys).size !== keys.length)
    throw Error('Use distinct, non-empty columns and at least one data row.');
  for (const r of lines) if (r.length !== keys.length) throw Error('Each row needs the same number of columns.');
  const encode = (value: string) => {
    const raw = JSON.stringify(value);
    return o.unicode === 'Escape'
      ? raw.replace(/[^\x00-\x7f]/g, (c) => '\\u' + c.charCodeAt(0).toString(16).padStart(4, '0'))
      : raw;
  };
  const min = o.layout === 'Minify',
    pretty = o.layout === 'Beautify';
  const unit = o.indent === 0 ? '\t' : ' '.repeat(Math.min(8, Math.max(1, o.indent || 2)));
  const space = min ? '' : ' ';
  const eol = o.eol === 'CRLF' ? '\r\n' : '\n';
  const arrOpen = pretty ? '[' + eol + unit : '[';
  const arrClose = (pretty ? eol + ']' : ']') + (o.newline ? eol : '');
  const rowSep = pretty ? ',' + eol + unit : ',' + space;
  const rowOpen = pretty ? '{' + eol + unit + unit : '{';
  const rowClose = pretty ? eol + unit + '}' : '}';
  const propSep = pretty ? ',' + eol + unit + unit : ',' + space;
  const keyPrefixes = keys.map((k) => encode(k) + ':' + space);
  // Check structural and repeated-key bytes up front so oversized output fails before allocating every row.
  const fixedRowBytes = rowOpen.length + rowClose.length + propSep.length * (keys.length - 1) + bytes(keyPrefixes.join(''));
  let budget = arrOpen.length + arrClose.length + fixedRowBytes * lines.length + rowSep.length * (lines.length - 1);
  if (budget + lines.length * keys.length * 2 > limit * 4) throw Error('Output exceeds 8 MiB. Choose a smaller selection.');
  const outRows: string[] = new Array(lines.length);
  for (let r = 0; r < lines.length; r++) {
    const cols = lines[r]!;
    let rowText = rowOpen;
    for (let c = 0; c < keys.length; c++) {
      if (c) rowText += propSep;
      const val = encode(cols[c]!);
      budget += val.length;
      if (budget > limit * 4) throw Error('Output exceeds 8 MiB. Choose a smaller selection.');
      rowText += keyPrefixes[c]! + val;
    }
    outRows[r] = rowText + rowClose;
  }
  const out = arrOpen + outRows.join(rowSep) + arrClose;
  if (bytes(out) > limit * 4) throw Error('Output exceeds 8 MiB. Choose a smaller selection.');
  return out;
}
export function jsonLines(text: string, o: Options) {
  if (o.from === 'jsonl') {
    const lines = text.replace(/\r?\n$/, '').split(/\r?\n/);
    if (lines.length > 100000) throw Error('Use up to 100,000 lines.');
    for (const [i, s] of lines.entries())
      try {
        parse(s);
      } catch (e) {
        throw Error('Record ' + (i + 1) + ' · ' + String(e));
      }
    return format(parse('[' + lines.join(',') + ']'), o);
  }
  const node = parse(text).root;
  if (node.kind !== 'array' || !node.items.length) throw Error('Provide a non-empty array for JSON Lines.');
  return endings(node.items.map(compactJson).join('\n'), o);
}
function keyed(root: JsonNode, key: string) {
  if (root.kind !== 'array') throw Error('Matching by key needs two arrays of objects.');
  const seen = new Set<string>();
  const entries = root.items.map((item) => {
    const id = item.kind === 'object' ? item.entries.find(([name]) => name === key)?.[1] : undefined;
    if (!id || !['string', 'number'].includes(id.kind)) throw Error('Every record needs a string or number for the match key.');
    const label = compactJson(id);
    if (label.length > 128) throw Error('Use a shorter matching field.');
    if (seen.has(label)) throw Error('The match key must be unique.');
    seen.add(label);
    return JSON.stringify(label) + ':' + compactJson(item);
  });
  return '{' + entries.join(',') + '}';
}
export function compare(left: string, right: string, o: Options) {
  const a = parse(left);
  let b;
  try {
    b = parse(right);
  } catch (e) {
    throw Error('Right input · ' + (e instanceof Error ? e.message : String(e)));
  }
  let diffs: JsonDiffEntry[] = [];
  const semantic = o.compare === 'Semantic';
  if (semantic) {
    if (a.repeated.length || b.repeated.length)
      throw Error('A repeated key makes semantic comparison ambiguous. Choose As written.');
    // Each difference carries a complete pointer. Bound repeated path prefixes before expanding them.
    for (const doc of [a, b]) {
      let budget = 0;
      function count(n: JsonNode, len: number) {
        if ((budget += len) > limit * 4) throw Error('Paths are too large to compare. Choose a subtree.');
        if (n.kind === 'object') for (const [k, v] of n.entries) count(v, len + k.length + 1);
        else if (n.kind === 'array') for (const v of n.items) count(v, len + 7);
      }
      count(doc.root, 0);
    }
    const result = compareJsonSemantic(
      o.matchKey ? keyed(a.root, o.matchKey) : left,
      o.matchKey ? keyed(b.root, o.matchKey) : right,
    );
    if (!result.ok) throw Error(result.error);
    diffs = result.diffs;
  } else {
    const x = o.ignoreSpace ? a.tokens : left.split('\n', 100001),
      y = o.ignoreSpace ? b.tokens : right.split('\n', 100001);
    if (Math.max(x.length, y.length) > 100000) throw Error('Compare up to 100,000 lines or tokens at once.');
    for (let i = 0; i < Math.max(x.length, y.length); i++) {
      if (x[i] !== y[i])
        diffs.push({
          kind: x[i] === undefined ? 'added' : y[i] === undefined ? 'removed' : 'changed',
          path: (o.ignoreSpace ? 'Token ' : 'Line ') + (i + 1),
          left: x[i],
          right: y[i],
        });
    }
  }
  // Replacing the complete value avoids index shifts when several array items disappear.
  const patch = o.patch && semantic && !o.matchKey;
  const output = patch
    ? diffs.length
      ? '[{"op":"replace","path":"","value":' + b.tokens.join('') + '}]'
      : '[]'
    : diffs.length
      ? diffs
          .flatMap((d) => {
            const label = d.path || '(root)';
            return [
              ...(d.left === undefined ? [] : ['- ' + label + ': ' + d.left]),
              ...(d.right === undefined ? [] : ['+ ' + label + ': ' + d.right]),
            ];
          })
          .join('\n')
      : 'No differences.';
  return { output, diffs };
}
