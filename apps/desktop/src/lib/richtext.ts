/** Text with changes of look, independent of how it is shown. */
import type { TextSpan } from '@/bindings/TextSpan';
import type { TextStyle } from '@/bindings/TextStyle';

export type Look = Omit<TextStyle, 'from' | 'to' | 'like'>;
/** A part of a paragraph: the original span it looks like, and what was changed on top. */
export interface Piece {
  text: string;
  span: number;
  set: Look;
  /** Not in the document yet, so the engine is told what it looks like. */
  typed?: boolean;
}
const keys = [
  'font',
  'size',
  'colour',
  'bold',
  'italic',
  'underline',
  'strike',
  'spacing',
  'words',
  'stretch',
  'script',
] as const;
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
    spacing = 0,
    words = 0,
    stretch = 100,
    script = 'normal',
  } = s ?? {};
  const set = Object.fromEntries(keys.filter((k) => p?.set[k] !== undefined).map((k) => [k, p!.set[k]]));
  return { font, size, colour, bold, italic, underline, strike, spacing, words, stretch, script, ...set };
}
/** Joins neighbours that look the same and drops empty ones. */
export function tidy(list: Piece[]): Piece[] {
  const out: Piece[] = [];
  for (const p of list) {
    const l = out.at(-1);
    if (l && (!p.text || (l.span === p.span && !l.typed === !p.typed && same(l.set, p.set)))) l.text += p.text;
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
export function changes(list: Piece[], spans: TextSpan[]): TextStyle[] {
  let at = 0;
  const out: TextStyle[] = [];
  for (const p of tidy(list)) {
    if (p.text && (p.typed || Object.keys(p.set).length))
      out.push({ from: at, to: at + p.text.length, ...(p.typed ? { like: spans[p.span]?.from ?? 0 } : {}), ...p.set });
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
