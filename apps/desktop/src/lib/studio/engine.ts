import { type JsonDiffEntry } from '../exact_json';
import { parse, format, checkSize, bytes, path, indexDocument, limit, type Options, type Branch } from './document';
import { compare, readCsv, csv, table, jsonLines, type Table } from './transform';
import { generateCodeFromJson } from './generate';
import { schemaFor, validateSchema } from './schema';
import { model } from './models';

export const modes = ['Format', 'Tree', 'Compare', 'Convert', 'Generate Code', 'Graph', 'Table'] as const;
export type Mode = (typeof modes)[number];
export interface Request {
  source: string;
  secondary: string;
  mode: Mode;
  options: Options;
}
export function empty() {
  return {
    output: '',
    error: '',
    issues: [] as string[],
    locations: [] as number[],
    rows: [] as Branch[],
    diffs: [] as JsonDiffEntry[],
    data: null as Table | null,
    valid: false,
    objects: 0,
    arrays: 0,
    depth: 0,
    size: 0,
    lines: 0,
    characters: 0,
    nativeConversion: false,
  };
}
export type Result = ReturnType<typeof empty>;
export function processDocument({ source, secondary, mode, options: o }: Request): Result {
  const r = empty();
  try {
    if (!source) return r;
    checkSize(source);
    r.size = bytes(source);
    r.lines = source.split(/\r\n?|\n/).length;
    for (const _ of source) r.characters++;
    if (mode === 'Convert' && o.from !== 'json') {
      if (o.from === 'csv') {
        r.output = readCsv(source, o);
        r.issues.push('CSV fields are read as strings.');
      } else if (o.from === 'jsonl') r.output = jsonLines(source, o);
      else r.nativeConversion = true;
      if (bytes(r.output) > limit * 4) throw Error('Output exceeds 8 MiB. Choose a smaller selection.');
      return r;
    }
    const doc = parse(source);
    const rows = indexDocument(source, doc);
    for (const row of rows) {
      if (row.kind === 'object') r.objects++;
      if (row.kind === 'array') r.arrays++;
      r.depth = Math.max(r.depth, row.depth);
      if (row.duplicate && r.issues.length < 50) {
        r.issues.push('“' + row.key.slice(0, 100) + '” is written more than once at ' + path(rows, row).slice(0, 180));
        r.locations.push(row.keyStart);
      }
    }
    r.rows = rows;
    r.valid = true;
    if (o.schema && mode === 'Format') {
      const issues = validateSchema(doc.root, o.schema);
      r.issues.push(...issues);
      if (issues.length) {
        r.error = 'The document does not match the local schema.';
        return r;
      }
    }
    if (mode === 'Compare' || mode === 'Generate Code') {
      const row = rows[o.scope];
      const input = row ? source.slice(row.start, row.end) : source;
      if (mode === 'Compare') {
        if (!secondary) return r;
        Object.assign(r, compare(input, secondary, o));
      } else {
        const data = row ? parse(input) : doc;
        if (data.repeated.length)
          throw Error('“' + data.repeated[0] + '” is written more than once. Resolve duplicate keys first.');
        const target = o.target.split(' ')[0]!.toLowerCase();
        if (o.target === 'JSON Schema') r.output = schemaFor(data.root);
        else if (['dart', 'typescript', 'php', 'sql'].includes(target)) {
          const made = generateCodeFromJson(input, target as Parameters<typeof generateCodeFromJson>[1], o.name, o);
          if (!made.ok) throw Error(made.error!);
          r.output = made.output;
          if (target === 'sql')
            r.issues.push('Review database ranges and keys. Missing fields become NULL and nested values become JSON text.');
          else if (target !== 'typescript')
            r.issues.push('Missing fields may become null. Check mixed types and large numbers before use.');
        } else {
          r.output = model(data.root, o);
          r.issues.push(
            'Sample model. Review optional fields, nested types, names and numeric ranges. ' +
              ((
                {
                  Java: 'Uses Jackson.',
                  Kotlin: 'Uses Gson.',
                  Rust: 'Uses serde and serde_json.',
                  Python: 'Keys are in field metadata.',
                } as Record<string, string>
              )[o.target] || ''),
          );
        }
        if (data.tokens.some((t) => /^-?\d{16}|^-?\d.*[eE]/.test(t)))
          r.issues.push('Large numbers may lose precision in the target runtime.');
      }
    } else if (mode === 'Convert' || mode === 'Table') {
      if (doc.repeated.length) throw Error('Resolve repeated keys before converting.');
      if (mode === 'Table' || o.to === 'csv') {
        r.data = table(doc.root, o);
        r.output = csv(r.data, o);
        r.issues.push('CSV stores text. Missing cells are blank. Formula-like cells get a protective apostrophe.');
      } else if (o.to === 'jsonl') r.output = jsonLines(source, o);
      else r.nativeConversion = true;
    } else r.output = format(doc, o);
    if (bytes(r.output) > limit * 4) throw Error('Output exceeds 8 MiB. Choose a smaller selection.');
  } catch (e) {
    r.output = '';
    r.error = e instanceof Error ? e.message : String(e);
  }
  return r;
}
