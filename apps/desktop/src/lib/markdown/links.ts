/** Links and pictures as they are written: read from the source for changing, and written again. */
import { put, type Lines, type Span } from './text';
import type { MdChange } from '@/bindings/MdChange';

export interface Linked {
  picture: boolean;
  /** What it replaces. */
  range: Span;
  words: string;
  address: string;
  title: string;
  /** `width=50%` and the like, without braces. */
  attributes: string;
}
const form =
  /(!?)\[((?:[^\]\\]|\\.|\[(?:[^\]\\]|\\.)*\])*)\]\(\s*(?:<((?:[^>\\]|\\.)*)>|((?:[^\s()\\]|\\.|\([^\s()]*\))*))(?:\s+"((?:[^"\\]|\\.)*)")?\s*\)(?:\{([^}]*)\})?/g;
/** The link or picture written around a place. */
export function linkAt(l: Lines, at: number): Linked | null {
  const [line, column] = l.place(at),
    start = l.start(line),
    text = l.text[line]!;
  if (text.length > 20_000) return null;
  for (const m of text.matchAll(form)) {
    if (m.index > column || m.index + m[0].length < column) continue;
    return {
      picture: m[1] === '!',
      range: { start: start + m.index, end: start + m.index + m[0].length },
      words: m[2]!,
      address: m[3] ?? m[4] ?? '',
      title: m[5] ?? '',
      attributes: m[6] ?? '',
    };
  }
  return null;
}
/** An address so that nothing in it ends the link early. */
export function written(address: string): string {
  const a = address.trim().replace(/[\r\n]/g, '');
  let deep = 0;
  for (const c of a) {
    if (c === '(') deep++;
    else if (c === ')' && --deep < 0) break;
  }
  return !a || /[\s<>]/.test(a) || deep !== 0 ? `<${a.replace(/[<>]/g, (c) => (c === '<' ? '%3C' : '%3E'))}>` : a;
}
/** Words that can stand in square brackets. Brackets that belong together stay as they are. */
export function bracketed(s: string): string {
  let deep = 0,
    fine = true;
  for (let i = 0; i < s.length; i++) {
    if (s[i] === '\\') i++;
    else if (s[i] === '[') deep++;
    else if (s[i] === ']' && --deep < 0) fine = false;
  }
  return (fine && !deep ? s : s.replace(/\\?([[\]])/g, '\\$1')).replace(/[\r\n]+/g, ' ');
}
export function write(x: Omit<Linked, 'range'>): string {
  const title = x.title ? ` "${x.title.replace(/\\?"/g, '\\"').replace(/[\r\n]+/g, ' ')}"` : '';
  return `${x.picture ? '!' : ''}[${bracketed(x.words)}](${written(x.address)}${title})${x.attributes ? `{${x.attributes}}` : ''}`;
}
/** Puts a block of lines where the cursor is: in an empty line, or behind the paragraph with empty lines around it. */
export function block(l: Lines, at: number, text: string, from = 0, to = 0): MdChange {
  const br = l.ends[0] || '\n',
    own = text.replace(/\r\n|\r|\n/g, br);
  let line = l.line(at);
  const empty = (i: number) => i < 0 || i >= l.count || !l.text[i]!.trim();
  // Places in the text are counted with one sign for each line end.
  const longer = (n: number) => n + (text.slice(0, n).split('\n').length - 1) * (br.length - 1);
  if (empty(line)) {
    const head = empty(line - 1) ? '' : br,
      tail = empty(line + 1) ? '' : br,
      start = l.start(line);
    return put(
      start,
      start + l.text[line]!.length,
      head + own + tail,
      start + head.length + longer(from),
      start + head.length + longer(to),
    );
  }
  while (!empty(line + 1)) line++;
  const end = l.start(line) + l.text[line]!.length,
    head = br + br;
  return put(end, end, head + own, end + head.length + longer(from), end + head.length + longer(to));
}
