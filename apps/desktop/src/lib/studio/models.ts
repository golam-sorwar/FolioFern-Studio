import { type JsonNode } from '../exact_json';
import { infer } from './schema';
import type { Options } from './document';

const mappings = {
  Python: ['str', 'bool', 'int', 'float', 'list[Any]', 'dict[str, Any]', 'Any'],
  Go: ['string', 'bool', 'int64', 'float64', '[]any', 'map[string]any', 'any'],
  Rust: ['String', 'bool', 'i64', 'f64', 'Vec<serde_json::Value>', 'serde_json::Value', 'serde_json::Value'],
  'C#': ['string', 'bool', 'long', 'double', 'object[]', 'object', 'object'],
  Java: ['String', 'Boolean', 'Long', 'Double', 'Object[]', 'Object', 'Object'],
  Kotlin: ['String', 'Boolean', 'Long', 'Double', 'List<Any?>', 'Map<String, Any?>', 'Any'],
  Swift: ['String', 'Bool', 'Int', 'Double', '', '', ''],
};
export const languages = ['TypeScript', 'Dart', 'PHP', 'SQL INSERT', 'JSON Schema', ...Object.keys(mappings)];
export function model(root: JsonNode, o: Options) {
  const nodes = root.kind === 'array' ? root.items : [root];
  if (!nodes.length || nodes.some((n) => n.kind !== 'object')) throw Error('Choose an object or array of objects.');
  const shape = infer(nodes);
  const name = o.name;
  if (
    !/^[A-Z][A-Za-z0-9_]{0,80}$/.test(name) ||
    /^(String|Int|Bool|Boolean|Double|Long|Object|List|Map|Any|Self|Type|Codable|Optional|CodingKeys|Vec|Option|Serialize|Deserialize)$/.test(
      name,
    )
  )
    throw Error('Choose a distinct model name starting with a capital letter.');
  const t = o.target;
  const types = mappings[t as keyof typeof mappings];
  const fields = Object.entries(shape.properties ?? {});
  if (!fields.length || fields.length > 500 || nodes.length * fields.length > 250000)
    throw Error('Use 1–500 fields and up to 250,000 cells.');
  const used = new Set([name, 'field', 'CodingKeys']);
  const keys: string[] = [];
  const lines = fields.map(([key, s], i) => {
    if (key.length > 256 || /[\x00-\x1f\u2028\u2029]/.test(key)) throw Error('Use short keys without control characters.');
    const values = [s.type].flat();
    const nullable = values.includes('null') || !shape.required?.includes(key);
    const kinds = values.filter((k) => k !== 'null');
    const integral =
      kinds.includes('number') &&
      nodes.every((n) => {
        const v = n.kind === 'object' ? n.entries.find(([k]) => k === key)?.[1] : undefined;
        return v?.kind !== 'number' || /^-?\d{1,15}$/.test(v.text);
      });
    const type =
      types[
        kinds.length === 1
          ? (({ string: 0, boolean: 1, number: integral ? 2 : 3, array: 4, object: 5 } as Record<string, number>)[kinds[0]!] ?? 6)
          : 6
      ];
    if (!type) throw Error('Swift supports flat records with known scalar types. Select a smaller object.');
    let id = key.replace(/[^a-zA-Z0-9_]/g, '_');
    if (
      !/^[A-Za-z]/.test(id) ||
      /^(field|None|True|False|Self|Any|str|bool|float|list|dict|try|except|raise|lambda|yield|finally|and|or|not|then|while|elif|pass|assert|global|del|break|continue|with|nonlocal|do|defer|switch|where|inout|init|throws|throw|catch|protocol|extension|operator|mut|mod|use|crate|dyn|impl|pub|const|loop|move|unsafe|extern|fn|override|interface|extends|implements|abstract|protected|long|double|byte|short|char|void|boolean|class|type|from|object|private|var|self|int|return|is|func|let|struct|static|def|in|for|as|new|import|true|false|null|public|final|if|else|this|case|default|package|switch|enum|trait|ref|super|val|async|await)$/.test(
        id,
      )
    )
      id = 'field_' + id;
    if (t === 'Go' || t === 'C#') id = id[0]!.toUpperCase() + id.slice(1);
    if (used.has(id)) id += '_' + i;
    while (used.has(id)) id += '_';
    used.add(id);
    const raw = JSON.stringify(key);
    if (t === 'Python')
      return '    ' + id + ': ' + type + (nullable ? ' | None' : '') + ' = field(metadata={"json": ' + raw + '})';
    if (t === 'Go') {
      if (!/^[a-zA-Z0-9_ .-]+$/.test(key) || key === '-') throw Error('This key cannot be represented in a Go JSON tag.');
      return '    ' + id + ' ' + (nullable ? '*' : '') + type + ' \x60json:' + raw + '\x60';
    }
    if (t === 'Rust')
      return '    #[serde(rename = ' + raw + ')]\n    pub ' + id + ': ' + (nullable ? 'Option<' + type + '>' : type) + ',';
    if (t === 'C#')
      return (
        '    [System.Text.Json.Serialization.JsonPropertyName(' +
        raw +
        ')]\n    public ' +
        type +
        (nullable ? '?' : '') +
        ' ' +
        id +
        ' { get; set; }'
      );
    if (t === 'Java')
      return '    @com.fasterxml.jackson.annotation.JsonProperty(' + raw + ')\n    public ' + type + ' ' + id + ';';
    if (t === 'Kotlin')
      return (
        '    @com.google.gson.annotations.SerializedName(' +
        raw.replaceAll('$', '\\$') +
        ')\n    val ' +
        id +
        ': ' +
        type +
        (nullable ? '?' : '')
      );
    keys.push('        case ' + id + ' = ' + raw);
    return '    let ' + id + ': ' + type + (nullable ? '?' : '');
  });
  const body = lines.join('\n');
  if (t === 'Python')
    return 'from dataclasses import dataclass, field\nfrom typing import Any\n\n@dataclass\nclass ' + name + ':\n' + body;
  if (t === 'Kotlin') return 'data class ' + name + '(\n' + lines.join(',\n') + '\n)';
  const start: Record<string, string> = {
    Go: 'type ' + name + ' struct',
    Swift: 'struct ' + name + ': Codable',
    Rust: '#[derive(serde::Serialize, serde::Deserialize)]\npub struct ' + name,
    Java: 'public class ' + name,
    'C#': 'public sealed class ' + name,
  };
  return (
    start[t] +
    ' {\n' +
    body +
    (keys.length ? '\n    enum CodingKeys: String, CodingKey {\n' + keys.join('\n') + '\n    }' : '') +
    '\n}'
  );
}
