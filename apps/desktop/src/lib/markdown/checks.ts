/** What is worth a look in a document: links that lead nowhere, names given twice, files that are gone. */
import type { MdDiagnostic } from '@/bindings/MdDiagnostic';
import type { MdHeading } from '@/bindings/MdHeading';
import { decode } from './figures';
import type { Desk } from './desk';
import type { Lines, Span } from './text';

export interface Check {
  what: string;
  detail: string;
  range: Span;
  /** A mistake, not only a hint. */
  bad: boolean;
  /** An address that can be linked anew. */
  relink?: string;
  picture?: boolean;
  /** A table that can be repaired. */
  table?: boolean;
}
const names: Record<string, string> = {
  'anchor-twice': 'Two places have the same name, so links reach the first one',
  'link-target-missing': 'No place here has this name',
  'reference-missing': 'This reference isn’t defined',
  'note-missing': 'This note isn’t written anywhere',
  'table-cells-extra': 'This row has more cells than the heading; the ones behind aren’t shown',
  'picture-remote': 'Pictures from the internet are never loaded',
  'picture-outside': 'This picture is at a fixed place on one computer',
  'html-left-out': 'This HTML isn’t shown, because it could be harmful or isn’t known',
  'container-kept': 'This box isn’t known and is shown as it is written',
  'front-matter-odd': 'These properties can’t be read',
  'nested-too-deep': 'Nested too deeply, so what is further in stands at the last level',
  'active-content-removed': 'Active content is never run and was left out',
};
export const say = (d: MdDiagnostic): Check => ({
  what: names[d.code] ?? 'Something here can’t be shown',
  detail: d.detail,
  range: d.range,
  bad: d.severity === 'problem',
  table: d.code === 'table-cells-extra',
});
/** Steps over a level, which screen readers announce as a missing part. */
export function levels(list: MdHeading[], l: Lines): Check[] {
  const out: Check[] = [];
  list.forEach((h, i) => {
    const before = list[i - 1]?.level ?? h.level;
    if (h.level > before + 1)
      out.push({
        what: `Goes from heading ${before} to heading ${h.level}`,
        detail: h.words,
        range: { start: h.start, end: Math.min(l.length, l.start(l.line(h.start)) + l.text[l.line(h.start)]!.length) },
        bad: false,
      });
  });
  return out;
}
/** Files and pictures the document speaks of that aren’t there. Only allowed places can be looked at. */
export async function files(d: Desk): Promise<{ list: Check[]; unknown: number }> {
  const all = (await d.assets()).filter((a) => a.place === 'local' || a.place === 'absolute').slice(0, 1000),
    addresses = [...new Set(all.map((a) => a.address))];
  if (!addresses.length) return { list: [], unknown: 0 };
  const state = await d.files(addresses),
    of = new Map(addresses.map((a, i) => [a, state[i]]));
  return {
    list: all
      .filter((a) => of.get(a.address) === 'missing')
      .map((a) => ({
        what: a.kind === 'picture' ? 'This picture wasn’t found' : 'This file wasn’t found',
        detail: decode(a.address),
        range: a.range,
        bad: true,
        relink: a.address,
        picture: a.kind === 'picture',
      })),
    unknown: addresses.filter((a) => of.get(a) === 'ask').length,
  };
}
