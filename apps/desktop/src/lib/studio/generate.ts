import { defaults, type Options } from './document';
import { compactJson, readJson, type JsonNode } from '../exact_json';
/** Rows times fields. Above this the text would be too large to show. */
const MOST_CELLS = 1_000_000;

type Kind = 'int' | 'float' | 'bool' | 'string' | 'array' | 'object';

interface RecordField {
  name: string;
  /** Some records do not have it. */
  missing: boolean;
  /** Some records hold null. */
  empty: boolean;
  kinds: Set<Kind>;
  /** A whole number that does not fit in 64 bits. */
  long: boolean;
}

function fieldsOf(records: Map<string, JsonNode>[], names: Set<string>): RecordField[] {
  return [...names].map((name) => {
    const field: RecordField = { name, missing: false, empty: false, kinds: new Set(), long: false };
    for (const record of records) {
      const value = record.get(name);
      if (!value) field.missing = true;
      else if (value.kind === 'null') field.empty = true;
      else if (value.kind === 'boolean') field.kinds.add('bool');
      else if (value.kind !== 'number') field.kinds.add(value.kind);
      else if (/^-?\d+$/.test(value.text)) {
        field.kinds.add('int');
        if (value.text.length > 20) {
          field.long = true;
          continue;
        }
        const whole = BigInt(value.text);
        field.long ||= whole !== BigInt.asIntN(64, whole);
      } else field.kinds.add('float');
    }
    return field;
  });
}

/** A name that may be used as it is, once, in the generated language. */
function identifier(name: string, unwanted: RegExp, reserved: ReadonlySet<string>, used: Set<string>): string {
  let plain = name.replace(unwanted, '_').replace(/^_+/, '') || 'field';
  if (/^\d/.test(plain)) plain = `field${plain}`;
  if (reserved.has(plain)) plain = `${plain}_`;
  let free = plain;
  for (let n = 2; used.has(free); n += 1) free = `${plain}${n}`;
  used.add(free);
  return free;
}

const DART_RESERVED = new Set(
  (
    'assert async await break case catch class const continue default do else enum extends false final finally for if in ' +
    'is new null rethrow return super switch this throw true try var void when while with yield ' +
    'int double num bool String List Map Object BigInt dynamic hashCode runtimeType toString noSuchMethod'
  ).split(' '),
);
const TYPE_WORDS = new Set(
  (
    'abstract arguments as async await boolean break case catch class const continue debugger declare default delete do else enum ' +
    'eval export extends false finally for from function if implements import in instanceof interface let module namespace new null ' +
    'number object package private protected public return static string super switch symbol this throw true try typeof var void ' +
    'while with yield any bigint never undefined unknown'
  ).split(' '),
);
const PHP_TYPES = new Set(
  (
    'and array callable clone die echo elseif empty enddeclare endfor endforeach endif endswitch endwhile exit final float foreach ' +
    'global goto include include_once insteadof int isset iterable list match mixed or parent print readonly require require_once ' +
    'self trait unset use xor bool resource numeric __halt_compiler fn yield'
  ).split(' '),
);
const DART_TYPES = new Set(
  (
    'abstract as base covariant deferred export extension external factory Function get hide implements import interface late ' +
    'library mixin Never Null on operator part required sealed set show static typedef _'
  ).split(' '),
);
const PHP_RESERVED = new Set(['this', 'GLOBALS']);

const typeScript = (field: RecordField): string => {
  const names: Record<Kind, string> = {
    int: 'number',
    float: 'number',
    bool: 'boolean',
    string: 'string',
    array: 'unknown[]',
    object: 'object',
  };
  const types = new Set([...field.kinds].map((k) => names[k]));
  if (field.empty) types.add('null');
  return [...types].join(' | ');
};

function dartType(field: RecordField): string {
  const kinds = new Set(field.kinds);
  let type = 'Object';
  if (kinds.has('float') && [...kinds].every((k) => k === 'int' || k === 'float')) type = kinds.has('int') ? 'num' : 'double';
  else if (kinds.size === 1) {
    const [only] = kinds;
    type = {
      int: field.long ? 'BigInt' : 'int',
      float: 'double',
      bool: 'bool',
      string: 'String',
      array: 'List<dynamic>',
      object: 'Map<String, dynamic>',
    }[only!];
  }
  const optional = field.missing || field.empty || !kinds.size;
  return type + (optional ? '?' : '');
}

function phpType(field: RecordField): string {
  const kinds = new Set(field.kinds);
  if (kinds.has('float')) kinds.delete('int');
  const names: Record<Kind, string> = {
    int: 'int',
    float: 'float',
    bool: 'bool',
    string: 'string',
    array: 'array',
    object: 'array',
  };
  const types = [...new Set([...kinds].map((k) => names[k]))];
  if (!types.length) return 'mixed';
  if (!field.missing && !field.empty) return types.join('|');
  return types.length === 1 ? `?${types[0]}` : `${types.join('|')}|null`;
}

const sqlText = (text: string) => `'${text.replace(/'/g, "''")}'`;

function sqlValue(value: JsonNode | undefined): string {
  if (!value || value.kind === 'null') return 'NULL';
  if (value.kind === 'number') return value.text;
  if (value.kind === 'boolean') return value.value ? 'TRUE' : 'FALSE';
  return sqlText(value.kind === 'string' ? value.value : compactJson(value));
}

export function generateCodeFromJson(
  input: string,
  target: 'typescript' | 'dart' | 'php' | 'sql',
  typeName = 'RecordItem',
  options: Options = defaults,
  depth = 0,
): { ok: boolean; output: string; error: string | null } {
  const refuse = (error: string) => ({ ok: false, output: '', error });
  if (depth > 16 || typeName.length > 160) return refuse('Shorten the model name or select a smaller subtree.');
  const read = readJson(input);
  if (!read.ok) return refuse(read.error);
  const rows = read.root.kind === 'array' ? read.root.items : [read.root];
  if (!rows.length) return refuse('Provide a JSON object or an array of objects.');
  const records: Map<string, JsonNode>[] = [];
  for (const [i, row] of rows.entries()) {
    if (row.kind !== 'object') {
      return refuse(
        read.root.kind === 'array'
          ? `Item ${i + 1} is not an object, so nothing was generated.`
          : 'Provide a JSON object or an array of objects.',
      );
    }
    const record = new Map<string, JsonNode>();
    for (const [name, value] of row.entries) {
      if (record.has(name)) return refuse(`“${name}” is written more than once in one object. Remove the repeat first.`);
      record.set(name, value);
    }
    records.push(record);
  }
  const names = new Set(records.flatMap((record) => [...record.keys()]));
  if (!names.size) return refuse('The records have no fields.');
  if (records.length * names.size > MOST_CELLS) return refuse('There are too many records and fields to show at once.');
  if (read.repeated.length) return refuse('Resolve duplicate fields before generating code.');
  if (names.size > 1000 || [...names].some((n) => n.length > 1024)) return refuse('Choose fewer or shorter fields.');
  const fields = fieldsOf(records, names);
  const cleaned = typeName.replace(/[^A-Za-z0-9_]/g, '') || 'RecordItem';
  const reserved =
    target === 'dart'
      ? DART_RESERVED.has(cleaned) || DART_TYPES.has(cleaned)
      : target === 'php'
        ? TYPE_WORDS.has(cleaned.toLowerCase()) || PHP_TYPES.has(cleaned.toLowerCase())
        : TYPE_WORDS.has(cleaned);
  const safeName = /^\d/.test(cleaned) ? `T${cleaned}` : reserved ? `${cleaned}Item` : cleaned;
  const done = (output: string) => ({ ok: true, output, error: null });

  const casing = (key: string) =>
    options.casing === 'camelCase'
      ? key.replace(/[_ -]+(\w)/g, (_, x: string) => x.toUpperCase()).replace(/^[A-Z]/, (x) => x.toLowerCase())
      : options.casing === 'snake_case'
        ? key
            .replace(/([a-z])([A-Z])/g, '$1_$2')
            .replace(/[- ]/g, '_')
            .toLowerCase()
        : key;
  const children: string[] = [];
  const models = new Map<string, { name: string; array: boolean }>();
  if (options.nested && (target === 'typescript' || target === 'dart')) {
    for (const [i, f] of fields.entries()) {
      if (f.kinds.size !== 1 || (!f.kinds.has('array') && !f.kinds.has('object'))) continue;
      const values = records.flatMap((r) => {
        const n = r.get(f.name);
        return !n || n.kind === 'null' ? [] : n.kind === 'array' ? n.items : [n];
      });
      if (
        !values.length ||
        !values.every((n) => n.kind === 'object') ||
        !values.some((n) => n.kind === 'object' && n.entries.length)
      )
        continue;
      const name = safeName + '_' + (i + 1) + '_' + (f.name.replace(/[^A-Za-z0-9]/g, '').slice(0, 24) || 'Child');
      const child = generateCodeFromJson('[' + values.map(compactJson).join(',') + ']', target, name, options, depth + 1);
      if (!child.ok) return child;
      models.set(f.name, { name, array: f.kinds.has('array') });
      children.push(child.output);
    }
  }
  const append = (model: string) => done([model, ...children].join('\n\n'));
  if (target === 'typescript') {
    const lines = fields.map((f) => {
      const key = /^[A-Za-z_$][\w$]*$/.test(f.name) ? f.name : JSON.stringify(f.name);
      const model = models.get(f.name);
      const type = model ? model.name + (model.array ? '[]' : '') + (f.empty ? ' | null' : '') : typeScript(f);
      return '  ' + (options.immutable ? 'readonly ' : '') + key + (f.missing ? '?' : '') + ': ' + type + ';';
    });
    return append(
      'export ' +
        (options.alias ? 'type ' : 'interface ') +
        safeName +
        (options.alias ? ' =' : '') +
        ' {\n' +
        lines.join('\n') +
        '\n}' +
        (options.alias ? ';' : ''),
    );
  }
  // Where a name had to change, the one in the data is noted above it.
  const note = (name: string, used: string) =>
    name === used ? '' : `  // JSON key: ${JSON.stringify(name).replace(/\?>/g, '? >')}\n`;
  if (target === 'dart') {
    const used = new Set<string>([safeName, 'fromJson', 'toJson', 'copyWith']);
    const named = fields.map((f) => ({ f, name: identifier(casing(f.name), /[^A-Za-z0-9_$]/g, DART_RESERVED, used) }));
    const types = named.map(({ f }) => {
      const model = models.get(f.name);
      return model ? (model.array ? 'List<' + model.name + '>' : model.name) + (f.missing || f.empty ? '?' : '') : dartType(f);
    });
    const lines = named.map(({ f, name }, i) => note(f.name, name) + '  final ' + types[i] + ' ' + name + ';');
    const ctor = named.map(({ name }, i) => '    ' + (types[i]!.endsWith('?') ? '' : 'required ') + 'this.' + name + ',');
    let body = 'class ' + safeName + ' {\n' + lines.join('\n') + '\n\n  const ' + safeName + '({\n' + ctor.join('\n') + '\n  });';
    const key = (k: string) => JSON.stringify(k).replaceAll('$', '\\$');
    if (options.methods) {
      const read = named.map(({ name, f }, i) => {
        const t = types[i]!,
          raw = 'json[' + key(f.name) + ']',
          model = models.get(f.name);
        const convert = model
          ? model.array
            ? '(' + raw + ' as List).map((v) => ' + model.name + '.fromJson(v as Map<String, dynamic>)).toList()'
            : model.name + '.fromJson(' + raw + ' as Map<String, dynamic>)'
          : t.startsWith('BigInt')
            ? 'BigInt.parse(' + raw + '.toString())'
            : t.startsWith('double')
              ? '(' + raw + ' as num).toDouble()'
              : raw + ' as ' + t;
        return '    ' + name + ': ' + (t.endsWith('?') ? raw + ' == null ? null : ' : '') + convert + ',';
      });
      const write = named.map(({ name, f }, i) => {
        const m = models.get(f.name);
        const suffix = m
          ? m.array
            ? '.map((v) => v.toJson()).toList()'
            : '.toJson()'
          : types[i]!.startsWith('BigInt')
            ? '.toString()'
            : '';
        return '    ' + key(f.name) + ': ' + name + (suffix && types[i]!.endsWith('?') ? '?' : '') + suffix + ',';
      });
      body +=
        '\n\n  factory ' +
        safeName +
        '.fromJson(Map<String, dynamic> json) => ' +
        safeName +
        '(\n' +
        read.join('\n') +
        '\n  );\n\n  Map<String, dynamic> toJson() => {\n' +
        write.join('\n') +
        '\n  };';
    }
    if (options.copyWith)
      body +=
        '\n\n  ' +
        safeName +
        ' copyWith({' +
        named.map(({ name }, i) => types[i]!.replace(/\?$/, '') + '? ' + name).join(', ') +
        '}) => ' +
        safeName +
        '(\n' +
        named.map(({ name }) => '    ' + name + ': ' + name + ' ?? this.' + name + ',').join('\n') +
        '\n  );';
    return append(body + '\n}');
  }
  if (target === 'php') {
    if (options.namespace && !options.namespace.split('\\').every((s) => /^[a-zA-Z_]\w*$/.test(s)))
      return refuse('Use a valid PHP namespace.');
    const used = new Set<string>();
    const props = fields.map((f) => ({ f, name: identifier(casing(f.name), /[^A-Za-z0-9_]/g, PHP_RESERVED, used) }));
    const key = (s: string) => "'" + s.replaceAll('\\', '\\\\').replaceAll("'", "\\'") + "'";
    if (fields.some((f) => f.name.includes('\0'))) return refuse('PHP property keys cannot contain a null byte here.');
    const args = props.map(({ name, f }) => note(f.name, name) + '    public ' + phpType(f) + ' $' + name + ',');
    let body =
      '<?php\n' +
      (options.namespace ? 'namespace ' + options.namespace + ';\n\n' : '') +
      'final class ' +
      safeName +
      '\n{\n  public function __construct(\n' +
      args.join('\n') +
      '\n  ) {}';
    if (options.methods)
      body +=
        '\n\n  public static function fromArray(array $data): self\n  {\n    return new self(\n' +
        props.map(({ f }) => '      $data[' + key(f.name) + ']' + (f.missing ? ' ?? null' : '') + ',').join('\n') +
        '\n    );\n  }\n\n  public function toArray(): array\n  {\n    return [\n' +
        props.map(({ f, name }) => '      ' + key(f.name) + ' => $this->' + name + ',').join('\n') +
        '\n    ];\n  }';
    return done(body + '\n}');
  }
  const quote = options.dialect === 'MySQL' ? '\x60' : '"';
  const sqlName = (s: string) => quote + s.replaceAll(quote, quote + quote) + quote;
  // SQL INSERT, with the quoting of the SQL standard.
  if (fields.some((f) => !f.name || f.name.includes('\0'))) return refuse('A field name can’t be used as an SQL column.');
  if (typeName.includes('\0')) return refuse('An SQL table name cannot contain a null character.');
  // Keep the existing lowercase convention for ordinary names. Preserve quoted identifiers verbatim.
  const table = sqlName(/^[A-Za-z_][A-Za-z0-9_]*$/.test(typeName) ? typeName.toLowerCase() : typeName || 'recorditem');
  const columns = fields.map((f) => sqlName(f.name)).join(', ');
  const statements: string[] = [];
  if ((columns.length + table.length + 28) * records.length > 8000000) return refuse('These SQL statements are too large.');
  if (options.sql !== 'Insert') {
    if (options.primary && !names.has(options.primary)) return refuse('Choose an existing primary key.');
    const definitions = fields.map((f) => {
      const all = [...f.kinds];
      const type =
        all.length && all.every((k) => k === 'int' || k === 'float')
          ? f.kinds.has('float') || f.long
            ? 'NUMERIC'
            : 'BIGINT'
          : all.length === 1 && all[0] === 'bool'
            ? 'BOOLEAN'
            : 'TEXT';
      return '  ' + sqlName(f.name) + ' ' + type + (f.name === options.primary ? ' PRIMARY KEY' : '');
    });
    statements.push('CREATE TABLE ' + table + ' (\n' + definitions.join(',\n') + '\n);');
  }
  if (options.sql !== 'Create')
    for (const record of records) {
      const values = fields.map((f) => sqlValue(record.get(f.name)));
      if (values.some((v) => v.includes('\0'))) return refuse('A value holds a null character, which SQL text can’t carry.');
      statements.push(`INSERT INTO ${table} (${columns}) VALUES (${values.join(', ')});`);
    }
  if (options.dialect === 'MySQL' && statements.some((s) => s.includes('\\')))
    return refuse('Backslashes depend on MySQL settings. Use a different dialect or remove them.');
  // MySQL reads a backslash inside quotes as the start of an escape unless it is told not to.
  if (statements.some((line) => line.includes('\\'))) {
    statements.unshift('-- Holds backslashes. In MySQL, turn on NO_BACKSLASH_ESCAPES and ANSI_QUOTES first.');
  }
  return done(statements.join('\n'));
}
