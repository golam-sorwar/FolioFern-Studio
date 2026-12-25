/** Shows the HTML of an email as text and notes what the rules ask about, as Apache SpamAssassin does. */
import { toBytes } from './message';

const names = (text: string): Set<string> => new Set(text.split(' '));
const ELEMENTS = names(
  'a abbr acronym address area b base bdo big blockquote body br button caption cite code col colgroup dd del dfn div dl dt em fieldset form h1 h2 h3 h4 h5 h6 head hr html i img input ins kbd label legend li link map meta noscript object ol optgroup option p param pre q samp script select small span strong style sub sup table tbody td textarea tfoot th thead title tr tt ul var applet basefont center dir font frame frameset iframe isindex menu noframes s strike u nobr x-sigsep x-tab',
);
const TRICKS = names('bgsound embed listing plaintext xmp');
const STYLED = names('body font table tr th td big small marquee span p div a strong em b i sup sub');
const ATTRIBUTES: Record<string, Set<string>> = {
  body: names('text bgcolor link alink vlink background'),
  font: names('color face size'),
  marquee: names('bgcolor background'),
  table: names('bgcolor style'),
  td: names('bgcolor style'),
  tr: names('bgcolor style'),
};
const STYLE_ONLY = names('style');
const LITERAL: Record<string, boolean> = {
  script: true,
  style: true,
  xmp: true,
  iframe: true,
  plaintext: true,
  title: false,
  textarea: false,
};
const FONT_SIZES = [0, 10, 13, 16, 18, 24, 32, 48];
const SIZE_WORDS: Record<string, number> = {
  'xx-small': 9,
  'x-small': 10,
  small: 13,
  medium: 16,
  large: 18,
  'x-large': 24,
  'xx-large': 32,
};

const LATIN =
  'nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml'.split(
    ' ',
  );
const MORE =
  'OElig 338 oelig 339 Scaron 352 scaron 353 Yuml 376 fnof 402 circ 710 tilde 732 ensp 8194 emsp 8195 thinsp 8201 zwnj 8204 zwj 8205 lrm 8206 rlm 8207 ndash 8211 mdash 8212 lsquo 8216 rsquo 8217 sbquo 8218 ldquo 8220 rdquo 8221 bdquo 8222 dagger 8224 Dagger 8225 bull 8226 hellip 8230 permil 8240 prime 8242 Prime 8243 lsaquo 8249 rsaquo 8250 oline 8254 frasl 8260 euro 8364 image 8465 weierp 8472 real 8476 trade 8482 alefsym 8501 larr 8592 uarr 8593 rarr 8594 darr 8595 harr 8596 crarr 8629 minus 8722 infin 8734 ne 8800 le 8804 ge 8805 spades 9824 clubs 9827 hearts 9829 diams 9830 Alpha 913 Beta 914 Gamma 915 Delta 916 Omega 937 alpha 945 beta 946 gamma 947 delta 948 epsilon 949 lambda 955 mu 956 pi 960 sigma 963 omega 969'.split(
    ' ',
  );
const ENTITIES = new Map<string, number>([
  ['amp', 38],
  ['lt', 60],
  ['gt', 62],
  ['quot', 34],
  ['apos', 39],
  ...LATIN.map((n, i) => [n, 160 + i] as [string, number]),
  ...Array.from({ length: MORE.length / 2 }, (_, i) => [MORE[i * 2]!, Number(MORE[i * 2 + 1])] as [string, number]),
]);

export function entities(text: string): string {
  if (!text.includes('&')) return text;
  return text.replace(
    /&(?:#x([\da-f]{1,6})|#(\d{1,7})|([a-z][a-z\d]{1,8}));?/gi,
    (all, hex?: string, number?: string, name?: string) => {
      const code = hex ? parseInt(hex, 16) : number ? Number(number) : ENTITIES.get(name!);
      if (code === undefined || code > 0x10ffff || (code >= 0xd800 && code < 0xe000)) return all;
      return code < 128 ? String.fromCharCode(code) : toBytes(String.fromCodePoint(code));
    },
  );
}

type Colour = [number, number, number, number];
const NAMED_COLOURS: Record<string, number> = {
  black: 0x000000, silver: 0xc0c0c0, gray: 0x808080, grey: 0x808080, white: 0xffffff, maroon: 0x800000, red: 0xff0000, purple: 0x800080,
  fuchsia: 0xff00ff, magenta: 0xff00ff, green: 0x008000, lime: 0x00ff00, olive: 0x808000, yellow: 0xffff00, navy: 0x000080, blue: 0x0000ff,
  teal: 0x008080, aqua: 0x00ffff, cyan: 0x00ffff, orange: 0xffa500, pink: 0xffc0cb, brown: 0xa52a2a, gold: 0xffd700, tomato: 0xff6347,
  crimson: 0xdc143c, indigo: 0x4b0082, violet: 0xee82ee, salmon: 0xfa8072, coral: 0xff7f50, khaki: 0xf0e68c, beige: 0xf5f5dc, ivory: 0xfffff0,
  lavender: 0xe6e6fa, snow: 0xfffafa, linen: 0xfaf0e6, azure: 0xf0ffff, whitesmoke: 0xf5f5f5, gainsboro: 0xdcdcdc, lightgray: 0xd3d3d3,
  lightgrey: 0xd3d3d3, darkgray: 0xa9a9a9, darkgrey: 0xa9a9a9, dimgray: 0x696969, dimgrey: 0x696969, slategray: 0x708090, darkblue: 0x00008b,
  darkred: 0x8b0000, darkgreen: 0x006400, royalblue: 0x4169e1, steelblue: 0x4682b4, skyblue: 0x87ceeb, lightblue: 0xadd8e6, aliceblue: 0xf0f8ff,
  dodgerblue: 0x1e90ff, midnightblue: 0x191970, turquoise: 0x40e0d0, seagreen: 0x2e8b57, forestgreen: 0x228b22, lightgreen: 0x90ee90,
  lightyellow: 0xffffe0, darkorange: 0xff8c00, chocolate: 0xd2691e, tan: 0xd2b48c, wheat: 0xf5deb3, plum: 0xdda0dd, orchid: 0xda70d6,
  hotpink: 0xff69b4, deeppink: 0xff1493, firebrick: 0xb22222, ghostwhite: 0xf8f8ff, mintcream: 0xf5fffa, honeydew: 0xf0fff0, seashell: 0xfff5ee,
}; // prettier-ignore

/** A colour as numbers, or null when it cannot be read. */
export function colour(value: string): Colour | null {
  const text = value.trim().toLowerCase();
  if (text === 'transparent') return [0, 0, 0, 0];
  const whole = (n: number): Colour => [n >> 16, (n >> 8) & 255, n & 255, 1];
  if (Object.hasOwn(NAMED_COLOURS, text)) return whole(NAMED_COLOURS[text]!);
  const hex = /^#([\da-f]{3}|[\da-f]{6})$/.exec(text)?.[1];
  if (hex) return whole(parseInt(hex.length === 3 ? hex.replace(/./g, '$&$&') : hex, 16));
  const call = /^(rgb|hsl)a?\s*\((.*)\)$/.exec(text);
  if (!call) return null;
  const parts = call[2]!.split(/[ ,/]+/).filter(Boolean);
  if (parts.length === 3) parts.push('1');
  if (parts.length !== 4) return null;
  const alpha = parts[3]!.endsWith('%') ? parseFloat(parts[3]!) / 100 : Number(parts[3]);
  const n = parts.slice(0, 3).map(parseFloat);
  if (n.some(Number.isNaN) || Number.isNaN(alpha)) return null;
  if (call[1] === 'rgb')
    return [...n.map((v, i) => (parts[i]!.endsWith('%') ? Math.round((v * 255) / 100) : v)), alpha] as unknown as Colour;
  const [h, s, l] = [((n[0]! % 360) + 360) % 360, Math.min(1, Math.max(0, n[1]! / 100)), Math.min(1, Math.max(0, n[2]! / 100))];
  const f = (k: number): number => {
    const at = (k + h / 30) % 12;
    return Math.round(255 * (l - s * Math.min(l, 1 - l) * Math.max(-1, Math.min(at - 3, 9 - at, 1))));
  };
  return [f(0), f(8), f(4), alpha];
}

const over = (top: Colour, under: Colour): Colour =>
  top[3] === 1
    ? top
    : ([0, 1, 2].map((i) => Math.round(top[i]! * top[3] + under[i]! * (1 - top[3]))).concat(1) as unknown as Colour);

const distance = (a: Colour, b: Colour): number =>
  Math.hypot(0.2126 * (a[0] - b[0]), 0.7152 * (a[1] - b[1]), 0.0722 * (a[2] - b[2]));

interface Style {
  tag: string;
  front: Colour;
  back: Colour;
  size: number;
  display?: string;
  visibility?: string;
}

export interface Link {
  types: Set<string>;
  text: string[];
}

export interface Rendered {
  text: string;
  inside: Record<string, number>;
  links: Map<string, Link>;
  anchor: string[];
  comment: string[];
  title: string[];
  /** Numbers and marks by the names that the rules use. */
  facts: Record<string, number | undefined>;
}

function resolve(base: string, uri: string): string {
  const parts = (u: string): (string | undefined)[] =>
    /^(?:([^:/?#]+):)?(?:\/\/([^/?#]*))?([^?#]*)(?:\?([^#]*))?(?:#(.*))?/s.exec(u)!.slice(1);
  const dots = (path: string): string => {
    let input = path.replace(/^\.\.?\//, '/');
    let output = '';
    while (input) {
      if (/^\/\.(?:$|\/)/.test(input)) input = input.replace(/^\/\.(?:$|\/)/, '/');
      else if (/^\/\.\.(?:$|\/)/.test(input)) {
        input = input.replace(/^\/\.\.(?:$|\/)/, '/');
        output = output.replace(/\/?[^/]*$/, '');
      } else {
        const m = /^\/?[^/]*/.exec(input)![0];
        if (!m) break;
        output += m;
        input = input.slice(m.length);
      }
      if (input === '/' && /^\/\.{1,2}$/.test(path)) break;
    }
    return output;
  };
  const r = parts(uri);
  const b = parts(base);
  let [scheme, host, path, query] = r;
  if (scheme !== undefined && scheme === b[0]) scheme = undefined;
  if (scheme !== undefined) path = dots(path!);
  else {
    if (host !== undefined) path = dots(path!);
    else {
      if (path === '') {
        path = b[2] ?? '';
        query ??= b[3];
      } else if (path!.startsWith('/')) path = dots(path!);
      else if (b[1] !== undefined && !b[2]) path = dots(`/${path}`);
      else path = dots((b[2]!.includes('/') ? b[2]!.replace(/[^/]*$/, '') : '') + path);
      host = b[1];
    }
    scheme = b[0];
  }
  const start = scheme
    ? `${scheme}:`
    : host !== undefined && /^www\d*\./i.test(host)
      ? 'http:'
      : host !== undefined && /^ftp\d*\./i.test(host)
        ? 'ftp:'
        : '';
  return `${start}${host === undefined ? '' : `//${host}`}${path}${query === undefined ? '' : `?${query}`}${r[4] === undefined ? '' : `#${r[4]}`}`;
}

/** The end of a tag, past any `>` inside quotes, or -1. */
function readTag(html: string, from: number): [string, Record<string, string>, number] | null {
  const name = /[^\s>]*/y;
  name.lastIndex = from;
  const tag = name.exec(html)![0];
  let at = from + tag.length;
  const found: Record<string, string> = Object.create(null) as Record<string, string>;
  const attribute = /\s*(?:(>)|([^\s>=][^\s>=]*|=[^\s>=]*)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>"'][^\s>]*|["'][^]*)?))?)/y;
  for (;;) {
    attribute.lastIndex = at;
    const m = attribute.exec(html);
    if (!m) return null;
    at += m[0].length;
    if (m[1]) return [tag.toLowerCase(), found, at];
    const value = m[3] ?? m[4] ?? m[5];
    if (m[5] && /^["']/.test(m[5])) return null;
    found[m[2]!.toLowerCase()] = value === undefined ? m[2]!.toLowerCase() : entities(value);
  }
}

export function render(source: string): Rendered {
  const count = (s: string): number => s.replace(/[\x80-\xbf]/g, '').length;
  const html = source
    .replaceAll('&nbsp;', ' ')
    .replace(/<(\w+)\s*\/>/g, '<$1>')
    .replace(/\xe2\x80[\x9c\x9d]/g, '"');

  const out: string[] = [];
  const blank: boolean[] = [];
  const hidden: boolean[] = [];
  const inside: Record<string, number> = Object.create(null) as Record<string, number>;
  const links = new Map<string, Link>();
  const anchor: string[] = [];
  const comment: string[] = [];
  const title: string[] = [];
  const facts: Rendered['facts'] = { html: 1 };
  const styles: Style[] = [{ tag: 'default', front: [0, 0, 0, 1], back: [255, 255, 255, 1], size: 16 }];
  const top = (): Style => styles[styles.length - 1] ?? { tag: '', front: [0, 0, 0, 1], back: [255, 255, 255, 1], size: 16 };
  const seen = { tags: 0, elements: 0, tagKinds: 0, elementKinds: 0, extra: 0, obfuscation: 0, area: 0, max: 16, min: 16 };
  const backhair = new Set<string>();
  let base = '';
  let lastAnchor = '';

  const link = (uri: string): Link => {
    let found = links.get(uri);
    if (!found) links.set(uri, (found = { types: new Set(), text: [] }));
    return found;
  };
  const push = (type: string, value: string): void => {
    const uri = value.replace(/^[\s\xa0]+|[\s\xa0]+$/g, '').slice(0, 8192);
    if (!uri) return;
    const target = /^(?:data|mailto|file|cid|tel):/i.test(uri) ? uri : resolve(base, uri);
    if (target) link(target).types.add(type);
  };
  const show = (text: string, isBlank: boolean, isHidden = false): void => {
    const last = out.length - 1;
    if (isBlank) {
      if (last >= 0 && !blank[last] && !hidden[last]) out[last] = out[last]!.replace(/ $/, '');
    } else {
      text = text.replace(/[ \t\n\r\f\v]+|\xc2\xa0/g, ' ');
      if (last >= 0 && !isHidden && blank[last]) text = text.replace(/^ /, '');
    }
    out.push(text);
    blank.push(isBlank);
    hidden.push(isHidden);
  };

  const fontSize = (value: string): number | null => {
    const text = value.trim().toLowerCase();
    const m = /^([\d.]+)\s*(px|pt|r?em|ex|%)?$/.exec(text);
    const now = top().size;
    if (m) return Number.parseFloat(m[1]!) * { px: 1, pt: 1.33, em: now, rem: 16, ex: 7, '%': now / 100 }[m[2] ?? 'px']!;
    return SIZE_WORDS[text] ?? { larger: now * 1.2, smaller: now / 1.2, inherit: now, initial: 16 }[text] ?? null;
  };

  const background = (value: string): string[] => value.match(/(?:[^\s,(]|\((?:[^()"']|"[^"]*"|'[^']*')*\))+/g) ?? [];

  const openStyle = (tag: string, attributes: Record<string, string>): void => {
    if (tag === 'td' || tag === 'tr') {
      if (styles.some((s) => s.tag === tag))
        while (styles.length > 1 && (tag === 'td' ? /^(?:font|td)$/ : /^(?:font|td|tr)$/).test(top().tag)) styles.pop();
    }
    const parent = top();
    const style: Style = { ...parent, tag };
    if (tag === 'big') style.size *= 1.2;
    if (tag === 'small') style.size /= 1.2;
    const known = ATTRIBUTES[tag] ?? STYLE_ONLY;
    for (const [name, value] of Object.entries(attributes)) {
      if (!known.has(name)) continue;
      const read = (text: string): Colour | null => {
        const found = colour(text);
        if (!found) facts.font_invalid_color = 1;
        return found;
      };
      if (name === 'text' || name === 'color') style.front = read(value) ?? style.front;
      else if (name === 'bgcolor') style.back = read(value) ?? style.back;
      else if (name === 'size') {
        const m = /^\s*([+-]?)(\d+)/.exec(value);
        const size = m ? (m[1] ? 3 + Number(m[1] + m[2]) : Number(m[2])) : null;
        if (size === null || size < 1 || size > 7) facts.font_invalid_size = 1;
        if (size !== null) style.size = FONT_SIZES[Math.min(7, Math.max(1, size))]!;
      } else if (name === 'style') {
        for (const part of value.split(';')) {
          const m = /^\s*([a-z_-]+)\s*:\s*(\S.*?)\s*$/is.exec(part.replace(/\s*!\s*important$/i, ''));
          if (!m) continue;
          const property = m[1]!.toLowerCase();
          const setting = m[2]!.toLowerCase();
          if (property === 'color' || property === 'background-color') {
            const side = property === 'color' ? 'front' : 'back';
            if (setting === 'currentcolor') style[side] = parent.front;
            else if (setting !== 'inherit') style[side] = read(setting) ?? style[side];
          } else if (property === 'background') {
            const found = background(setting)
              .map((word) => (word === 'currentcolor' ? parent.front : colour(word)))
              .find(Boolean);
            if (found) style.back = found;
          } else if (property === 'font-size') {
            const size = fontSize(setting);
            if (size === null) facts.font_invalid_size = 1;
            else style.size = size;
          } else if (property === 'display') style.display = setting;
          else if (property === 'visibility') style.visibility = setting;
        }
      }
      style.back = over(style.back, parent.back);
      style.front = over(style.front, style.back);
      if (style.size > seen.max) seen.max = style.size;
      else if (style.size < seen.min) seen.min = style.size;
    }
    styles.push(style);
  };

  const uris = (tag: string, a: Record<string, string>): void => {
    if (/^(?:body|table|tr|td)$/.test(tag) && a.background !== undefined) push(tag, a.background);
    else if (/^(?:a|area|link)$/.test(tag)) {
      const strange = Object.keys(a).find((k) => /\w{1,8}\/href/.test(k));
      if (strange) a.href = a[strange]!;
      if (a.href !== undefined) push(tag, (a.href = a.href.replaceAll('\xef\xbb\xbf', '')));
      if (a['data-saferedirecturl'] !== undefined) push(tag, a['data-saferedirecturl']);
    } else if (/^(?:img|frame|iframe|embed|script|bgsound)$/.test(tag)) {
      const strange = Object.keys(a).find((k) => /\w{1,8}\/src/.test(k));
      if (strange) a.src = a[strange]!;
      if (a.src !== undefined) push(tag, a.src);
    } else if (tag === 'form' && a.action !== undefined) push(tag, a.action);
    else if (tag === 'base' && a.href) {
      push(tag, a.href);
      if (/^(?:https?|ftp):\/{0,2}/i.test(a.href)) {
        base = a.href.trim().replace(/^([a-z]+:\/{0,2}[^/]+\/.*?)[^/.]+\.[^/.]{2,4}$/i, '$1');
        if (!base.endsWith('/')) base += '/';
      }
    } else if (tag === 'meta' && /refresh/i.test(a['http-equiv'] ?? '') && /\burl\s*=/i.test(a.content ?? ''))
      push(tag, a.content!.replace(/^.*\burl\s*=\s*/i, '').replace(/\s*;.*/, ''));
  };

  const tests = (tag: string, a: Record<string, string>): void => {
    if (
      tag === 'font' &&
      a.face !== undefined &&
      !/^\s*["'.]?[a-z ][a-z -]*[a-z]\d?["']?(?:,\s*["']?[a-z][a-z -]*[a-z]\d?["']?)*;?$/i.test(a.face)
    )
      facts.font_face_bad = 1;
    if (tag === 'img') {
      if (inside.a! > 0) {
        const texts = link(lastAnchor).text;
        texts[Math.max(0, texts.length - 1)] = `${texts.at(-1) ?? ''}<img>\n`;
        anchor[Math.max(0, anchor.length - 1)] = `${anchor.at(-1) ?? ''}<img>\n`;
      }
      if (a.width !== undefined && a.height !== undefined) {
        const side = (value: string, percent: number): number => {
          const m = /^(\d+)(%)?$/.exec(value);
          return m ? Number(m[1]) * (m[2] ? percent : 1) || 200 : 200;
        };
        seen.area += side(a.width, 8) * side(a.height, 6);
      }
    }
    if (tag === 'form' && /mailto:/i.test(a.action ?? '')) facts.form_action_mailto = 1;
    if (tag === 'object' || tag === 'embed') facts.embeds = 1;
    if (tag === 'a') {
      lastAnchor = (a.href ?? '').replace(/^[\s\xa0]+|[\s\xa0]+$/g, '').slice(0, 8192);
      link(lastAnchor).text.push('');
      anchor.push('');
    }
    if (tag === 'title') title.push('');
  };

  const mark = (tag: string, a: Record<string, string>, step: 1 | -1): void => {
    const space = /^(?:o|st\d):[\w-]+\/?$/.test(tag);
    const isNew = !(tag in inside);
    if (ELEMENTS.has(tag) || space) {
      seen.elements++;
      if (isNew) seen.elementKinds++;
    }
    seen.tags++;
    if (isNew) seen.tagKinds++;
    inside[tag] = (inside[tag] ?? 0) + step;
    if (inside[tag]! < 0) {
      inside[tag] = 0;
      seen.extra++;
    }
    if (space || !(ELEMENTS.has(tag) || TRICKS.has(tag))) return;
    if (STYLED.has(tag)) {
      const name = tag === 'th' ? 'td' : tag;
      if (step === 1) openStyle(name, a);
      else if (name !== 'body' && styles.some((s) => s.tag === name)) while (styles.length && styles.pop()!.tag !== name);
    }
    if (tag === 'br' || tag === 'div') show('\n', true);
    else if (/^(?:li|t[hd]|d[td]|embed|h\d)$/.test(tag)) show(' ', true);
    else if (/^(?:p|hr|blockquote|pre|listing|plaintext|xmp|title)$/.test(tag)) show('\n\n', true);
    if (step === 1) {
      uris(tag, a);
      tests(tag, a);
    }
  };

  const EDGE = String.raw`[^\s!-/:-@\[-\x60{-~]`;
  const starts = new RegExp(`^${EDGE}`);
  const ends = new RegExp(`${EDGE}$`);
  const shortEnd = new RegExp(String.raw`\b(${EDGE}{1,7})$`);
  const shortStart = new RegExp(String.raw`^(${EDGE}{1,7})\b`);
  const words = (text: string): void => {
    if (!text || inside.script! > 0 || inside.style! > 0) return;
    if (inside.a! > 0) {
      const texts = link(lastAnchor).text;
      texts[Math.max(0, texts.length - 1)] = (texts.at(-1) ?? '') + text;
      anchor[Math.max(0, anchor.length - 1)] = (anchor.at(-1) ?? '') + text;
    }
    if (inside.title! > 0 && title.length) title[title.length - 1] += text;
    let unseen = false;
    if (text.replace(/[ \t\n\r\f\v]|\xc2\xa0/g, '')) {
      const style = top();
      if (style.size < 8 || style.display === 'none' || style.visibility === 'hidden') unseen = true;
      else if (distance(style.front, style.back) < 12) {
        facts.font_low_contrast = 1;
        unseen = true;
      }
    }
    const before = out.at(-1);
    if (before !== undefined) {
      const tail = before.slice(-9);
      if (starts.test(text) && ends.test(tail)) seen.obfuscation++;
      const a = shortEnd.exec(tail)?.[1];
      const b = a && shortStart.exec(text)?.[1];
      if (b) backhair.add(`${a.length}_${b.length}`);
    }
    show(text, false, unseen);
  };

  for (let at = 0; at < html.length;) {
    const next = html.indexOf('<', at);
    if (next < 0) {
      words(entities(html.slice(at)));
      break;
    }
    // A sign that opens no tag belongs to the text around it.
    let from = next;
    while (from >= 0 && !/[a-z/!?]/i.test(html[from + 1] ?? '')) from = html.indexOf('<', from + 1);
    if (from < 0) {
      words(entities(html.slice(at)));
      break;
    }
    if (from > at) words(entities(html.slice(at, from)));
    const second = html[from + 1]!;
    const simpleEnd = (): number => {
      const end = html.indexOf('>', from);
      return end < 0 ? html.length : end + 1;
    };
    if (html.startsWith('<!--', from)) {
      const close = /--!?\s*>/g;
      close.lastIndex = from + 4;
      const end = close.exec(html);
      at = end ? end.index + end[0].length : simpleEnd();
      comment.push(html.slice(from, at));
    } else if (second === '!') {
      at = simpleEnd();
      const text = html.slice(from, at);
      if (/^<!doctype/i.test(text)) {
        seen.elements++;
        seen.tags++;
        inside['!doctype'] = 0;
      } else comment.push(text);
    } else if (second === '?') at = simpleEnd();
    else if (second === '/') {
      const tag = /^[a-z][^\s>]*/i.exec(html.slice(from + 2, from + 80))?.[0];
      at = simpleEnd();
      if (tag) mark(tag.toLowerCase(), {}, -1);
      else comment.push(html.slice(from, at));
    } else {
      const read = readTag(html, from + 1);
      if (!read) {
        words(entities(html.slice(from)));
        break;
      }
      const [tag, attributes, end] = read;
      at = end;
      mark(tag, attributes, 1);
      if (tag in LITERAL) {
        const close = new RegExp(`</${tag}(?=[\\s>])`, 'gi');
        close.lastIndex = at;
        const stop = tag === 'plaintext' ? html.length : (close.exec(html)?.index ?? -1);
        if (stop < 0) {
          // Without an end, only the content of scripts and styles is left out.
          if (tag === 'script' || tag === 'style') break;
          continue;
        }
        const text = html.slice(at, stop);
        words(LITERAL[tag] ? text : entities(text));
        at = stop;
      }
    }
  }

  const text = out.join('');
  facts.length = count(source);
  facts.image_area = seen.area;
  facts.min_size = seen.min;
  facts.max_size = seen.max;
  if (seen.tags) {
    facts.closed_extra_ratio = seen.extra / seen.tags;
    facts.bad_tag_ratio = seen.elements ? (seen.tags - seen.elements) / seen.tags : undefined;
    facts.non_element_ratio =
      seen.elementKinds && seen.tagKinds ? (seen.tagKinds - seen.elementKinds) / seen.tagKinds : undefined;
    if (seen.obfuscation) facts.obfuscation_ratio = seen.obfuscation / seen.tags;
  }
  if (backhair.size) facts.backhair_count = backhair.size;
  facts.html_length = count(text);
  facts.non_space_len = count(text.replace(/[ \t\n\r\v]/g, ''));
  if (source.length) facts.ratio = (source.length - facts.html_length) / source.length;
  return { text, inside, links, anchor, comment, title, facts };
}
