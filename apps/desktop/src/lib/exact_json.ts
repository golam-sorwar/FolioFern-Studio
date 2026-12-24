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
  { ok: true; root: JsonNode; tokens: string[]; repeated: string[] } | { ok: false; error: string };

export function readJson(input: string): JsonRead {
  try {
    // Only for the check and its message. The values are taken from the text itself.
    JSON.parse(input);
  } catch (e) {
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
