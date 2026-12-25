import table from '@/lib/mail-support.json';

// What the HTML of an email uses, and which mail apps show it. Everything comes from a table inside the application.

export type MailPlatform = 'desktop' | 'mobile' | 'web';
export interface MailApp {
  name: string;
  family: string;
  platform: MailPlatform;
}
interface Feature {
  title: string;
  about: string;
  tested: string;
  /** One letter for each app: y shown, a partly, n not, u unknown. */
  support: string;
  marks: Record<string, number[]>;
  notes: Record<string, string>;
}

const FEATURES = table.features as unknown as Record<string, Feature>;
export const MAIL_APPS = table.apps as MailApp[];
export const MAIL_FAMILIES = [...new Set(MAIL_APPS.map((a) => a.family))];
export const SUPPORT_SOURCE = { name: table.source, updated: table.updated };
/** These depend on more than the HTML: a record of the sender's domain, or the bytes of a picture. */
export const NOT_LOOKED_FOR = ['bimi', 'image-apng', 'image-hdr'];

export const MAX_CHECKED_HTML = 500_000;
const MAX_LINES = 20;
const MAX_VALUE = 4000;
const MAX_DEPTH = 50;

/** The features of an email, each with the lines it is on. */
export type Found = Map<string, number[]>;

const has = (slug: string) => Object.prototype.hasOwnProperty.call(FEATURES, slug);

const SEMANTIC = new Set('article aside details figcaption figure footer header main mark nav section summary time'.split(' '));
const BORDER = /^border(?:-(?:top|right|bottom|left))?(?:-(?:width|style|color))?$/;
const PICTURES: Record<string, string> = {
  apng: 'apng',
  avif: 'avif',
  bmp: 'bmp',
  gif: 'gif',
  heic: 'heif',
  heif: 'heif',
  ico: 'ico',
  'vnd.microsoft.icon': 'ico',
  'x-icon': 'ico',
  jpg: 'jpg',
  jpeg: 'jpg',
  mp4: 'mp4',
  png: 'png',
  svg: 'svg',
  'svg+xml': 'svg',
  tif: 'tiff',
  tiff: 'tiff',
  webp: 'webp',
};
const UNITS = ['ch', 'cm', 'em', 'ex', 'in', 'mm', 'pc', 'pt', 'px', 'rem', 'vh', 'vmax', 'vmin', 'vw'];

/** Slugs of a declaration's name. Names of one browser are left out, because the table is about the common ones. */
function ofProperty(name: string, value: string): string[] {
  if (name.startsWith('--')) return ['css-variables'];
  if (name === 'display') {
    const kind = /^(?:inline-)?(flex|grid)\b|^(none)\b/.exec(value);
    return [kind ? `css-display-${kind[1] ?? kind[2]}` : 'css-display'];
  }
  if (name === 'flex-direction') return value.startsWith('column') ? ['css-flex-direction'] : [];
  if (name === 'flex-wrap') return value.startsWith('wrap') ? ['css-flex-wrap'] : [];
  if (BORDER.test(name)) return ['css-border'];
  if (/^border-(?:inline|block)$/.test(name)) return ['css-border-inline-block'];
  if (/^border-(?:inline|block)-(?:start|end)-(?:width|style|color)$/.test(name)) return ['css-border-inline-block-longhand'];
  if (/^border-(?:inline|block)-(?:start|end|width|style|color)$/.test(name)) return ['css-border-inline-block-individual'];
  if (/^border-(?:start|end)-(?:start|end)-radius$/.test(name)) return ['css-border-radius-logical'];
  if (/^border-(?:top|bottom)-(?:left|right)-radius$/.test(name)) return ['css-border-radius'];
  if (/^border-image-/.test(name)) return ['css-border-image'];
  if (/^(?:block|inline)-size$/.test(name))
    return name === 'inline-size' ? ['css-inline-size', 'css-block-inline-size'] : ['css-block-inline-size'];
  if (/^(?:margin|padding)-(?:inline|block)$/.test(name)) return [`css-${name.split('-')[0]}-inline-block`];
  const edge = /^(margin|padding)-(inline|block)-(?:start|end)$/.exec(name);
  if (edge) return [`css-${edge[1]}-${edge[2]}-start-end`];
  const side = /^(margin|padding)-(?:top|right|bottom|left)$/.exec(name);
  if (side) return [`css-${side[1]}`];
  if (/^(?:left|right|top|bottom)$/.test(name)) return ['css-left-right-top-bottom'];
  if (/^inset(?:-|$)/.test(name)) return ['css-inset'];
  if (/^(?:grid-)?(?:column-|row-)?gap$/.test(name)) return ['css-gap'];
  if (name === 'column-count') return ['css-column-count', 'css-column-layout-properties'];
  if (/^columns$|^column-(?:fill|rule|rule-color|rule-style|rule-width|span|width)$/.test(name))
    return ['css-column-layout-properties'];
  if (/^grid-template(?:-|$)/.test(name)) return ['css-grid-template'];
  if (/^scroll-snap-/.test(name)) return ['css-scroll-snap'];
  if (/^overflow-[xy]$/.test(name)) return ['css-overflow'];
  if (/^background-position-[xy]$/.test(name)) return ['css-background-position'];
  if (has(`css-${name}`)) return [`css-${name}`];
  const short = /^(animation|transition|text-emphasis|outline|list-style)-/.exec(name);
  return short ? [`css-${short[1]}`] : [];
}

/** Slugs of functions, units and words inside a declaration's value. */
function ofValue(name: string, raw: string): string[] {
  const out: string[] = [];
  const value = raw.replace(/url\([^)]*\)/g, ' ').replace(/"[^"]*"|'[^']*'/g, ' ');
  if (/!\s*important/.test(value)) out.push('css-important');
  for (const m of value.matchAll(/(?<![\w-])([a-z-]+)\(/g)) {
    const f = m[1]!;
    if (/^(?:clamp|light-dark|max|min)$/.test(f)) out.push(`css-function-${f}`);
    else if (f === 'calc') out.push('css-unit-calc');
    else if (f === 'var') out.push('css-variables');
    else if (f === 'rgb' || f === 'rgba') out.push(`css-${f}`);
    else if (/^(?:ok)?l(?:ch|ab)$/.test(f)) out.push('css-modern-color');
    else {
      const gradient = /^(?:repeating-)?(conic|linear|radial)-gradient$/.exec(f);
      if (gradient) out.push(`css-${gradient[1]}-gradient`);
    }
  }
  if (/(?<![\w-])(?:fit|min|max)-content(?![\w-])/.test(value)) out.push('css-intrinsic-size');
  if (/(?<![\w-])initial(?![\w-])/.test(value)) out.push('css-unit-initial');
  if (/^font(?:-family)?$/.test(name) && /(?<![\w-])(?:system-ui|ui-(?:serif|sans-serif|rounded|monospace))(?![\w-])/.test(value))
    out.push('css-sytem-ui');
  for (const m of value.matchAll(/(?<![\w.#])[\d.]+([a-z]+|%)/g)) {
    if (m[1] === '%') out.push('css-unit-percent');
    else if (UNITS.includes(m[1]!)) out.push(`css-unit-${m[1]}`);
  }
  return out;
}

/** Slugs of one selector list, such as `.a > b, p:hover`. */
function ofSelector(raw: string): string[] {
  const out: string[] = [];
  let text = raw.trim();
  if (/\[[^\]]*\]/.test(text)) out.push('css-selector-attribute');
  text = text.replace(/\[[^\]]*\]/g, '');
  for (const m of text.matchAll(/::?([a-z-]+)/gi)) {
    const name = m[1]!.toLowerCase();
    for (const slug of [`css-pseudo-class-${name}`, `css-pseudo-element-${name}`]) if (has(slug)) out.push(slug);
  }
  // What stands in brackets belongs to the pseudo-class, as in :nth-child(2n + 1).
  text = text.replace(/\([^()]*\)/g, '').replace(/::?[\w-]+/g, '');
  if (text.includes(',')) out.push('css-selector-grouping');
  for (const part of text.split(',')) {
    const one = part.trim().replace(/\s*([>+~])\s*/g, '$1');
    if (one.includes('>')) out.push('css-selector-child');
    if (one.includes('+')) out.push('css-selector-adjacent-sibling');
    if (one.includes('~')) out.push('css-selector-general-sibling');
    if (/\s/.test(one)) out.push('css-selector-descendant');
    if (one.includes('*')) out.push('css-selector-universal');
    if (/#[\w-]/.test(one)) out.push('css-selector-id');
    if (/\.[\w-]/.test(one)) out.push('css-selector-class');
    if (/\.[\w-]+\./.test(one)) out.push('css-selector-chaining');
    if (/(?:^|[\s>+~])[a-z]/i.test(one)) out.push('css-selector-type');
  }
  return out;
}

function ofAtRule(name: string, params: string): string[] {
  if (name === 'font-face' || name === 'import' || name === 'supports') return [`css-at-${name}`];
  if (/^(?:-\w+-)?keyframes$/.test(name)) return ['css-at-keyframes'];
  if (name !== 'media') return [];
  const out = ['css-at-media'];
  if (/device-pixel-ratio/.test(params)) out.push('css-at-media-device-pixel-ratio');
  if (/\((?:any-)?hover\b/.test(params)) out.push('css-at-media-hover');
  for (const what of ['orientation', 'prefers-color-scheme', 'prefers-reduced-motion'])
    if (params.includes(what)) out.push(`css-at-media-${what}`);
  return out;
}

/** The kind of a picture by its address. A picture inside the email is known by its type. */
function ofPicture(address: string, inside: Map<string, string>): string[] {
  const url = address.trim();
  const data = /^data:image\/([\w.+-]+)/i.exec(url);
  if (data) {
    const kind = PICTURES[data[1]!.toLowerCase()];
    return ['image-base64', ...(kind ? [`image-${kind}`] : [])];
  }
  const type = /^cid:/i.test(url) ? inside.get(url.slice(4))?.split('/')[1] : /\.(\w{2,5})(?:[?#]|$)/.exec(url)?.[1];
  const kind = type && PICTURES[type.toLowerCase()];
  return kind ? [`image-${kind}`] : [];
}

/**
 * Lists what an email uses. `inside` gives the type of each picture that came with it, by its identifier.
 * Reads the text once from start to end, so a hostile email costs no more than its size.
 */
export function findFeatures(source: string, inside: Map<string, string> = new Map()): Found {
  const html = source.slice(0, MAX_CHECKED_HTML);
  const found: Found = new Map();
  const breaks: number[] = [];
  for (let i = html.indexOf('\n'); i >= 0; i = html.indexOf('\n', i + 1)) breaks.push(i);
  const lineOf = (at: number) => {
    let low = 0;
    let high = breaks.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (breaks[middle]! < at) low = middle + 1;
      else high = middle;
    }
    return low + 1;
  };
  const add = (slugs: string[], at: number) => {
    for (const slug of slugs) {
      if (!has(slug)) continue;
      const lines = found.get(slug) ?? [];
      if (!found.has(slug)) found.set(slug, lines);
      if (lines.length >= MAX_LINES) continue;
      const line = lineOf(at);
      if (lines.at(-1) !== line) lines.push(line);
    }
  };

  const declaration = (text: string, at: number) => {
    const colon = text.indexOf(':');
    if (colon < 1) return;
    const name = text.slice(0, colon).trim().toLowerCase();
    if (!/^[a-z-][\w-]*$/.test(name)) return;
    const value = text
      .slice(colon + 1, colon + 1 + MAX_VALUE)
      .trim()
      .toLowerCase();
    add(ofProperty(name, value), at);
    add(ofValue(name, value), at);
    for (const m of value.matchAll(/url\(\s*["']?([^"')]*)/g)) add(ofPicture(m[1]!, inside), at);
  };

  /** Reads a style sheet, or the declarations of a style attribute. */
  const css = (from: number, to: number, attribute: boolean) => {
    const blocks: ('rules' | 'style' | 'skip')[] = attribute ? ['style'] : ['rules'];
    let start = from;
    let text = '';
    const take = () => {
      const lead = text.length - text.trimStart().length;
      const taken = { text: text.trim(), at: start + lead };
      text = '';
      return taken;
    };
    for (let i = from; i < to; i += 1) {
      const c = html[i]!;
      if (!text) start = i;
      if (c === '/' && html[i + 1] === '*') {
        if (!attribute) add(['css-comments'], i);
        const end = html.indexOf('*/', i + 2);
        i = end < 0 || end >= to ? to : end + 1;
        if (text) text += ' ';
      } else if (c === '"' || c === "'") {
        const end = html.indexOf(c, i + 1);
        const stop = end < 0 || end >= to ? to - 1 : end;
        text += html.slice(i, Math.min(stop + 1, i + MAX_VALUE));
        i = stop;
      } else if (c === '(') {
        const end = html.indexOf(')', i + 1);
        // An address may hold a semicolon, as in url(data:image/png;base64,…).
        if (/url$/i.test(text) && end >= 0 && end < to) {
          text += html.slice(i, Math.min(end, i + MAX_VALUE)) + ')';
          i = end;
        } else text += c;
      } else if (c === '{') {
        const { text: head, at } = take();
        const inner = blocks.at(-1)!;
        if (blocks.length > MAX_DEPTH) return;
        if (head.startsWith('@')) {
          const name = /^@([\w-]+)/.exec(head)?.[1]?.toLowerCase() ?? '';
          add(ofAtRule(name, head.toLowerCase()), at);
          blocks.push(
            /keyframes$/.test(name)
              ? 'skip'
              : /^(?:font-face|page)$/.test(name)
                ? 'style'
                : inner === 'style'
                  ? 'style'
                  : 'rules',
          );
        } else {
          if (inner === 'style') add(['css-nesting'], at);
          if (inner !== 'skip') add(ofSelector(head.replace(/^<!--/, '').slice(0, MAX_VALUE)), at);
          blocks.push('style');
        }
      } else if (c === ';' || c === '}') {
        const { text: body, at } = take();
        if (body.startsWith('@')) add(ofAtRule(/^@([\w-]+)/.exec(body)?.[1]?.toLowerCase() ?? '', body.toLowerCase()), at);
        else if (blocks.at(-1) === 'style') declaration(body, at);
        if (c === '}' && blocks.length > 1) blocks.pop();
      } else text += c;
    }
    const rest = take();
    if (blocks.at(-1) === 'style') declaration(rest.text, rest.at);
  };

  const element = (name: string, given: Map<string, string>, at: number) => {
    if (/^h[1-6]$/.test(name)) add(['html-h1-h6'], at);
    else if (/^(?:ul|ol|dl)$/.test(name)) add(['html-lists'], at);
    else if (SEMANTIC.has(name)) add(['html-semantics'], at);
    else if (name === 'map' || name === 'area') add(['html-image-maps'], at);
    else if (name === 'input') add([`html-input-${(given.get('type') || 'text').toLowerCase()}`], at);
    else if (name === 'button') add([`html-button-${(given.get('type') || 'submit').toLowerCase()}`], at);
    else if (name === 'meta') {
      if (given.get('name')?.toLowerCase() === 'color-scheme') add(['html-meta-color-scheme'], at);
    } else add([`html-${name}`], at);

    for (const [key, value] of given) {
      if (
        /^(?:align|background|cellpadding|cellspacing|dir|height|hidden|lang|popover|required|role|srcset|target|valign|width)$/.test(
          key,
        )
      )
        add([`html-${key}`], at);
      else if (key.startsWith('aria-')) add([`html-${key}`], at);
      else if (key === 'sizes') add(['html-srcset'], at);
      else if (key === 'loading') add(['html-loading-attribute'], at);
      else if (key === 'inert') add(['css-inert-attribute'], at);
      else if (key === 'command' || key === 'commandfor') add(['html-command-attribute'], at);
      else if (key === 'usemap') add(['html-image-maps'], at);
      else if (key === 'amp4email' || key === '⚡4email') add(['amp'], at);
      if (key === 'background' || (key === 'src' && /^(?:img|input|source)$/.test(name))) add(ofPicture(value, inside), at);
      if (key === 'srcset')
        for (const one of value.slice(0, MAX_VALUE).split(',')) add(ofPicture(one.trim().split(/\s/)[0]!, inside), at);
      if (key === 'href' && name === 'a') {
        if (/^\s*#./.test(value)) add(['html-anchor-links'], at);
        if (/^\s*mailto:/i.test(value)) add(['html-mailto-links'], at);
      }
    }
  };

  const tag = /<([a-z][a-z0-9:-]*)/iy;
  const attribute = /[\s/]*([^\s"'<>/=]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?/y;
  for (let at = html.indexOf('<'); at >= 0;) {
    let next = at + 1;
    if (html.startsWith('<!--', at)) {
      add(['html-comments'], at);
      const end = html.indexOf('-->', at + 4);
      next = end < 0 ? html.length : end + 3;
    } else if (/^<!doctype\s+html\s*>/i.test(html.slice(at, at + 40))) add(['html-doctype'], at);
    else {
      tag.lastIndex = at;
      const open = tag.exec(html);
      if (open) {
        const name = open[1]!.toLowerCase();
        const given = new Map<string, string>();
        next = tag.lastIndex;
        for (;;) {
          attribute.lastIndex = next;
          const m = attribute.exec(html);
          if (!m) break;
          next = attribute.lastIndex;
          const key = m[1]!.toLowerCase();
          const value = m[2] ?? m[3] ?? m[4] ?? '';
          if (given.has(key)) continue;
          given.set(key, value);
          if (key === 'style' && value) {
            const end = next - (m[4] === undefined ? 1 : 0);
            css(end - value.length, end, true);
          }
        }
        element(name, given, at);
        if (/^(?:style|script|textarea|title)$/.test(name)) {
          const close = new RegExp(`</${name}`, 'gi');
          close.lastIndex = next;
          const end = close.exec(html)?.index ?? html.length;
          const body = html.indexOf('>', next);
          if (name === 'style' && body >= 0 && body < end) css(body + 1, end, false);
          next = end;
        }
      }
    }
    at = html.indexOf('<', next);
  }
  return found;
}

export interface SupportIssue {
  slug: string;
  title: string;
  about: string;
  tested: string;
  lines: number[];
  apps: { name: string; state: 'partly' | 'no'; notes: number[] }[];
  notes: [string, string][];
}
export interface SupportReport {
  /** Shares of all answers for the chosen apps, from 0 to 1. Null when there is nothing to count. */
  shares: { yes: number; partly: number; no: number } | null;
  families: { name: string; share: number | null }[];
  issues: SupportIssue[];
}

/** Counts what the chosen mail apps support. Every app and every feature counts the same. */
export function supportReport(found: Found, families: string[], platforms: MailPlatform[]): SupportReport {
  const onPlatform = (a: MailApp) => platforms.includes(a.platform);
  const count = (wanted: (a: MailApp) => boolean) => {
    const n = { y: 0, a: 0, n: 0, u: 0 };
    for (const slug of found.keys())
      MAIL_APPS.forEach((app, i) => wanted(app) && (n[FEATURES[slug]!.support[i] as keyof typeof n] += 1));
    const all = n.y + n.a + n.n;
    return all ? { yes: n.y / all, partly: n.a / all, no: n.n / all } : null;
  };
  const issues: SupportIssue[] = [];
  for (const [slug, lines] of found) {
    const f = FEATURES[slug]!;
    const apps: SupportIssue['apps'] = [];
    MAIL_APPS.forEach((app, i) => {
      const state = f.support[i];
      if (!onPlatform(app) || !families.includes(app.family) || (state !== 'a' && state !== 'n')) return;
      apps.push({ name: app.name, state: state === 'a' ? 'partly' : 'no', notes: f.marks[i] ?? [] });
    });
    if (!apps.length) continue;
    const used = new Set(apps.flatMap((a) => a.notes));
    const notes = Object.entries(f.notes).filter(([n]) => used.has(Number(n)));
    issues.push({ slug, title: f.title, about: f.about, tested: f.tested, lines, apps, notes });
  }
  const weight = (x: SupportIssue) => x.apps.reduce((sum, a) => sum + (a.state === 'no' ? 2 : 1), 0);
  issues.sort((a, b) => weight(b) - weight(a) || a.title.localeCompare(b.title));
  return {
    shares: count((a) => onPlatform(a) && families.includes(a.family)),
    families: MAIL_FAMILIES.map((name) => ({ name, share: count((a) => onPlatform(a) && a.family === name)?.yes ?? null })),
    issues,
  };
}

/** A whole percentage that says 100 only when nothing is missing. */
export function percent(share: number): string {
  return `${share < 1 ? Math.min(99, Math.round(share * 100)) : 100}%`;
}
