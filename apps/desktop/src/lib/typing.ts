/** Places on a laid-out paragraph, and what typing does to its text. Independent of the screen. */
import type { NextPage } from '@/bindings/NextPage';
import type { TextBlock } from '@/bindings/TextBlock';
import type { TextLine } from '@/bindings/TextLine';
import { tidy, type Look, type Piece } from './richtext';

export interface Spot {
  line: number;
  /** Distance along the baseline from the start of the line. */
  u: number;
}
const rad = (deg: number) => (deg * Math.PI) / 180;

/** The line and distance of a position. A break belongs to the line it ends. */
export function spotOf(lines: TextLine[], at: number): Spot {
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i]!,
      last = i === lines.length - 1;
    if (at < l.to || last) {
      const k = Math.max(0, Math.min(at - l.from, l.chars.length));
      return { line: i, u: k < l.chars.length ? l.chars[k]![0] : (l.chars.at(-1)?.[1] ?? 0) };
    }
  }
  return { line: 0, u: 0 };
}
/** Page point to distances along and below the baseline of a line. */
export function along(l: TextLine, angle: number, x: number, y: number): [number, number] {
  const a = rad(angle),
    dx = x - l.x,
    dy = y - l.y;
  return [dx * Math.cos(a) + dy * Math.sin(a), dy * Math.cos(a) - dx * Math.sin(a)];
}
export function onPage(l: TextLine, angle: number, u: number, v = 0): { x: number; y: number } {
  const a = rad(angle);
  return { x: l.x + u * Math.cos(a) - v * Math.sin(a), y: l.y + u * Math.sin(a) + v * Math.cos(a) };
}
/** Last position on a line where the caret still stands at its end. */
export function endOf(lines: TextLine[], i: number, text: string): number {
  const l = lines[i]!;
  return i < lines.length - 1 && l.to > l.from && /\s/.test(text[l.to - 1] ?? '') ? l.to - 1 : l.to;
}
/** The position closest to a distance along a line. */
export function nearest(lines: TextLine[], i: number, u: number, text: string): number {
  const l = lines[i]!,
    end = endOf(lines, i, text);
  let best = l.from,
    far = Infinity;
  for (let k = 0; k <= end - l.from; k++) {
    // Never between the halves of one character.
    if (/[\uDC00-\uDFFF]/.test(text[l.from + k] ?? '')) continue;
    const x = k < l.chars.length ? l.chars[k]![0] : (l.chars.at(-1)?.[1] ?? 0),
      d = Math.abs(x - u);
    if (d < far) {
      far = d;
      best = l.from + k;
    }
  }
  return best;
}
/** The position under a point of the page. */
export function hit(lines: TextLine[], angle: number, x: number, y: number, text: string): number {
  let best = 0,
    far = Infinity;
  lines.forEach((l, i) => {
    const [u, v] = along(l, angle, x, y),
      ends = l.chars.flat(),
      out = Math.max(0, Math.min(...ends) - u, u - Math.max(...ends)),
      // Beside a line still means that line, unless another one stands there, as in columns.
      d = (v < -l.up ? -l.up - v : v > l.down ? v - l.down : 0) + (ends.length ? out / 1000 : 0);
    if (d < far) {
      far = d;
      best = i;
    }
  });
  return lines.length ? nearest(lines, best, along(lines[best]!, angle, x, y)[0], text) : 0;
}
/** Where the caret goes one line up or down, keeping its distance along the line. */
export function vertical(lines: TextLine[], angle: number, at: number, by: number, goal: number | null, text: string) {
  const s = spotOf(lines, at),
    u = goal ?? s.u,
    to = s.line + by;
  if (to < 0) return { at: 0, goal: u };
  if (to >= lines.length) return { at: text.length, goal: u };
  const p = onPage(lines[s.line]!, angle, u);
  return { at: nearest(lines, to, along(lines[to]!, angle, p.x, p.y)[0], text), goal: u };
}
/** Boxes along each line that cover the characters between two positions. */
export function covered(lines: TextLine[], from: number, to: number): { line: number; a: number; b: number }[] {
  const out: { line: number; a: number; b: number }[] = [];
  lines.forEach((l, line) => {
    for (let k = Math.max(from, l.from) - l.from; k < Math.min(to, l.to) - l.from; k++) {
      const [p, q] = l.chars[k] ?? [0, 0],
        a = Math.min(p, q),
        // A break shows as a narrow mark.
        b = Math.max(p, q, a + (p === q && l.chars.length === 1 ? 3 : 0)),
        o = out.at(-1);
      if (o?.line === line && a <= o.b + 0.5 && b >= o.a - 0.5) {
        o.a = Math.min(o.a, a);
        o.b = Math.max(o.b, b);
      } else out.push({ line, a, b });
    }
  });
  return out;
}
export function wordAround(text: string, at: number): [number, number] {
  const kind = (c: string | undefined) => (c === undefined ? 0 : /[\p{L}\p{N}\p{M}_’']/u.test(c) ? 1 : /\s/.test(c) ? 2 : 3);
  const k = kind(text[at]) || kind(text[at - 1]);
  let a = at,
    b = at;
  while (a > 0 && kind(text[a - 1]) === k) a--;
  while (b < text.length && kind(text[b]) === k) b++;
  return [a, b];
}
/** What changed between two texts when the caret stands at `caret` afterwards. */
export function difference(old: string, now: string, caret: number): { from: number; to: number; text: string } {
  const tail = now.length - caret;
  let s = 0;
  while (s < Math.min(tail, old.length) && old[old.length - 1 - s] === now[now.length - 1 - s]) s++;
  let p = 0;
  while (p < Math.min(old.length, now.length) - s && old[p] === now[p]) p++;
  return { from: p, to: old.length - s, text: now.slice(p, now.length - s) };
}
export function slice(list: Piece[], from: number, to: number): Piece[] {
  const out: Piece[] = [];
  let at = 0;
  for (const p of list) {
    const a = Math.max(0, from - at),
      b = Math.min(p.text.length, to - at);
    if (b > a) out.push({ ...p, text: p.text.slice(a, b) });
    at += p.text.length;
  }
  return out;
}
/** Puts new pieces in the place of a part of the text. */
export function splice(list: Piece[], from: number, to: number, add: Piece[]): Piece[] {
  return tidy([...slice(list, 0, from), ...add, ...slice(list, to, Infinity)].filter((p) => p.text));
}
/** New text takes the look of what it replaces, else of the character before it. */
export function typedPiece(list: Piece[], from: number, to: number, text: string, extra?: Look | null): Piece {
  const p = slice(list, from, Math.max(to, from + 1))[0],
    before = slice(list, from - 1, from)[0],
    like = (to > from ? p : (before ?? p)) ?? list[0];
  return { text, span: like?.span ?? 0, set: { ...like?.set, ...extra }, typed: true };
}
/** Looks found in text copied from another program. */
export function fromHtml(html: string): { text: string; set: Look }[] {
  const doc = new DOMParser().parseFromString(html, 'text/html'),
    out: { text: string; set: Look }[] = [];
  const hex = (c: string): string | undefined => {
    const m = /^rgba?\((\d+)[, ]+(\d+)[, ]+(\d+)/.exec(c.trim());
    if (m) return `#${[1, 2, 3].map((i) => Number(m[i]).toString(16).padStart(2, '0')).join('')}`;
    return /^#[0-9a-f]{6}$/i.test(c.trim()) ? c.trim().toLowerCase() : undefined;
  };
  const walk = (n: Node, set: Look) => {
    if (n.nodeType === Node.TEXT_NODE) {
      const t = (n.textContent ?? '').replace(/[\n\r\t ]+/g, ' ');
      if (t) out.push({ text: t, set });
      return;
    }
    if (!(n instanceof Element) || /^(SCRIPT|STYLE|HEAD|TITLE)$/.test(n.tagName)) return;
    if (n.tagName === 'BR') {
      out.push({ text: '\n', set });
      return;
    }
    const s: Look = { ...set },
      css = (n as HTMLElement).style,
      tag = n.tagName;
    if (/^(B|STRONG|H[1-6])$/.test(tag) || Number(css?.fontWeight) >= 600 || css?.fontWeight === 'bold') s.bold = true;
    if (/^(I|EM)$/.test(tag) || css?.fontStyle === 'italic') s.italic = true;
    if (/^U$/.test(tag) || css?.textDecoration.includes('underline')) s.underline = true;
    if (/^(S|STRIKE|DEL)$/.test(tag) || css?.textDecoration.includes('line-through')) s.strike = true;
    const c = css?.color && hex(css.color);
    if (c) s.colour = c;
    const block = /^(P|DIV|LI|H[1-6]|TR)$/.test(tag);
    if (block && out.length && !out.at(-1)!.text.endsWith('\n')) out.push({ text: '\n', set });
    n.childNodes.forEach((x) => walk(x, s));
  };
  walk(doc.body, {});
  while (out.length && !out.at(-1)!.text.trim()) out.pop();
  while (out.length && !out[0]!.text.trim()) out.shift();
  return out;
}

/** Places on the next page for the end of a paragraph, the likeliest first. */
export function places(from: TextBlock, there: TextBlock[]): { label: string; to: NextPage }[] {
  if (!there.length) return [{ label: 'At the top', to: { block: null, old: '', join: false } }];
  const look = (b: TextBlock) => {
      const s = b.spans[0];
      return s ? [s.font, s.size.toFixed(1), s.colour, s.bold, s.italic].join() : '';
    },
    mine = from.spans.at(-1),
    alike = (b: TextBlock) => !!mine && look(b) === look({ ...from, spans: [mine] }),
    begin = (b: TextBlock) => `“${b.text.slice(0, 24).trim()}${b.text.length > 24 ? '…' : ''}”`;
  const able = there.filter((b) => !b.blocked && Math.abs(b.angle) < 0.5).sort((a, b) => a.area.y - b.area.y);
  // Running heads look different from the text, and nothing goes between a heading and its text.
  const first = able.findIndex((b) => alike(b) || (!!mine && (b.spans[0]?.size ?? 0) > 1.1 * mine.size));
  const order = first < 0 ? able : [...able.slice(first), ...able.slice(0, first)];
  return order.slice(0, 8).flatMap((b) => {
    const to = { block: b.index, old: b.text },
      above = { label: `Above ${begin(b)}`, to: { ...to, join: false } },
      into = { label: `Joined with ${begin(b)}`, to: { ...to, join: true } };
    if (!alike(b)) return [above];
    // A paragraph that begins in the middle of a sentence is the rest of this one.
    return /^\p{Ll}/u.test(b.text) ? [into, above] : [above, into];
  });
}
