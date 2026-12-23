/**
 * Shows parts of a document as elements. Everything is made by name from the tree. Written HTML arrives cleaned by
 * the engine and is still copied element by element, so nothing else can reach the page.
 */
import type { MdAsset } from '@/bindings/MdAsset';
import type { MdBlock } from '@/bindings/MdBlock';
import type { MdInline } from '@/bindings/MdInline';
import type { MdPiece } from '@/bindings/MdPiece';

export interface Shows {
  /** Puts a picture, or a word about why there is none, into a box. */
  picture: (box: HTMLElement, asset: MdAsset, alt: string) => void;
  formula: (box: HTMLElement, tex: string, display: boolean) => void;
  /** Puts a drawing before its source, which stays hidden while there is something to see. */
  drawing: (box: HTMLElement, fence: Fenced) => void;
  /** Fills in a list of contents. */
  contents: (box: HTMLElement) => void;
  note: (label: string) => string;
}
/** A fence that may become a drawing. */
export interface Fenced {
  part: MdPiece['part'];
  /** Where the part begins, which moves when something is written before it. */
  at: number;
  /** How many fences stand before it in the same part. */
  nth: number;
  block: MdBlock;
  language: string;
  info: string;
  source: string;
}
/** Where words and elements stand in the source, counted from the start of their part. */
export const places = new WeakMap<Node, [number, number]>();

function el<K extends keyof HTMLElementTagNameMap>(tag: K, name = '', ...kids: (Node | string)[]): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (name) e.className = name;
  e.append(...kids);
  return e;
}
const direct = 'b strong i em u s del ins mark sub sup small big kbd samp code q cite var dfn abbr span'.split(' ');
const allowed = new Set(
  (
    direct.join(' ') +
    ' a article aside blockquote br caption center col colgroup dd details div dl dt figcaption figure footer h1 h2 h3 h4 h5 h6 header hr li main nav ol p pre section strike summary table tbody td tfoot th thead tr ul address font tt'
  ).split(' '),
);
/** Elements that go with everything inside of them, as in every export. */
const gone = 'script style iframe object embed applet noscript template form svg canvas video audio math'.split(' ');
/** Parts of one paragraph, and of everything drawn at once, that a page still lays out without stopping. */
const INLINES = 6000,
  TOGETHER = 40_000;
/** Letters of one block. Fonts look at the neighbours of every letter, which takes minutes in a row without end. */
const LONG = 8000;
const crowded = () => el('span', 'crowded', 'Shown without its formatting, because it has too many parts.');
const styles = [
  'color',
  'background-color',
  'text-align',
  'font-weight',
  'font-style',
  'font-size',
  'text-decoration',
  'vertical-align',
  'width',
  'max-width',
  'margin-left',
  'margin-right',
  'white-space',
  'border-collapse',
];
/** Copies cleaned HTML with known elements only. A picture becomes a box that is filled like any other. */
export function copied(html: string, picture: Shows['picture']): DocumentFragment {
  // A document of its own runs nothing and loads nothing.
  const source = new DOMParser().parseFromString(html, 'text/html').body;
  source.querySelectorAll(gone.join()).forEach((e) => e.remove());
  const out = document.createDocumentFragment();
  let left = 20_000,
    whole = true;
  const walk = (from: Node, to: Node, deep: number) => {
    for (const n of from.childNodes) {
      if (left-- <= 0 || deep > 60) return void (whole = false);
      if (n.nodeType === Node.TEXT_NODE) to.appendChild(document.createTextNode(n.textContent ?? ''));
      if (n.nodeType !== Node.ELEMENT_NODE) continue;
      const e = n as HTMLElement,
        name = e.localName;
      if (name === 'img') {
        const box = el('span', 'picture'),
          address = e.getAttribute('src') ?? '';
        const width = e.getAttribute('width');
        if (width && /^\d{1,4}%?$/.test(width)) box.dataset.width = width;
        to.appendChild(box);
        const place = /^data:/i.test(address)
          ? 'embedded'
          : /^(https?:)?\/\//i.test(address)
            ? 'remote'
            : /^(\/|[a-z]:|file:)/i.test(address)
              ? 'absolute'
              : 'local';
        const alt = e.getAttribute('alt') ?? '';
        picture(box, { kind: 'picture', place, address, name: alt, range: { start: 0, end: 0 } }, alt);
        continue;
      }
      const to2 = e.getAttribute('href') ?? '',
        known = allowed.has(name),
        own = known ? document.createElement(name === 'a' && !leads(to2) ? 'span' : name) : to;
      if (known) {
        const o = own as HTMLElement;
        for (const a of ['colspan', 'rowspan', 'align', 'valign', 'title', 'lang', 'dir', 'start', 'open']) {
          const v = e.getAttribute(a);
          if (v !== null && v.length < 500) o.setAttribute(a, v);
        }
        for (const s of styles) if (e.style.getPropertyValue(s)) o.style.setProperty(s, e.style.getPropertyValue(s));
        if (o.localName === 'a') link(o as HTMLAnchorElement, to2);
        const id = e.getAttribute('id') ?? e.getAttribute('name');
        if (id) o.dataset.anchor = id;
        to.appendChild(o);
      }
      walk(e, own, deep + 1);
    }
  };
  walk(source, out, 0);
  if (!whole) out.replaceChildren(crowded(), source.textContent ?? '');
  return out;
}
/** Whether a click can do something: a file beside, a place in the document, or an address to copy. */
function leads(to: string): boolean {
  // Browsers read over room and control signs in an address.
  // eslint-disable-next-line no-control-regex
  const scheme = /^([a-z][a-z0-9+.-]+):/i.exec(to.replace(/[\u0000-\u0020]/g, ''))?.[1];
  return !!to && (!scheme || /^(https?|mailto)$/i.test(scheme));
}
/** A link never leads anywhere by itself; the view decides what a click does. */
function link(a: HTMLAnchorElement, to: string): void {
  a.dataset.to = to;
  a.setAttribute('role', 'link');
  a.tabIndex = 0;
  a.title = to;
}
const alerts: Record<string, string> = {
  warning: 'warn',
  caution: 'bad',
  danger: 'bad',
  error: 'bad',
  tip: 'good',
  success: 'good',
  important: 'high',
};
const hues = ['', 'note', 'word', 'text', 'number'];

class Builder {
  readonly base: number;
  private left = TOGETHER;
  constructor(
    readonly p: MdPiece,
    readonly s: Shows,
  ) {
    this.base = p.part[3];
  }
  mark<T extends Node>(n: T, r: { start: number; end: number }): T {
    places.set(n, [r.start - this.base, r.end - this.base]);
    return n;
  }
  inlines(list: MdInline[], to: Node): void {
    const open: [number, Node][] = [];
    /** Elements begun by written HTML, which has no tree of its own inside of a line. */
    let tags: [string, Node][] = [];
    let at = to;
    for (let i = 0; i < list.length; i++) {
      while (open.length && i >= open.at(-1)![0]) {
        at = open.pop()![1];
        tags = [];
      }
      const n = list[i]!,
        k = n.kind;
      const add = (e: Node) => {
        at.appendChild(this.mark(e, n.range));
        return e;
      };
      const into = (e: HTMLElement) => {
        add(e);
        open.push([n.next, at]);
        at = e;
      };
      switch (k.type) {
        case 'text':
          add(document.createTextNode(n.text));
          break;
        case 'code':
          add(el('code', '', n.text));
          break;
        case 'emphasis':
          into(el('em'));
          break;
        case 'strong':
          into(el('strong'));
          break;
        case 'strike':
          into(el('del'));
          break;
        case 'highlight':
          into(el('mark'));
          break;
        case 'raised':
          into(el('sup'));
          break;
        case 'lowered':
          into(el('sub'));
          break;
        case 'link': {
          if (!leads(k.to)) {
            into(el('span'));
            break;
          }
          const a = el('a');
          link(a, k.to);
          if (k.title) a.title = `${k.title} (${k.to})`;
          into(a);
          break;
        }
        case 'image': {
          const box = el('span', 'picture'),
            asset = this.p.assets[k.asset];
          add(box);
          let alt = '';
          for (let j = i + 1; j < n.next; j++) alt += list[j]!.text;
          if (asset) this.s.picture(box, asset, alt);
          i = n.next - 1;
          break;
        }
        case 'maths': {
          const box = el('span', k.display ? 'formula display' : 'formula');
          add(box);
          this.s.formula(box, n.text, k.display);
          break;
        }
        case 'soft-break':
          add(document.createTextNode(' '));
          break;
        case 'hard-break':
          add(el('br'));
          break;
        case 'html': {
          const m = /^<(\/?)([a-z][a-z0-9]*)([^>]*)>$/i.exec(n.text),
            name = m?.[2]!.toLowerCase() ?? '';
          if (m && !m[1] && gone.includes(name)) {
            // Words between the two signs of such an element are no words of the text.
            const last = open.at(-1)?.[0] ?? list.length;
            let deep = /\/>$/.test(n.text) || name === 'embed' ? 0 : 1;
            while (deep && i + 1 < last) {
              const t = list[++i]!,
                sign = t.kind.type === 'html' ? /^<(\/?)([a-z][a-z0-9]*)/i.exec(t.text) : null;
              if (sign?.[2]!.toLowerCase() === name) deep += sign[1] ? -1 : 1;
            }
          } else if (name === 'br') add(el('br'));
          else if (name === 'img') at.appendChild(copied(n.text, this.s.picture));
          else if (m && !m[1] && direct.includes(name)) {
            const e = document.createElement(name);
            add(e);
            tags.push([name, at]);
            at = e;
          } else if (m?.[1]) {
            const j = tags.findLastIndex((t) => t[0] === name);
            if (j >= 0) {
              at = tags[j]![1];
              tags = tags.slice(0, j);
            }
          }
          break;
        }
        case 'note': {
          const a = el('a', 'note-sign', String(k.number));
          link(a, `#fn-${k.label}`);
          a.title = this.s.note(k.label);
          a.setAttribute('aria-label', `Note ${k.number}`);
          add(el('sup', '', a));
          break;
        }
        case 'citation':
          add(el('span', 'cite', n.text));
          break;
        case 'reference': {
          const a = el('a', '', this.p.names.find((x) => x[0] === k.to)?.[1] ?? n.text);
          link(a, `#${k.to}`);
          add(a);
          break;
        }
      }
    }
  }
  code(i: number): HTMLElement {
    const b = this.p.blocks[i]!,
      out = el('code'),
      text = b.inlines.map((n) => n.text).join(''),
      own = this.p.hues.find((h) => h[0] === i)?.[1];
    let at = 0;
    const put = (n: number, hue: number) => {
      const t = text.slice(at, at + n);
      out.append(hues[hue] ? el('span', `c-${hues[hue]}`, t) : t);
      at += n;
    };
    // Colours are only a help. Without them the longest code is shown at once.
    if (own && own.length <= TOGETHER) for (const [hue, n] of own) put(n, hue);
    if (at < text.length) put(text.length - at, 0);
    return out;
  }
  children(i: number, to: HTMLElement): HTMLElement {
    const b = this.p.blocks[i]!;
    const n = b.inlines.length;
    if (b.range.end - b.range.start > LONG && n) to.classList.add('lengthy');
    this.left -= n;
    if (n > INLINES || (n && this.left < 0)) {
      const words = b.inlines.map((x) => (x.kind.type === 'html' ? '' : /break$/.test(x.kind.type) ? ' ' : x.text)).join('');
      to.append(crowded(), this.mark(document.createTextNode(words), b.content));
    } else if (n) this.inlines(b.inlines, to);
    for (let k = i + 1; k < b.next; k = Math.max(k + 1, this.p.blocks[k]!.next)) {
      const e = this.block(k);
      if (e) to.append(e);
    }
    return to;
  }
  block(i: number): HTMLElement | null {
    const e = this.make(i);
    if (!e) return null;
    const b = this.p.blocks[i]!;
    if (b.attributes.id) e.dataset.anchor = b.attributes.id;
    return this.mark(e, b.range);
  }
  /** Text of a block is put in without a paragraph where the list is written without empty lines. */
  private tight(i: number): boolean {
    const item = this.p.blocks[this.p.blocks[i]!.parent ?? -1],
      list = this.p.blocks[item?.parent ?? -1];
    return item?.kind.type === 'item' && list?.kind.type === 'list' && list.kind.tight;
  }
  private make(i: number): HTMLElement | null {
    const b = this.p.blocks[i]!,
      k = b.kind;
    switch (k.type) {
      case 'heading': {
        const h = this.children(i, document.createElement(`h${Math.min(6, Math.max(1, k.level))}`));
        h.dataset.anchor = k.anchor;
        return h;
      }
      case 'paragraph':
        return this.children(i, el('p', this.tight(i) ? 'tight' : ''));
      case 'quote':
        return this.children(i, el('blockquote'));
      case 'alert': {
        const title = k.title || k.name.charAt(0).toUpperCase() + k.name.slice(1);
        const box = el('div', `alert ${alerts[k.name] ?? ''}`);
        box.setAttribute('role', 'note');
        if (k.folded !== null) {
          const own = el('details', box.className, el('summary', '', title));
          own.open = !k.folded;
          return this.children(i, own);
        }
        box.append(el('p', 'title', title));
        return this.children(i, box);
      }
      case 'list': {
        const l = this.children(i, k.ordered ? el('ol') : el('ul'));
        if (k.ordered) l.setAttribute('start', String(k.start + (i === 0 ? this.p.part[1] : 0)));
        return l;
      }
      case 'item': {
        const e = el('li', k.task === null ? '' : 'task');
        if (k.task !== null) {
          const t = el('input');
          t.type = 'checkbox';
          t.checked = k.task;
          t.disabled = true;
          t.setAttribute('aria-label', k.task ? 'Done' : 'To do');
          e.append(t);
        }
        return this.children(i, e);
      }
      case 'code':
      case 'extension': {
        const text = b.inlines.map((n) => n.text).join('');
        if (k.type === 'extension' && k.family === 'maths') {
          const own = el('div', 'formula display');
          this.s.formula(own, text, true);
          return own;
        }
        const box = el('figure', k.type === 'extension' ? 'code source' : 'code'),
          name = k.type === 'code' ? (k.title ?? k.language) : k.language;
        if (name) box.append(el('figcaption', '', k.type === 'extension' ? `${name}, shown as its source` : name));
        const pre = el('pre', k.type === 'code' && k.numbered ? 'numbered' : '', this.code(i));
        pre.tabIndex = 0;
        box.append(pre);
        if (k.type === 'code') return box;
        const own = el('div', 'drawn', box),
          nth = this.p.blocks.slice(0, i).filter((x) => x.kind.type === 'extension').length;
        this.s.drawing(own, {
          part: this.p.part,
          at: this.p.part[3],
          nth,
          block: b,
          language: k.language,
          info: k.info,
          source: text,
        });
        return own;
      }
      case 'maths': {
        const box = el('div', 'formula display');
        this.s.formula(box, b.inlines.map((n) => n.text).join(''), true);
        if (k.number === null) return box;
        const own = el('div', 'numbered-formula', box, el('span', '', `(${k.number})`));
        if (k.anchor) own.dataset.anchor = k.anchor;
        return own;
      }
      case 'table': {
        const t = el('table', this.p.part[2] ? 'long' : '');
        let body: HTMLElement | null = null;
        for (let r = i + 1; r < b.next; r = Math.max(r + 1, this.p.blocks[r]!.next)) {
          const row = this.p.blocks[r]!,
            head = row.kind.type === 'row' && row.kind.header,
            tr = this.mark(el('tr'), row.range);
          for (let c = r + 1; c < row.next; c = Math.max(c + 1, this.p.blocks[c]!.next)) {
            const cell = this.children(c, el(head ? 'th' : 'td')),
              q = this.p.blocks[c]!.kind,
              side = q.type === 'cell' ? k.columns[q.column] : 'none';
            if (side && side !== 'none') cell.classList.add(`to-${side}`);
            if (head) (cell as HTMLTableCellElement).scope = 'col';
            tr.append(this.mark(cell, this.p.blocks[c]!.range));
          }
          if (head) t.append(el('thead', '', tr));
          else {
            if (!body) t.append((body = el('tbody')));
            body.append(tr);
          }
        }
        const wide = el('div', 'wide', t);
        wide.tabIndex = 0;
        wide.setAttribute('role', 'group');
        wide.setAttribute('aria-label', 'Table');
        return wide;
      }
      case 'rule':
        return el('hr');
      case 'html': {
        const box = el('div', 'written');
        if (b.range.end - b.range.start > LONG) box.classList.add('lengthy');
        box.append(copied(this.p.html.find((h) => h[0] === i)?.[1] ?? '', this.s.picture));
        return box.childNodes.length ? box : null;
      }
      case 'front-matter': {
        const box = el('details', 'meta', el('summary', '', 'Properties'));
        box.append(el('pre', '', b.inlines.map((n) => n.text).join('')));
        return box;
      }
      case 'definitions':
        return this.children(i, el('dl'));
      case 'term':
        return this.children(i, el('dt'));
      case 'description':
        return this.children(i, el('dd'));
      case 'footnote': {
        const box = el('div', 'footnote', el('span', 'number', `${k.number}`));
        box.dataset.anchor = `fn-${k.label}`;
        return this.children(i, box);
      }
      case 'figure': {
        const box = el('figure', 'shown');
        this.children(i, box);
        const p = b.inlines[0];
        const words =
          p?.kind.type === 'image'
            ? p.kind.title ||
              b.inlines
                .slice(1, p.next)
                .map((n) => n.text)
                .join('')
            : '';
        const percent = /^\d{1,3}(\.\d+)?%$/.exec(b.attributes.pairs.find((x) => x[0] === 'width')?.[1] ?? '');
        if (percent) box.querySelector<HTMLElement>('.picture')?.style.setProperty('width', percent[0]);
        const side = b.attributes.pairs.find((x) => x[0] === 'align')?.[1] ?? '';
        if (/^(left|center|right)$/.test(side)) box.style.textAlign = side;
        if (words || k.number !== null)
          box.append(el('figcaption', '', k.number === null ? words : `Figure ${k.number}: ${words}`));
        return box;
      }
      case 'caption': {
        const c = el('p', 'caption', k.number === null ? '' : `Table ${k.number}: `);
        return this.children(i, c);
      }
      case 'contents': {
        const box = el('nav', 'contents');
        box.setAttribute('aria-label', 'Contents');
        this.s.contents(box);
        return box;
      }
      case 'page-break':
        return el('div', 'break', 'Page break');
      case 'sources':
        return el('p', 'hint', 'The list of sources appears here in the print preview.');
      default:
        return null;
    }
  }
}
export function build(p: MdPiece, s: Shows): HTMLElement {
  const box = el('div', 'part'),
    first = p.blocks[0] && new Builder(p, s).block(0);
  if (first) box.append(first);
  return box;
}
