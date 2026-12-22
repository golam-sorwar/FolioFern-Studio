/** Text with changes of look, independent of how it is shown. */
import type { TextSpan } from '@/bindings/TextSpan';
import type { TextStyle } from '@/bindings/TextStyle';

export type Look = Omit<TextStyle, 'from' | 'to'>;
/** A part of a paragraph: the original span it looks like, and what was changed on top. */
export interface Piece {
  text: string;
  span: number;
  set: Look;
}
const keys = ['font', 'size', 'colour', 'bold', 'italic', 'underline', 'strike'] as const;
const same = (a: Look, b: Look) => keys.every((k) => a[k] === b[k]);

export const split = (text: string, spans: TextSpan[]): Piece[] =>
  spans.length ? spans.map((s, span) => ({ text: text.slice(s.from, s.to), span, set: {} })) : [{ text, span: 0, set: {} }];
export const joined = (p: Piece[]): string => p.map((x) => x.text).join('');
/** How a piece looks now. */
export function lookOf(p: Piece | undefined, spans: TextSpan[]): Required<Look> {
  const s = spans[p?.span ?? 0] ?? spans[0];
  const {
    font = 'Text',
    size = 12,
    colour = '#000000',
    bold = false,
    italic = false,
    underline = false,
    strike = false,
  } = s ?? {};
  const set = Object.fromEntries(keys.filter((k) => p?.set[k] !== undefined).map((k) => [k, p!.set[k]]));
  return { font, size, colour, bold, italic, underline, strike, ...set };
}
/** Joins neighbours that look the same and drops empty ones. */
export function tidy(list: Piece[]): Piece[] {
  const out: Piece[] = [];
  for (const p of list) {
    const l = out.at(-1);
    if (l && (!p.text || (l.span === p.span && same(l.set, p.set)))) l.text += p.text;
    else if (l && !l.text) out[out.length - 1] = { ...p };
    else out.push({ ...p });
  }
  return out;
}
/** Applies a change of look between two positions. */
export function restyle(list: Piece[], from: number, to: number, change: Look, spans: TextSpan[]): Piece[] {
  let at = 0;
  const out: Piece[] = [];
  for (const p of list) {
    const a = Math.max(0, Math.min(p.text.length, from - at)),
      b = Math.max(a, Math.min(p.text.length, to - at));
    at += p.text.length;
    const set: Look = { ...p.set, ...change },
      was = lookOf({ ...p, set: {} }, spans);
    // Going back to the original look is no change at all.
    for (const k of keys) if (set[k] === was[k]) delete set[k];
    out.push({ ...p, text: p.text.slice(0, a) }, { ...p, text: p.text.slice(a, b), set }, { ...p, text: p.text.slice(b) });
  }
  return tidy(out.filter((p) => p.text));
}
/** What the engine needs to know: changed looks with their places in the new text. */
export function changes(list: Piece[]): TextStyle[] {
  let at = 0;
  const out: TextStyle[] = [];
  for (const p of tidy(list)) {
    if (p.text && Object.keys(p.set).length) out.push({ from: at, to: at + p.text.length, ...p.set });
    at += p.text.length;
  }
  return out;
}
/** The piece that a position belongs to; a boundary belongs to the piece before it. */
export function pieceAt(list: Piece[], from: number, to = from): Piece | undefined {
  let at = 0;
  for (const p of list) {
    const end = at + p.text.length;
    if (from < to ? from < end : from <= end) return p;
    at = end;
  }
  return list.at(-1);
}
/** Closest screen fonts for a document font, for typing only; the page keeps the real one. */
export function screenFont(name: string): string {
  const base = name.replace(/^[A-Z]{6}\+/, '').replace(/["\\;{}]/g, ''),
    plain = base.replace(/[-,].*$|(PS)?MT$/g, '').replace(/([a-z])([A-Z])/g, '$1 $2');
  const kind = /mono|courier|consol/i.test(base)
    ? "'Liberation Mono', 'Courier New', monospace"
    : /times|serif|roman|georgia|garamond|cambria|book|palatino|minion|cmr/i.test(base) && !/sans/i.test(base)
      ? "'Liberation Serif', 'Times New Roman', serif"
      : "'Liberation Sans', Arial, sans-serif";
  return `"${plain}", "${base}", ${kind}`;
}
/** A page colour on which text of this colour can be read. */
export function behind(colour: string): string {
  const n = parseInt(colour.slice(1), 16);
  const light = (0.299 * (n >> 16) + 0.587 * ((n >> 8) & 255) + 0.114 * (n & 255)) / 255;
  return light > 0.72 ? '#2b3330' : '#ffffff';
}
