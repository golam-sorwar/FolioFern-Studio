import type { JsonNode } from '../exact_json';
import { parse } from './document';

const draft = 'https://json-schema.org/draft/2020-12/schema';
type Rule = {
  type?: string | string[];
  required?: string[];
  properties?: Record<string, Rule>;
  items?: Rule;
  additionalProperties?: boolean;
};
export function infer(nodes: JsonNode[]): Rule {
  const kinds = [...new Set(nodes.map((v) => v.kind))];
  const result: Rule = {};
  if (kinds.length) result.type = kinds.length === 1 ? kinds[0] : kinds;
  const objects = nodes.filter((n) => n.kind === 'object');
  const arrays = nodes.filter((n) => n.kind === 'array');
  if (arrays.length) result.items = infer(arrays.flatMap((a) => a.items));
  if (objects.length) {
    const fields = new Map<string, JsonNode[]>();
    for (const obj of objects)
      for (const [k, v] of obj.entries) {
        if (!fields.has(k)) fields.set(k, []);
        fields.get(k)!.push(v);
      }
    result.properties = Object.fromEntries([...fields].map(([key, v]) => [key, infer(v)]));
    result.required = [...fields].filter(([, v]) => v.length === objects.length).map(([k]) => k);
  }
  return result;
}
export function schemaFor(root: JsonNode) {
  return JSON.stringify({ $schema: draft, ...infer([root]) }, null, 2);
}
export function validateSchema(node: JsonNode, source: string) {
  if (source.length > 65536) throw Error('Shorten the schema to 65,536 UTF-16 code units or fewer.');
  if (parse(source).repeated.length) throw Error('Use unique keys in the schema.');
  const rule = JSON.parse(source);
  const known = ['$schema', 'title', 'description', 'type', 'properties', 'required', 'items', 'additionalProperties'];
  const types = ['object', 'array', 'boolean', 'number', 'string', 'null', 'integer'];
  const fail = (msg: string): never => {
    throw Error('Schema · ' + msg);
  };
  function check(r: Rule, depth = 0) {
    if (depth > 64 || !r || typeof r !== 'object' || Array.isArray(r)) fail('Use an object schema up to 64 levels.');
    for (const k of Object.keys(r)) if (!known.includes(k)) fail('Unsupported keyword ' + k);
    if ('$schema' in r && r.$schema !== draft) fail('Only the local 2020-12 subset is supported.');
    if (r.type !== undefined) {
      const list = Array.isArray(r.type) ? r.type : [r.type];
      if (!list.length || list.length !== new Set(list).size || !list.every((t) => types.includes(t))) fail('Invalid type.');
    }
    if (r.properties !== undefined) {
      if (!r.properties || typeof r.properties !== 'object' || Array.isArray(r.properties))
        fail('Expected properties to be an object.');
      Object.values(r.properties).forEach((item) => check(item, depth + 1));
    }
    if (r.required !== undefined) {
      const keys = r.required;
      if (!Array.isArray(keys) || keys.length !== new Set(keys).size || !keys.every((k) => typeof k === 'string'))
        fail('Invalid required list.');
    }
    if (r.additionalProperties !== undefined && typeof r.additionalProperties !== 'boolean')
      fail('Use true or false for additionalProperties.');
    if (r.items !== undefined) check(r.items, depth + 1);
  }
  check(rule);
  let budget = 250000;
  const issues: string[] = [];
  function visit(n: JsonNode, r: Rule, path: string) {
    if (issues.length >= 50) return;
    if (--budget < 0) fail('Too many checks. Use a smaller schema.');
    if (r.type && ![r.type].flat().some((t) => t === n.kind || (t === 'integer' && n.kind === 'number' && isInteger(n.text))))
      issues.push(path + ' expects ' + [r.type].flat().join(' or '));
    if (n.kind === 'array' && r.items) n.items.forEach((v, i) => visit(v, r.items!, path + '[' + i + ']'));
    if (n.kind === 'object') {
      const keys = new Set(n.entries.map(([k]) => k));
      for (const k of r.required ?? []) {
        if (--budget < 0) fail('Too many checks. Use a smaller schema.');
        if (!keys.has(k) && issues.length < 50) issues.push(path + ' needs ' + k);
      }
      for (const [k, v] of n.entries) {
        if (r.properties && Object.hasOwn(r.properties, k)) visit(v, r.properties[k]!, path + '[' + JSON.stringify(k) + ']');
        else if (r.additionalProperties === false && issues.length < 50) issues.push(path + ' has unexpected key ' + k);
      }
    }
  }
  visit(node, rule, '$');
  return issues;
}
function isInteger(raw: string) {
  const [mantissa, exp] = raw.split(/[eE]/);
  const digits = mantissa!.replace(/[-.]/g, '');
  const fraction = mantissa!.split('.')[1]?.length ?? 0;
  return !/[1-9]/.test(digits) || Number(exp ?? 0) >= fraction - (digits.length - digits.replace(/0+$/, '').length);
}
