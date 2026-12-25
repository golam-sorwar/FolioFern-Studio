/** Finds the web and mail addresses in an email and writes each in the forms that the spam rules look for. */
import { decode, toBytes } from './message';

export interface Domains {
  tlds: Set<string>;
  tlds2: Set<string>;
  tlds3: Set<string>;
  redirects: RegExp[];
}

export interface FoundLink {
  types: Set<string>;
  cleaned: Set<string>;
  hosts: Map<string, string>;
}

const STATES = new Set(
  'ak al ar az ca co ct dc de fl ga gu hi ia id il in ks ky la ma md me mi mn mo ms mt nc nd ne nh nj nm nv ny oh ok or pa pr ri sc sd tn tx ut va vi vt wa wi wv wy'.split(
    ' ',
  ),
);
const IP = /^(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)$/;

export function ascii(host: string): string {
  if (!/[\x80-\xff]/.test(host)) return host.toLowerCase();
  try {
    return new URL(`http://${decode(host, 'utf-8') ?? host}/`).hostname;
  } catch {
    return host.toLowerCase();
  }
}

export function isHost(name: string): boolean {
  const labels = name.toLowerCase().replace(/\.+$/, '').split('.');
  if (labels.length < 2 || name.length > 253) return false;
  return labels.every(
    (l, i) =>
      l.length > 0 &&
      l.length < 64 &&
      /^[a-z0-9_](?:[a-z0-9_-]*[a-z0-9_])?$/.test(l) &&
      !(i >= labels.length - 2 && l.includes('_')),
  );
}

export const isKnown = (host: string, d: Domains): boolean =>
  !/\s/.test(host) && d.tlds.has(/\.([^.]+)$/.exec(host.toLowerCase())?.[1] ?? '');

/** The part of a host name that somebody registered, such as `shop.co.uk` of `www.shop.co.uk`. */
export function registered(host: string, d: Domains): string {
  const parts = host
    .toLowerCase()
    .replace(/\.+/g, '.')
    .replace(/^\.|\.$/g, '')
    .split('.');
  let taken: string | undefined;
  while (parts.length > 1) {
    if (parts.length === 2 && d.tlds2.has(parts.join('.'))) break;
    if (parts.length === 3 && (parts[2] === 'us' ? STATES.has(parts[1]!) : d.tlds3.has(parts.join('.')))) break;
    if (parts.length === 4 && parts[3] === 'us' && STATES.has(parts[2]!) && (parts[1] === 'k12' || /^c[io]$/.test(parts[0]!)))
      break;
    taken = parts.shift();
  }
  return taken === undefined ? parts.join('.') : `${taken}.${parts.join('.')}`;
}

function hostOf(uri: string, d: Domains): [string, string] | null {
  let text = uri.toLowerCase();
  if (/^(?:javascript|cid|file):/.test(text)) return null;
  if (text.startsWith('mailto:')) {
    text = text.slice(7).replace(/\?.*/, '');
    if (!/^[^@]*@[^@]*$/.test(text)) return null;
    text = text.replace(/.*@/, '');
  } else
    text = text
      .replace(/^[a-z]+:\/{0,2}/, '')
      .replace(/^[^/?#]*@/, '')
      .replace(/[/?#].*$/s, '')
      .replace(/:\d*$/, '');
  if (/%(?:2[1-9a-f]|[3-6][\da-f]|7[\da-e])/.test(text)) return null;
  const host = ascii(text.replace(/[?&#].*/, ''));
  if (IP.test(host)) return [host, host];
  if (!isHost(host) || !isKnown(host, d)) return null;
  return [host, registered(host, d)];
}

const unescape = (uri: string): string => {
  if (!/%[\da-f]{2}/i.test(uri)) return uri;
  const bytes = uri.replace(/%25/g, '%').replace(/%([\da-f]{2})/gi, (_, h: string) => String.fromCharCode(parseInt(h, 16)));
  return decode(bytes, 'utf-8') === null ? toBytes(decode(bytes, 'utf-8', false) ?? bytes) : bytes;
};

const fromNumber = (n: number): string => [24, 16, 8, 0].map((s) => Math.floor(n / 2 ** s) % 256).join('.');

/** All ways to write one address: without its tricks, and the address that it leads to. */
export function forms(first: string, d: Domains): Set<string> {
  const uris = [first];
  const more: string[] = [];
  for (let n = 0; n < uris.length && n < 20; n++) {
    const uri = (uris[n] = uris[n]!.replace(/[\n\r]/g, '').trim());
    if (uri.length <= 1 || /^(?:[#?&]|\/(?!\/))/.test(uri)) continue;
    let text = uri;
    if (/^mailto:/i.test(text) || /^[^:]*@/.test(text)) {
      for (const [pattern, start] of [
        [/^([^@]+@[^?]+)\?/, ''],
        [/^([^@]+@[^?&]+)&/, ''],
        [/^(?:mailto:)?(?:%20)+([^@]+@[^?&%]+)/, 'mailto:'],
        [/^[^?&]*<([^@>]+@[^>]+)>/, 'mailto:'],
      ] as const) {
        const m = pattern.exec(text);
        if (m) more.push(start + m[1]);
      }
      continue;
    }
    text = unescape(text.replaceAll('\\', '/').replace(/^(https?:)\/*/i, '$1//'));
    let whole = true;
    if (!/^[\w-]+:/.test(text)) {
      if (text.startsWith('ftp.')) text = `ftp://${text}`;
      else if (hostOf(text, d)?.[1].includes('.')) text = `http://${text}`;
      else whole = false;
    }
    text = text
      .replace(/^(https?:\/\/[^/?#]+)([?#])/i, '$1/$2')
      .replace(/&#0*(3[3-9]|[4-9]\d|1[01]\d|12[0-6]);/g, (_, c: string) => String.fromCharCode(Number(c)))
      .replace(/&#x0*(2[1-9]|[3-6][a-f\d]|7[\da-e]);/gi, (_, c: string) => String.fromCharCode(parseInt(c, 16)))
      .replace(/&#(?:x2e|12290|x3002|65294|xff0e|65377|xff61);/gi, '.');
    if (text !== uri && whole) more.push(text);
    const m = /^(https?:\/\/)([^@/?#]*@)?([^/?#:]+)((?::(\d*))?.*)$/i.exec(text);
    if (!m) continue;
    const start = m[1]!;
    let host = m[3]!;
    const rest = m[4]!;
    const usual = start === 'http://' ? '80' : '443';
    if (m[5] && new RegExp(`^:${usual}\\b`).test(rest)) more.push(start + host + rest.replace(/^:\d+/, ''));
    const plain = ascii(host);
    if (plain !== host.toLowerCase()) more.push(start + (host = plain) + rest);
    if (/[\x00-\x20]/.test(host)) more.push(start + (host = host.replace(/[\x00-\x20]/g, '')) + rest);
    const target = d.redirects.map((r) => r.exec(start + host + rest)?.[1]).find((t) => t?.includes('.'));
    const inner = target ?? /(https?:\/{0,2}[^&#]+)/i.exec(rest)?.[1];
    if (inner?.includes('.')) uris.push(inner);
    if (/[^0-9A-Za-z]+$/.test(host)) more.push(start + (host = host.replace(/[^0-9A-Za-z]+$/, '')) + rest);
    const parts = host.split('.');
    if (parts.length === 4 && parts.every((p) => /^(?:0x[\da-f]+|\d+)$/i.test(p)))
      more.push(
        start +
          parts.map((p) => (/^0x/i.test(p) ? parseInt(p, 16) : /^0[0-7]+$/.test(p) ? parseInt(p, 8) : Number(p))).join('.') +
          rest,
      );
    else if (/^0x[\da-f]+$/i.test(host)) more.push(start + fromNumber(parseInt(host.slice(-8).replace(/^0?x/i, ''), 16)) + rest);
    else if (/^\d+$/.test(host)) more.push(start + fromNumber(Number(host)) + rest);
    else if (whole && start === 'http://' && !m[2] && plain !== 'localhost' && (!m[5] || m[5] === '80')) {
      const word = /^(?:www\.)?([^.]+)$/.exec(plain)?.[1];
      if (word) more.push(`${start}www.${word}.com${rest}`);
    }
  }
  return new Set([...uris, ...more]);
}

/** Notes an address. With `known`, only when it has a host that can exist. */
export function note(all: Map<string, FoundLink>, uri: string, types: Iterable<string>, known: boolean, d: Domains): void {
  const cleaned = forms(uri, d);
  const hosts = new Map<string, string>();
  for (const form of cleaned) {
    const found = hostOf(form, d);
    if (found) hosts.set(...found);
  }
  if (known && !hosts.size) return;
  let entry = all.get(uri);
  if (!entry) all.set(uri, (entry = { types: new Set(), cleaned: new Set(), hosts: new Map() }));
  for (const t of types) entry.types.add(t);
  for (const c of cleaned) entry.cleaned.add(c.slice(0, 8192));
  for (const [host, domain] of hosts) entry.hosts.set(host, domain);
}

const STOP = '><"`}\\]{[|\\s\\x1b\\xa0';
const STOP_MAIL = `${STOP},('\\x80-\\xff`;

export function textFinder(d: Domains): RegExp {
  const tld = `(?:${[...d.tlds].sort((a, b) => b.length - a.length).join('|')})(?![a-z\\d-])`;
  return new RegExp(
    `(?:\\b|(?<=[><"'\`,{[(|\\s\\x1b\\xa0]))(?:` +
      `((?:(?:https?|ftp)://|(?:www\\d{0,2}|ftp)\\.)[^${STOP}]{1,2048})(?=[${STOP}]|$)|` +
      `(mailto:[^${STOP_MAIL}]{1,2048}|[^${STOP_MAIL}@]{1,251}@[^${STOP_MAIL}]{1,251})(?=[${STOP_MAIL}]|$)|` +
      `(?:^|(?<=[!"#$&'()*+,/:;<=>?@[\\\\\\]^\`{|}~\\s\\x1b\\xa0]))(([a-z\\d][a-z\\d._-]{0,251}\\.${tld})\\.?(?::\\d{1,5})?(?:/[^${STOP}]{1,2048})?)(?=[${STOP}]|$))`,
    'gi',
  );
}

export function linksInText(all: Map<string, FoundLink>, lines: string[], finder: RegExp, d: Domains): void {
  const seen = new Set<string>();
  for (const line of lines)
    for (const m of line.matchAll(finder)) {
      const raw = m[0].replace(/^([^(]*)\).*$/, '$1').replace(/[-~!@#^&*()_+=:;'?,.]*$/, '');
      if (seen.has(raw)) continue;
      seen.add(raw);
      if (m[2] !== undefined && !raw.includes('@')) continue;
      if (m[4] !== undefined && !isHost(m[4])) continue;
      if (/^[cm]id:/i.test(raw) || /^\w+:\/{0,2}$/.test(raw)) continue;
      const types = ['parsed'];
      let uri = raw;
      if (!/^(?:https?|ftp|mailto):/i.test(uri)) {
        types.push('schemeless');
        if (/^ftp\./i.test(uri)) uri = `ftp://${uri}`;
        else if (/^www\d{0,2}\./i.test(uri) || /\/.+@/.test(uri)) uri = `http://${uri}`;
        else if (uri.includes('@')) {
          if (!/@.+?\./.test(uri) || uri.includes('&nbsp;')) continue;
          uri = `mailto:${uri.replace(/^(?:skype|e?-?mail)?:+/i, '')}`;
        } else if (!uri.includes('.')) continue;
        else {
          uri = `http://${uri}`;
          types.push('unlinked');
        }
      }
      if (/^mailto:/i.test(uri)) {
        uri = unescape(uri);
        const host = /@([^?&>]*)/.exec(uri)?.[1]?.replace(/(?:%20)+$/, '');
        if (host === undefined || !isKnown(ascii(host), d)) continue;
      }
      note(all, uri, types, true, d);
    }
}
