/**
 * Takes an email apart the way Apache SpamAssassin does, so that its rules see the same text. Everything here is
 * bytes, written as a string with one character for each byte.
 */

const LINE_LIMIT = 2048;
const PART_LIMIT = 1000;
const FIELD = /^[!-9;-~]+[ \t]*:/;

export const toBytes = (text: string): string => {
  const bytes = new TextEncoder().encode(text);
  let out = '';
  for (let i = 0; i < bytes.length; i += 8192) out += String.fromCharCode(...bytes.subarray(i, i + 8192));
  return out;
};

const array = (bytes: string): Uint8Array => Uint8Array.from(bytes, (c) => c.charCodeAt(0));

/** The characters of bytes in a character set, or null when they do not fit it. */
export function decode(bytes: string, charset: string, strict = true): string | null {
  try {
    return new TextDecoder(charset, { fatal: strict, ignoreBOM: true }).decode(array(bytes));
  } catch {
    return null;
  }
}

/** Rewrites bytes of any character set as UTF-8. */
function normalise(bytes: string, charset: string): string {
  if (/^utf-?16/i.test(charset)) charset = wide(bytes);
  if (!/[\x80-\xff]/.test(bytes) && !/^(?:utf-?16|utf-?7|iso-2022|hz)/i.test(charset)) return bytes;
  if (decode(bytes, 'utf-8') !== null && /^utf-?8$/i.test(charset)) return bytes;
  const text = decode(bytes, charset, false) ?? decode(bytes, 'windows-1252', false);
  return text === null ? bytes : toBytes(text);
}

export function unquote(text: string): string {
  return text
    .replace(/[ \t]+(?=\r?\n)/g, '')
    .replace(/=\r?\n/g, '')
    .replace(/=([\da-f]{2})/gi, (_, hex: string) => String.fromCharCode(parseInt(hex, 16)));
}

export function unbase64(text: string): string {
  let clean = text
    .replace(/[^A-Za-z0-9+/=]/g, '')
    .replace(/=+$/, '')
    .replace(/=/g, 'A');
  if (clean.length % 4 === 1) clean = clean.slice(0, -1);
  try {
    return atob(clean);
  } catch {
    return '';
  }
}

/** The byte order of UTF-16 text: spaces and empty halves show it. */
function wide(bytes: string): string {
  if (bytes.startsWith('\xfe\xff')) return 'utf-16be';
  let [even, odd] = [0, 0];
  for (let i = 0; i < bytes.length; i++) if (bytes[i] === '\0') i % 2 ? odd++ : even++;
  return even > odd ? 'utf-16be' : 'utf-16le';
}

/** The text of a part as UTF-8. What it really is counts more than what it says it is. */
export function readText(bytes: string, charset = 'us-ascii'): string {
  const isWide = /^utf-?16/i.test(charset);
  if (!isWide && !/[\x80-\xff]/.test(bytes)) return bytes;
  if (!isWide && decode(bytes, 'utf-8') !== null) return bytes;
  const name = isWide ? wide(bytes) : /^(?:us-)?ascii$/i.test(charset) ? 'windows-1252' : charset;
  const text = decode(bytes, name) ?? decode(bytes, 'windows-1252', false);
  return text === null ? bytes : toBytes(text);
}

const PLAIN_FIELDS = /^(?:received|(?:resent-)?(?:message-id|date)|mime-version|references|in-reply-to|list-.*)$/i;

/** Reads the coded words of a header, such as `=?utf-8?Q?Caf=C3=A9?=`. */
export function decodeHeader(value: string, name: string): string {
  let text = value.replace(/\n[ \t]/g, '\n ').replace(/\r?\n/g, '');
  if (/[\x80-\xff]/.test(text) && decode(text, 'utf-8') === null) text = normalise(text, 'windows-1252');
  if (PLAIN_FIELDS.test(name) || !text.includes('=?')) return text;
  text = text.replace(/(=\?[\w*-]+\?[bq]\?[^?]*\?=)\s+(?==\?[\w*-]+\?[bq]\?[^?]*\?=)/gi, '$1');
  const sections: [string, string][] = [];
  for (const m of text.matchAll(/=\?([\w*-]+)\?([bq])\?([^?]*)\?=|[^=]+|=/gi)) {
    const charset = (m[1] ?? '').toLowerCase();
    const piece = !m[1] ? m[0] : m[2]!.toLowerCase() === 'b' ? unbase64(m[3]!) : unquote(m[3]!.replace(/_/g, ' '));
    const last = sections[sections.length - 1];
    if (last && last[1] === charset) last[0] += piece;
    else sections.push([piece, charset]);
  }
  return sections.map(([piece, charset]) => (charset ? normalise(piece, charset.replace(/\*.*$/, '')) : piece)).join('');
}

interface ContentType {
  type: string;
  boundary?: string;
  charset?: string;
  name?: string;
  missing: boolean;
}

function parameters(value: string): Record<string, string> {
  const found: Record<string, string> = {};
  for (const m of value.matchAll(/;\s*([^\s=;]+?)(?:\*\d*\*?)?\s*=\s*(?:"((?:[^"\\]|\\.)*)"?|([^\s;]*))/g)) {
    const name = m[1]!.toLowerCase();
    found[name] = (found[name] ?? '') + (m[2]?.replace(/\\(.)/g, '$1') ?? m[3] ?? '');
  }
  return found;
}

function contentType(value: string): ContentType {
  const missing = !value;
  const all = parameters(missing ? ';charset=us-ascii' : value);
  let type = missing ? 'text/plain' : value.replace(/;.*$/s, '').trim();
  type = type.replace(/^([^/]+(?:\/[^/\s]*)?)[^]*$/, '$1').toLowerCase();
  const empty = !type;
  if (!type || /^text\b(?!\/(?:x-vcard|calendar|html|x-amp-html)$)/.test(type)) type = 'text/plain';
  type = type.replace(/[^!#-'*+\-./0-9A-Z^-~]/g, '');
  return { type, boundary: all.boundary, charset: all.charset, name: all.name, missing: missing || empty };
}

export class Part {
  type = 'text/plain';
  charset?: string;
  boundary?: string;
  lines: string[] = [];
  parts: Part[] | null = null;
  order: string[] = [];
  private fields = new Map<string, { value: string; raw: string }[]>();
  private decoded?: string;

  add(name: string, raw: string): void {
    const value = decodeHeader(raw.replace(/\n[ \t]+/g, ' ').trim(), name.toLowerCase());
    this.order.push(name);
    const key = name.toLowerCase();
    this.fields.set(key, [...(this.fields.get(key) ?? []), { value, raw }]);
  }

  /** Every header of this name, each with a line break at its end. */
  all(name: string, raw = false): string[] {
    return (this.fields.get(name.toLowerCase().trim()) ?? []).map((f) => (raw ? f.raw : `${f.value}\n`));
  }

  /** The last header of this name, or nothing. */
  last(name: string): string {
    return this.fields.get(name.toLowerCase())?.at(-1)?.value ?? '';
  }

  /** All headers in their order. */
  headers(): string {
    const at = new Map<string, number>();
    return this.order
      .map((name) => {
        const key = name.toLowerCase();
        const n = at.get(key) ?? 0;
        at.set(key, n + 1);
        return `${name}: ${this.fields.get(key)![n]!.value}\n`;
      })
      .join('');
  }

  content(): string {
    if (this.decoded !== undefined) return this.decoded;
    const raw = this.lines.join('');
    const coding = this.last('content-transfer-encoding').toLowerCase();
    if (coding === 'quoted-printable') this.decoded = unquote(raw).replace(/\r\n/g, '\n');
    else if (coding === 'base64') {
      this.decoded = unbase64(raw);
      if (/^(?:text|message)\b/.test(this.type)) this.decoded = this.decoded.replace(/\r\n/g, '\n');
    } else this.decoded = raw;
    return this.decoded;
  }

  find(type: RegExp, onlyLeaves = false): Part[] {
    const found: Part[] = [];
    const visit = (part: Part): void => {
      if (type.test(part.type) && (!onlyLeaves || !part.parts)) found.push(part);
      part.parts?.forEach(visit);
    };
    visit(this);
    return found;
  }
}

const splitLines = (text: string): string[] => text.match(/[^\n]*\n|[^\n]+$/g) ?? [];

export class Message extends Part {
  /** What was wrong with the shape of the email, by the names that the rules use. */
  faults = new Set<string>();
  rawHeaders = '';
  rawBody = '';
  private queue: [Part, string | undefined, string[], number][] = [];
  private open = new Map<string, number>();

  constructor(source: string, depth = 20) {
    super();
    const lines = splitLines(source.replace(/\r\n/g, '\n'));
    if (/^From\s+(?!:)/.test(lines[0] ?? '')) lines.shift();
    const body = this.readHeaders(lines);
    this.rawBody = body.join('');
    // Long runs of empty lines count as twenty.
    let empty = 0;
    const kept = body.filter((line) => (empty = /^\s*$/.test(line) ? empty + 1 : 0) <= 20);
    const { type, boundary } = contentType(this.last('content-type'));
    this.type = type;
    if (
      type.startsWith('multipart/') &&
      kept.length > 1 &&
      /\S/.test(kept[0]!) &&
      (boundary === undefined || !kept[0]!.startsWith(`--${boundary}`))
    )
      kept.unshift('\n');
    this.queue.push([this, boundary, kept, depth]);
    for (let next; (next = this.queue.shift());) this.read(...next);
    if ([...this.open.values()].some(Boolean)) this.faults.add('boundary');
  }

  private readHeaders(lines: string[]): string[] {
    let header: string | undefined;
    let errors = 0;
    let at = 0;
    const store = (): void => {
      const colon = header?.indexOf(':') ?? -1;
      if (colon < 0) return;
      let name = header!.slice(0, colon).replace(/[ \t]+$/, '');
      let value = header!.slice(colon + 1);
      if (name.length > 256 || value.length > 8192) this.faults.add('truncated_header');
      name = name.slice(0, 256);
      value = value.slice(0, 8192);
      this.add(name, value);
    };
    for (; ; at++) {
      const line = lines[at];
      if (line !== undefined && /^[ \t]/.test(line)) {
        header = (header ?? '') + line;
        this.rawHeaders += line;
        continue;
      }
      store();
      if (line === undefined) this.faults.add('missing_head_body_separator');
      if (line === undefined || line === '\n') {
        if (line) this.rawHeaders += line;
        return lines.slice(at + 1);
      }
      if (line.startsWith('--') || (!FIELD.test(line) && ++errors > 3)) {
        this.faults.add('missing_head_body_separator');
        return lines.slice(at);
      }
      header = line;
      this.rawHeaders += line;
    }
  }

  private read(part: Part, boundary: string | undefined, body: string[], depth: number): void {
    if (part.type.startsWith('multipart/') && boundary !== undefined && depth > 0) {
      this.split(part, boundary, body, depth - 1);
      return;
    }
    const ct = contentType(part.last('content-type'));
    if (!ct.missing) part.type = !ct.type.startsWith('multipart/') || boundary !== undefined ? ct.type : 'text/plain';
    part.charset = ct.charset;
    part.boundary = boundary;
    part.lines = body;
    if ((part.type === 'message/rfc822' || part.type === 'message/global') && depth > 0 && part.content()) {
      const inner = new Message(part.content(), depth - 1);
      inner.faults.forEach((f) => this.faults.add(f));
      part.parts = [inner];
    }
  }

  private split(parent: Part, boundary: string, body: string[], depth: number): void {
    parent.parts = [];
    const isEdge = (line: string): RegExpExecArray | null =>
      line.startsWith(`--${boundary}`) ? /^(--)?\s*$/.exec(line.slice(boundary.length + 2)) : null;
    const first = body.findIndex((line) => isEdge(line) && !isEdge(line)![1]);
    let lines = body;
    if (first >= 0) {
      this.open.set(boundary, 1);
      if (body[first + 1] !== undefined && !/^[!-9;-~]+:/.test(body[first + 1]!)) this.faults.add('missing_mime_headers');
      lines = body.slice(first + 1);
    }
    let part = new Part();
    let content: string[] | null = null;
    let header = '';
    let inBody = false;
    let nested = false;
    const store = (): void => {
      if (!header) return;
      const [, name, value] = /^([^:]*):\s*([^]*)$/.exec(header)!;
      part.add(name!, value!);
      if (name!.toLowerCase() === 'content-type' && contentType(part.last('content-type')).boundary === boundary) nested = true;
    };
    for (let i = 0; i < lines.length; i++) {
      let line = lines[i]!;
      const found = isEdge(line);
      let edge = Boolean(found);
      if (edge && nested) {
        edge = false;
        if (found![1]) nested = false;
      }
      if (edge || i === lines.length - 1) {
        if (!edge) {
          for (; line.length > LINE_LIMIT; line = line.slice(LINE_LIMIT)) (content ??= []).push(`${line.slice(0, LINE_LIMIT)}\n`);
          (content ??= []).push(line);
        } else if (content?.length) {
          content[content.length - 1] = content.at(-1)!.replace(/\n$/, '');
          if (content.at(-1) === '') content.pop();
        }
        const ct = contentType(part.last('content-type'));
        part.type = ct.missing && parent.type === 'multipart/digest' ? 'message/rfc822' : ct.type;
        this.queue.push([part, ct.boundary || boundary, content ?? [], depth]);
        parent.parts.push(part);
        if (edge && found![1]) {
          this.open.set(boundary, (this.open.get(boundary) ?? 0) - 1);
          if (lines.slice(i + 1).some((l) => /[^\s.]/.test(l))) this.faults.add('mime_epilogue_exists');
          return;
        }
        if (i < lines.length - 1 && !/^[!-9;-~]+:/.test(lines[i + 1]!)) this.faults.add('missing_mime_headers');
        if (parent.parts.length === PART_LIMIT) {
          this.faults.add('mimepart_limit_exceeded');
          return;
        }
        part = new Part();
        content = null;
        header = '';
        inBody = false;
        continue;
      }
      if (!inBody) {
        if (FIELD.test(line)) {
          store();
          header = line;
          continue;
        }
        if (/^[ \t]/.test(line) && header) {
          header += line;
          continue;
        }
        store();
        inBody = true;
        if (line === '\n') continue;
        this.faults.add('missing_mime_head_body_separator');
      }
      for (; line.length > LINE_LIMIT; line = line.slice(LINE_LIMIT)) (content ??= []).push(`${line.slice(0, LINE_LIMIT)}\n`);
      (content ??= []).push(line);
    }
  }
}

export interface Address {
  phrase?: string;
  address?: string;
}

const MAIL = String.raw`(?:"(?:[^"\\]|\\.)*"|[^@\s<>()\[\],:;]+)@(?:[^"\s<>()\[\],:;]+|\[[\d:.]+\])`;
const NAMED = String.raw`(?:"(?:[^"\\]|\\.)*"|[^",;<])+`;
const ONE = new RegExp(
  String.raw`^\s*(?:(${NAMED})?<\s*([^>@]*\S+|\s*)\s*>(?:\s*<\s*(?:(?:"(?:[^"\\]|\\.)*")?\S+|\s*)\s*>)*|(?:(${MAIL})|(${NAMED})))(?:\s*\(((?:[^()\\]|\\.)*)\))?\s*(?:[,;]|(?![^]))`,
  'i',
);
const ONLY_MAIL = new RegExp(`^${MAIL}$`, 'i');

/** Reads the names and addresses of a header such as To. */
export function addresses(header: string): Address[] {
  let rest = header
    .replace(/\s+$/, '')
    .replaceAll('\\\\', '')
    .replace(/^[^"()<>]+:\s*(?:;.*)?/gs, '');
  const found: Address[] = [];
  const valid = (a?: string): boolean => a !== undefined && /^[^@]+@[^@]+/.test(a);
  for (let m; rest.trim() && found.length < 1000 && (m = ONE.exec(rest)) && m[0]; rest = rest.slice(m[0].length)) {
    let phrase = m[1] ?? m[4];
    let address = m[2]?.replace(/\((?:[^()\\]|\\.)*\)/g, '') ?? m[3];
    if (!valid(address)) address = undefined;
    if (phrase !== undefined) {
      phrase = phrase
        .replace(/"((?:[^"\\]|\\.)*)"|[^"]+/g, (all, quoted?: string) =>
          quoted === undefined ? all.replace(/\((?:[^()\\]|\\.)*\)/g, '') : quoted.replace(/\\(?!\\)/g, ''),
        )
        .trim();
      if (address === undefined && ONLY_MAIL.test(phrase)) {
        address = phrase;
        phrase = undefined;
      } else if (phrase === address || phrase === '') phrase = undefined;
    }
    phrase ??= m[5];
    address = address?.replace(/^([^@]*@[^@]*)[^]*$/, '$1');
    found.push({ phrase, address });
  }
  if (rest.includes('@'))
    for (const m of rest.matchAll(new RegExp(`<(${MAIL})>`, 'gi'))) if (valid(m[1])) found.push({ address: m[1] });
  return found;
}
