/**
 * Checks an email with the rules of Apache SpamAssassin, on this computer. The rules come from their project, and
 * `scripts/spam-rules.mjs` writes them for this application. Rules that ask other computers are left out.
 */
import { render, type Rendered } from './html';
import { ascii, isKnown, linksInText, note, registered, textFinder, type Domains, type FoundLink } from './links';
import { addresses, decode, decodeHeader, Message, readText, toBytes, type Part } from './message';

interface Rule {
  name: string;
  type: 'header' | 'mimeheader' | 'body' | 'rawbody' | 'uri' | 'full' | 'meta' | 'test' | 'uri_detail';
  re?: [string, string?];
  head?: string;
  exists?: string;
  not?: 1;
  unset?: string;
  many?: number;
  part?: string;
  meta?: string;
  test?: string;
  args?: string[];
  score?: number;
  about?: string;
}

export interface RuleSet {
  source: string;
  version: string;
  notice: string;
  freemail: string;
  tlds: string;
  tlds2: string;
  tlds3: string;
  shorteners: string;
  addresses: Record<string, string[]>;
  hosts: Record<string, string[]>;
  redirects: [string, string?][];
  letters: string[];
  rules: Rule[];
}

export interface SpamHit {
  name: string;
  about: string;
  score: number;
  where: 'header' | 'text' | 'link' | 'several';
}

export interface SpamReport {
  score: number;
  hits: SpamHit[];
  /** How many rules gave an answer, and how many needed something that is not here. */
  checked: number;
  skipped: number;
}

const FP_CHARSETS = /^[-\w]*(?:koi|jp|jis|euc|gb|big5|isoir|cp1251|windows-1251|georgianps|pt154|tis)[-\w]*$/i;
const PART_LIMIT = 50_000;
const RAW_LIMIT = 500_000;
const MONTHS = 'jan feb mar apr may jun jul aug sep oct nov dec'.split(' ');
/** Tests about the computers that passed the email on. Without a Received header there are none. */
const TRAVEL = new Set([
  'check_all_trusted',
  'check_relays_unparseable',
  'helo_ip_mismatch',
  'check_for_no_rdns_dotcom_helo',
  'check_mailfrom_matches_rcvd',
  'check_for_shifted_date',
]);

/** Seconds since 1970, or null when it is no date. */
export function readDate(text: string): number | null {
  const s = ` ${text} `.replace(/, */g, ' ').replace(/\s+/g, ' ');
  const names = MONTHS.join('|');
  let m = new RegExp(` (\\d+) (${names}) (\\d{2,4}) `, 'i').exec(s);
  let [day, month, year] = m ? [Number(m[1]), m[2]!, m[3]!] : [0, '', ''];
  if (!m) {
    m = new RegExp(` (${names}) +(\\d+) \\d+:\\d+:\\d+ (\\d{4}) `, 'i').exec(s);
    if (!m) return null;
    [day, month, year] = [Number(m[2]), m[1]!, m[3]!];
  }
  const full =
    year.length === 2 && Number(year) < 50 ? Number(year) + 2000 : year.length < 4 ? Number(year) + 1900 : Number(year);
  const time = / (\d?\d):(\d\d)(?::(\d\d))? /.exec(s);
  const zone = / ([-+])(\d\d)(\d\d) /.exec(s);
  const shift = zone ? (Number(zone[2]) * 60 + Number(zone[3])) * 60 * (zone[1] === '-' ? 1 : -1) : 0;
  return (
    Date.UTC(
      full,
      MONTHS.indexOf(month.toLowerCase()),
      day,
      Number(time?.[1] ?? 0),
      Number(time?.[2] ?? 0),
      Number(time?.[3] ?? 0),
    ) /
      1000 +
    shift
  );
}

/** Everything that the rules ask about one email. */
class Mail {
  readonly msg: Message;
  readonly travelled: boolean;
  readonly body: string[] = [];
  readonly raw: string[] = [];
  readonly pages: Rendered[] = [];
  readonly links = new Map<string, FoundLink>();
  readonly uris: string[];
  private found = new Map<string, string[]>();
  private shown = new Map<Part, [string, Rendered | null] | null>();
  private readonly free: Set<string>;
  private readonly freeForms: RegExp | null;
  private readonly short: Set<string>;
  private facts?: Record<string, number | string>;

  constructor(
    source: string,
    private readonly sender: string | undefined,
    private readonly set: RuleSet,
    private readonly domains: Domains,
    finder: RegExp,
  ) {
    this.msg = new Message(source);
    this.travelled = this.msg.all('received').length > 0;
    const free = set.freemail.split(' ');
    this.free = new Set(free.filter((d) => !/[*?]/.test(d)));
    const loose = free
      .filter((d) => /[*?]/.test(d))
      .map((d) => d.replace(/\./g, '\\.').replace(/\?/g, '.').replace(/\*/g, '[^.]*'));
    this.freeForms = loose.length ? new RegExp(`@(?:${loose.join('|')})$`) : null;
    this.short = new Set(set.shorteners.split(' '));
    this.readText();
    this.readRaw();
    linksInText(this.links, this.body, finder, domains);
    for (const page of this.pages) for (const [uri, link] of page.links) note(this.links, uri, link.types, false, domains);
    this.uris = [...new Set([...this.links.values()].flatMap((l) => [...l.cleaned]))];
  }

  private view(part: Part): [string, Rendered | null] | null {
    let seen = this.shown.get(part);
    if (seen === undefined) {
      const isPage = part.type === 'text/html';
      if (!isPage && part.type !== 'text/plain') seen = null;
      else {
        const source = readText(part.content(), part.charset);
        const page = isPage && source ? render(source) : null;
        // Unicode has more spaces than the ones of ASCII.
        const text = (page?.text ?? source).replace(
          /\xc2[\x85\xa0]|\xe1\x9a\x80|\xe2\x80[\x80-\x8a\xa8\xa9\xaf]|\xe2\x81\x9f|\xe3\x80\x80/g,
          ' ',
        );
        seen = [text, page];
      }
      this.shown.set(part, seen);
    }
    return seen;
  }

  private readText(): void {
    let text = '';
    for (const part of this.msg.find(/./, true)) {
      if (text) text += '\n';
      const seen = this.view(part);
      if (!seen || /^attachment;/.test(part.all('content-disposition')[0] ?? '')) continue;
      text += cut(seen[0], PART_LIMIT, ['\n', ' ']);
      if (seen[1]) this.pages.push(seen[1]);
    }
    text = text
      .replace(/\n+[ \t-\r]*\n+/g, '\0')
      .replace(/[ \t-\r]+/g, ' ')
      .replace(/\0/g, '\n');
    const subject = this.msg.last('subject') ? `${this.msg.last('subject')}\n` : '\n';
    for (let line of (subject + text).match(/[^\n]*\n|[^\n]+$/g) ?? []) {
      while (line.length > 2048) {
        const at = line.lastIndexOf(' ', 2048) + 1 || 2048;
        this.body.push(line.slice(0, at));
        line = line.slice(at);
      }
      this.body.push(line);
    }
  }

  private readRaw(): void {
    for (const part of this.msg.find(/./, true)) {
      if (!/^(?:text|message)\b/.test(part.type) || part.type === 'text/calendar') continue;
      const text = cut(part.content(), RAW_LIMIT, ['\n', '>', ' ']);
      let from = 0;
      while (text.length - from > 4096) {
        const at =
          ['\n', '>', ' '].map((c) => text.indexOf(c, from + 2048)).find((n) => n >= 0 && n - from + 1 <= 4096) ?? from + 2048;
        this.raw.push(text.slice(from, at + 1));
        from = at + 1;
      }
      if (from < text.length || !text) this.raw.push(text.slice(from));
    }
  }

  /** The values that a rule names, such as `From:addr` or `ALL:raw`. */
  values(request: string): string[] {
    let list = this.found.get(request);
    if (list) return list;
    const [name = '', ...wishes] = request.split(':');
    const raw = wishes.includes('raw');
    const parts = wishes.includes('addr') || wishes.includes('name');
    const all = (n: string): string[] => this.msg.all(n, raw || parts);
    const lower = name.toLowerCase();
    if (name === 'ALL') list = raw ? (this.msg.rawHeaders.match(/^[^ \t][^]*?\n(?![ \t])/gm) ?? []) : [this.msg.headers()];
    else if (lower === 'envelopefrom') list = this.envelope();
    else if (lower.startsWith('x-spam-relays-') || name.startsWith('ALL-')) list = [''];
    else if (lower === 'tocc') list = [...all('to'), ...all('cc')];
    else if (name === 'MESSAGEID')
      list = ['x-message-id', 'resent-message-id', 'x-original-message-id', 'message-id'].flatMap(all).filter(Boolean);
    else list = all(name);
    if (wishes.includes('first')) list = list.slice(0, 1);
    if (wishes.includes('last')) list = list.slice(-1);
    if (parts)
      list = list.flatMap(addresses).flatMap((a) => {
        const value = wishes.includes('addr') ? a.address : a.phrase;
        if (value === undefined) return [];
        if (raw || wishes.includes('addr')) return [value];
        return [
          decodeHeader(value, 'name')
            .replace(/\s+/g, ' ')
            .trim()
            .replace(/^'(.*?)'$/, '$1'),
        ];
      });
    this.found.set(request, list);
    return list;
  }

  one(request: string): string {
    const list = this.values(request);
    return /:(?:addr|name)|^EnvelopeFrom$/.test(request) ? (list[0] ?? '').replace(/\n$/, '') : list.join('');
  }

  private envelope(): string[] {
    if (this.sender !== undefined) return [this.sender.replace(/^<(.*)>$/, '$1')];
    for (const name of ['x-envelope-from', 'envelope-sender', 'return-path']) {
      const value = this.values(`${name}:first:addr`)[0];
      if (value !== undefined && !new RegExp(`^received:[^]*^${name}:`, 'im').test(this.msg.headers())) return [value];
    }
    return [];
  }

  /** What the parts of the email look like, by the names that the rules use. */
  private mime(): Record<string, number | string> {
    if (this.facts) return this.facts;
    const f: Record<string, number | string> = { mime_multipart_ratio: 1, charsets: '' };
    const add = (name: string, n = 1): void => void (f[name] = Number(f[name] ?? 0) + n);
    const sizes: [string, number][] = [];
    let quotedBytes = 0;
    let quoted = 0;
    let normal = 0;
    let coded = 0;
    for (const part of this.msg.find(/./)) {
      const type = part.type;
      const coding = part.last('content-transfer-encoding').toLowerCase();
      const place = part.last('content-disposition').toLowerCase();
      const charset = /charset\s*=\s*"?([^\s;"]+)/i.exec(part.last('content-type'))?.[1]?.toLowerCase();
      const attached = place.includes('attachment');
      if (type === 'multipart/alternative') f.mime_multipart_alternative = 1;
      if (type === 'text/html') add('mime_body_html_count');
      else if (type.startsWith('text')) add('mime_body_text_count');
      if (coding.includes('base64')) add('mime_base64_count');
      else if (coding.includes('quoted-printable')) add('mime_qp_count');
      if (attached) f.mime_attachment = 1;
      if (
        type.startsWith('text') &&
        coding.includes('base64') &&
        (!charset || /ascii|ansi_x3|iso646|ibm367|cp367|^us$/.test(charset)) &&
        !/^(?:attachment|inline)/.test(place)
      )
        f.mime_base64_encoded_text = 1;
      if (/iso-\S+-\S+\b/.test(charset ?? '') && !/iso-(?:8859-\d{1,2}|2022-(?:jp|kr))\b/.test(charset!))
        f.mime_bad_iso_charset = 1;
      if (/[a-z]/.test(charset ?? '')) f.charsets += ` ${charset}`;
      if (part.parts) continue;
      let size = 0;
      for (const line of part.lines) {
        if (f.mime_multipart_alternative && !attached && /^text\/(?:plain|html)$/.test(type)) size += line.length;
        if (coding === 'quoted-printable' && !line.startsWith('SPAM: ')) {
          if (line.length > 79) f.mime_qp_long_line = 1;
          quotedBytes += line.length;
          const n = line.match(/=(?:09|3[0-9ABCEF]|[2456][0-9A-F]|7[0-9A-E])/g)?.length ?? 0;
          if (n) quoted += n - (/((?:=09|=20)+)\s*$/.exec(line)?.[1]?.length ?? 0) / 3;
        }
        if (type === 'text/plain' && (!charset || charset === 'us-ascii') && /[\x00\r\x80-\xff]/.test(line))
          add('mime_ascii_text_illegal');
        if (type === 'text/plain' && ['', '7bit', '8bit'].includes(coding)) {
          const plain = line.replace(/&#x[0-9A-F]{4};/g, () => (coded++, ''));
          normal += plain.length;
        }
      }
      if (!attached) sizes.push([type, size]);
    }
    if (quotedBytes) {
      f.mime_qp_ratio = quoted / quotedBytes;
      f.mime_qp_count = quoted;
    }
    if (normal) f.mime_text_unicode_ratio = coded / normal;
    const text = sizes.findLast(([t]) => t === 'text/plain')?.[1];
    const page = sizes.findLast(([t]) => t === 'text/html')?.[1];
    if (f.mime_multipart_alternative && text !== undefined && page) f.mime_multipart_ratio = text / page;
    if (this.msg.faults.has('boundary')) f.mime_missing_boundary = 1;
    return (this.facts = f);
  }

  private images(): { kind: string; area: number }[] {
    return this.msg.find(/^image\/(?:gif|png|jpe?g)$/, true).flatMap((part) => {
      if (part.last('content-transfer-encoding').toLowerCase() !== 'base64') return [];
      const bytes = part.content();
      const at = (i: number, big = true): number =>
        big ? bytes.charCodeAt(i) * 256 + bytes.charCodeAt(i + 1) : bytes.charCodeAt(i + 1) * 256 + bytes.charCodeAt(i);
      const kind = part.type.replace('image/', '').replace('jpg', 'jpeg');
      let area = 0;
      if (bytes.startsWith('\x89PNG')) area = at(18) * at(22);
      else if (bytes.startsWith('GIF8')) area = at(6, false) * at(8, false);
      else
        for (let i = 2; bytes.charCodeAt(i) === 255 && i < bytes.length; i += 2 + at(i + 2))
          if ([0xc0, 0xc1, 0xc2, 0xc3].includes(bytes.charCodeAt(i + 1))) {
            area = at(i + 5) * at(i + 7);
            break;
          }
      return [{ kind, area: area || 0 }];
    });
  }

  private isFree(mail: string): boolean {
    const text = mail.toLowerCase();
    if (
      /^(?:abuse|(?:post|host|domain)master|undisclosed.*|request-[a-f0-9]{16}|bounced?-|[a-f0-9]{8}(?:\.[a-f0-9]{8}|-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12})|.+=.+=.+)@/.test(
        text,
      )
    )
      return false;
    return this.free.has(text.replace(/.*@/, '')) || Boolean(this.freeForms?.test(text));
  }

  private senders(): string[] {
    const again = this.values('Resent-From:first:addr');
    if (again.length) return again;
    return ['From:addr', 'Envelope-Sender:addr', 'Resent-Sender:addr', 'X-Envelope-From:addr', 'EnvelopeFrom:addr']
      .flatMap((n) => this.values(n))
      .filter(Boolean);
  }

  private mailsInText(): string[] | null {
    const mail =
      /(?<![\w!#$%&'*+/=?^`{|}~-])[\w!#$%&'*+/=?^`{|}~-]+(?:\.[\w!#$%&'*+/=?^`{|}~-]+)*@(?:[a-z0-9](?:[a-z0-9-]{0,59}[a-z0-9])?\.){1,4}[a-z][a-z0-9-]+/gi;
    const found = new Set<string>();
    for (const [uri, link] of this.links) {
      const m = link.types.has('a') && !link.types.has('parsed') && /^mailto:/i.test(uri) && uri.slice(7).match(mail);
      if (m) found.add(m[0].toLowerCase());
    }
    for (const line of this.body) {
      const text = line
        .replace(/<?https?:\/\/\S{0,255}(?:@|%40)\S{0,255}/gi, ' ')
        .replace(
          new RegExp(`<?(?<!mailto:)${mail.source}(?:>|\\s{1,10}(?!(?:fa(?:x|csi)|tel|phone|e?-?mail))[a-z]{2,11}:)`, 'gi'),
          ' ',
        );
      for (const m of text.match(mail) ?? []) if (isKnown(m, this.domains) && found.size < 40) found.add(m.toLowerCase());
    }
    const free = [...found].filter((m) => this.isFree(m));
    return found.size >= 5 || free.length >= 3 ? null : free;
  }

  private wordsDiffer(): { share: number; html: number; text: number } {
    const result = { share: 0, html: 0, text: 0 };
    for (const both of this.msg.find(/^multipart\/alternative\b/)) {
      const html = new Map<string, number>();
      const text = new Map<string, number>();
      for (const part of both.find(/^text\b/)) {
        const seen = this.view(part);
        if (!seen) continue;
        const into = part.type === 'text/html' ? html : text;
        for (const w of seen[0].split(/[ \t-\r]+/)) if (/\w/.test(w)) into.set(w, (into.get(w) ?? 0) + 1);
        if (into === html && !html.size && seen[1] && 'img' in seen[1].inside) html.set('\n', 1);
      }
      if (!html.size) continue;
      result.html = html.size;
      result.text = text.size;
      const left = [...html].filter(([w, n]) => !text.has(w) || n - text.get(w)! >= 1).length;
      result.share = Math.max(result.share, (left / html.size) * 100);
    }
    return result;
  }

  private capitals(): number {
    const charsets = [
      /charset=["']?([^"'\s;]+)/i.exec(this.one('Content-Type'))?.[1] ?? '',
      ...String(this.mime().charsets).split(' '),
    ];
    if (charsets.some((c) => c && FP_CHARSETS.test(c))) return 0;
    let [length, small, large] = [0, 0, 0];
    for (const line of this.body) {
      if (!/\S\s+\S/.test(line) || /^(?:[A-Za-z0-9+/=]{60,76} ){2}/.test(line)) continue;
      length += line.length;
      small += line.match(/[a-z0-9]/g)?.length ?? 0;
      large += line.match(/[A-Z]/g)?.length ?? 0;
    }
    return length < 200 || !large ? 0 : (large / (large + small)) * 100;
  }

  private alike(): { sorted: boolean; similar: number } {
    let mails = this.values('ToCc:addr');
    if (mails.length < 5) mails = [...mails, ...this.values('Bcc:addr')];
    mails = mails.filter((m, i) => m.toLowerCase() !== mails[i - 1]?.toLowerCase()).slice(0, 256);
    let hits = 0;
    let pairs = 0;
    if (mails.length >= 5)
      for (let i = 0; i < mails.length; i++)
        for (let j = i + 1; j < mails.length; j++) {
          const [a, b] = [mails[i]!, mails[j]!];
          const [x, y] = [a.replace(/.*@/, ''), b.replace(/.*@/, '')];
          if (a.slice(0, 2) === b.slice(0, 2)) hits++;
          if (x.slice(0, 2) === y.slice(0, 2) && x !== y) hits++;
          pairs++;
        }
    return { sorted: mails.length >= 7 && mails.join() === [...mails].sort().join(), similar: pairs ? hits / pairs : 0 };
  }

  private inList(name: string, mails: string[]): boolean {
    return (this.set.addresses[name] ?? []).some((entry) => {
      const pattern = new RegExp(
        `^${entry
          .replace(/[.+^$(){}|[\]\\]/g, '\\$&')
          .replace(/\*/g, '.*')
          .replace(/\?/g, '.')}$`,
        'i',
      );
      return mails.some((m) => pattern.test(m));
    });
  }

  private compare(value: number, text: string): boolean {
    const m = /^\s*(<=|>=|==|!=|<|>)\s*(-?[\d.]+)\s*$/.exec(text);
    if (!m) return false;
    const n = Number(m[2]);
    return { '<': value < n, '>': value > n, '<=': value <= n, '>=': value >= n, '==': value === n, '!=': value !== n }[m[1]!]!;
  }

  /** The answer of one of the tests that are more than an expression. Undefined when it is not known here. */
  test(rule: Rule, re: RegExp | null): boolean | undefined {
    const name = rule.test!;
    const args = rule.args ?? [];
    const [a = '', b = '', c] = args;
    const between = (value: number | undefined, low: string, high?: string): boolean =>
      value !== undefined && value > Number(low) && (high === undefined || high === 'inf' || value <= Number(high));
    const within = (value: number, low: string, high?: string): boolean =>
      value >= Number(low) && (high === undefined || value <= Number(high));
    if (TRAVEL.has(name)) return this.travelled ? undefined : false;
    const from = this.one('From:addr');
    const type = this.one('Content-Type');
    switch (name) {
      case 'check_no_relays':
        return this.travelled ? undefined : true;
      case 'gated_through_received_hdr_remover':
        return this.travelled ? /from groups\.msn\.com \(\S+\.msn\.com /.test(this.one('Received')) : true;
      case 'check_for_forged_yahoo_received_headers':
      case 'check_for_no_hotmail_received_headers':
        return this.travelled ? undefined : false;
      case 'check_for_forged_gmail_received_headers':
        if (!/\bgmail\.com$/i.test(from)) return false;
        if (/by (?:10\.\S+|2002:a\d\d:\w+:\S+) with SMTP id \S+/.test(this.one('X-Received'))) return false;
        if (/by smtp\.googlemail\.com with ESMTPSA id \S+/.test(this.one('Received'))) return false;
        return this.one('X-Gm-Message-State').length < 60 || this.one('X-Google-Smtp-Source').length < 60;
      case 'check_msg_parse_flags':
        return this.msg.faults.has(a);
      case 'check_uri_truncated':
        return false;
      case 'html_range':
        return this.pages.some((p) => between(p.facts[a], b, c));
      case 'html_test':
        return this.pages.some((p) => Boolean(p.facts[a]));
      case 'html_eval':
        return this.pages.some((p) => p.facts[a] !== undefined && this.compare(p.facts[a], b));
      case 'html_image_only':
        return this.pages.some((p) => 'img' in p.inside && between(p.facts.length, a, b));
      case 'html_image_ratio':
        return this.pages.some((p) => p.facts.image_area! > 0 && between(p.facts.non_space_len! / p.facts.image_area!, a, b));
      case 'html_tag_exists':
        return this.pages.some((p) => a in p.inside);
      case 'html_tag_balance':
        return this.pages.some((p) => a in p.inside && this.compare(p.inside[a]!, b));
      case 'html_text_match':
        return re ? this.pages.some((p) => (p[a as 'anchor' | 'comment' | 'title'] ?? []).some((t) => re.test(t))) : undefined;
      case 'html_title_subject_ratio': {
        const subject = this.one('Subject');
        return Boolean(subject) && this.pages.some((p) => p.title.some((t) => t.length / subject.length > Number(a)));
      }
      case 'check_https_http_mismatch':
        return this.pages.some((p) => {
          let [hit, anchors] = [false, 0];
          for (const [uri, link] of p.links) {
            const host = /^https?:\/\/([^/:?#]+)/i.exec(uri)?.[1];
            if (!link.text.length || !host || /^[\d.]+$/.test(host) || !isKnown(host, this.domains)) continue;
            anchors++;
            for (const text of link.text) {
              const shown = /https:\/\/([^\s/:?#]+)/i.exec(text)?.[1];
              if (
                shown &&
                (/^[\d.]+$/.test(shown) || isKnown(shown, this.domains)) &&
                registered(shown, this.domains) !== registered(host, this.domains)
              )
                hit = true;
            }
          }
          return hit && anchors >= Number(a) && anchors < Number(b);
        });
      case 'check_for_mime':
        return Number(this.mime()[a] ?? 0) > 0;
      case 'check_for_mime_html':
        return /^text\/html/i.test(type) || Number(this.mime().mime_body_html_count ?? 0) > 0;
      case 'check_for_mime_html_only':
        return (
          /^text\/html/i.test(type) || (Number(this.mime().mime_body_html_count ?? 0) > 0 && !this.mime().mime_body_text_count)
        );
      case 'check_mime_multipart_ratio':
        return Number(this.mime().mime_multipart_ratio) >= Number(a) && Number(this.mime().mime_multipart_ratio) < Number(b);
      case 'check_for_ascii_text_illegal':
        return Number(this.mime().mime_ascii_text_illegal ?? 0) > 0;
      case 'check_abundant_unicode_ratio':
        return Number(this.mime().mime_text_unicode_ratio ?? 0) >= Number(a);
      case 'check_base64_length':
        return within(
          Math.max(
            0,
            ...this.msg
              .find(/./, true)
              .flatMap((p) =>
                p.last('content-transfer-encoding').toLowerCase() === 'base64' ? p.lines.map((l) => l.length) : [],
              ),
          ),
          a,
          args[1],
        );
      case 'check_for_uppercase':
        return between(this.capitals(), a, b);
      case 'check_body_length':
        return this.msg.rawBody.length <= Number(a);
      case 'multipart_alternative_difference': {
        const { share } = this.wordsDiffer();
        return (Number(a) === 0 || share > Number(a)) && (b === 'undef' || share <= Number(b));
      }
      case 'multipart_alternative_difference_count': {
        const words = this.wordsDiffer();
        return words.html > Number(b) && words.text / words.html > Number(a);
      }
      case 'tvd_vertical_words': {
        const share = this.body
          .filter((l) => l.length > 5)
          .map((l) => {
            const spaces = l.split(' ').length - 1;
            return spaces >= l.length - spaces ? 100 : Math.floor((100 * spaces) / (l.length - spaces));
          });
        const most = Math.max(-1, ...share);
        return most >= Number(a) && most < (Number(b) >= 100 ? 101 : Number(b));
      }
      case 'image_count':
        return within(this.images().filter((i) => a === 'all' || i.kind === a).length, b, c);
      case 'pixel_coverage':
      case 'image_to_text_ratio': {
        const area = this.images().reduce((n, i) => n + (a === 'all' || i.kind === a ? i.area : 0), 0);
        if (name === 'pixel_coverage') return within(area, b, c);
        const ratio = this.body.join('').length / area;
        return area > 0 && ratio >= Number(b) && ratio < Number(c);
      }
      case 'check_freemail_from':
        return this.senders().some((m) => this.isFree(m));
      case 'check_freemail_header':
        return b && !re ? undefined : this.values(`${a}:addr`).some((m) => this.isFree(m) && (!re || re.test(m.toLowerCase())));
      case 'check_freemail_replyto': {
        const bulk =
          /(?:^(?:post|host|domain)master|^double-bounce|^(?:sentto|owner|return|(?:gr)?bounced?)-.+|-(?:request|bounces?|admin|owner)|\b(?:do[._-t]?)?no[._-t]?repl(?:y|ies)|.+=.+)@/i;
        if (bulk.test(this.one('EnvelopeFrom'))) return false;
        const lower = (n: string): string[] => this.values(n).map((m) => m.toLowerCase());
        const [froms, replies] = [lower('From:addr'), lower('Reply-To:addr')];
        const [freeFrom, freeReply] = [froms.some((m) => this.isFree(m)), replies.some((m) => this.isFree(m))];
        if (freeFrom && freeReply && !froms.some((m) => replies.includes(m))) return true;
        if (a === 'reply' ? (replies.length && !freeReply) || !freeFrom : !freeReply) return false;
        const answer = a === 'reply' && !freeReply ? froms : replies;
        return (this.mailsInText() ?? []).some((m) => answer.some((r) => r !== m));
      }
      case 'check_from_in_list':
        return this.inList(a, this.senders());
      case 'check_replyto_in_list':
        return this.inList(a, this.values('Reply-To:addr'));
      case 'check_uri_host_listed': {
        const wanted = this.set.hosts[a] ?? [];
        return [...this.links].some(
          ([uri, link]) =>
            !/^mailto:/i.test(uri) && [...link.hosts.keys()].some((h) => wanted.some((w) => h === w || h.endsWith(`.${w}`))),
        );
      }
      case 'short_url':
        return [...this.links].some(([uri, link]) => {
          const m = /^https?:\/\/(?:[^@/?#]*@)?([^/?#:]+)(?::\d+)?(.*?\w)?/i.exec(uri.replace(/\/?[#?].*/s, ''));
          if (!m || !link.hosts.size) return false;
          const host = ascii(m[1]!);
          const levels = host.split('.').length - 1;
          if (levels === 1 && !m[2]) return false;
          return this.short.has(host) || (levels === 2 && this.short.has(host.replace(/^www\.|^[^.]+(?=\.)/, '')));
        });
      case 'check_for_missing_to_header':
        return !this.one('To') && !this.one('Apparently-To');
      case 'check_for_to_in_subject': {
        const user = this.one('To:addr').replace(/@.*/s, '');
        if (!user || a !== 'user') return a === 'user' ? false : undefined;
        const u = user.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
        const subject = this.one('Subject').replace(/\n$/, '');
        return (
          new RegExp(`^(?:(?:re|fw):\\s*(?:\\w+\\s+)?${u}|${u}|,\\s*${u}[,:;!?-])$`, 'i').test(subject) ||
          new RegExp(`^${u}\\s*[,:;!?-](?:$|\\s)`).test(subject)
        );
      }
      case 'check_for_matching_env_and_hdr_from':
        return this.one('EnvelopeFrom:addr').toLowerCase() === from.toLowerCase();
      case 'check_equal_from_domains': {
        const last = (m: string): string => (/@([^@]*)$/.exec(m)?.[1] ?? '').replace(/^.+\.([^.]+\.[^.]+)$/, '$1').toLowerCase();
        const [x, y] = [last(from), last(this.one('EnvelopeFrom:addr'))];
        return Boolean(x && y && x !== y);
      }
      case 'check_ratware_envelope_from': {
        const m = /^([^@]+)@(.+)$/.exec(this.one('To:addr'));
        const sender = this.one('EnvelopeFrom:addr').toLowerCase();
        return Boolean(m && sender.includes(`${registered(m[2]!, this.domains)}.${m[1]!.toLowerCase()}@`));
      }
      case 'check_ratware_name_id': {
        const id = /<[A-Z]{28}\.([^>]+?)>/.exec(this.one('MESSAGEID'))?.[1];
        return Boolean(id && this.one('From').includes(`<${id}>`));
      }
      case 'check_outlook_message_id': {
        const token = /^<[0-9a-f]{4}([0-9a-f]{8})\$[0-9a-f]{8}\$[0-9a-f]{8}@/.exec(this.one('MESSAGEID'))?.[1];
        if (!token) return false;
        const off = (date: string): boolean =>
          Math.abs(parseInt(token, 16) - Math.trunc((readDate(date) ?? 0) * 0.0023283064365387 + 27111902.8329849)) >= 250;
        return off(this.one('Date')) && off(/\s.?\d+ \S\S\S \d+ \d+:\d+:\d+ \S+/.exec(this.one('Received'))?.[0] ?? '');
      }
      case 'check_illegal_chars': {
        const text = this.one(`${a}:raw`);
        const control = /[\x00-\x08\v\f\x0e-\x1f]/.test(text);
        if (!text.trim() || (/[\x80-\xff]/.test(text) && decode(text, 'utf-8') !== null && !control)) return false;
        let bad = text.match(/[\x00-\x08\v\f\x0e-\x1f\x7f-\xff]/g)?.length ?? 0;
        if (bad && a === 'Subject' && text.match(/[\xa2\xa3\xae]/g)?.length === 1) bad--;
        return bad / text.length >= Number(b) && bad >= Number(c);
      }
      case 'check_unresolved_template':
        return this.one('ALL')
          .split('\n')
          .some(
            (l) =>
              /%[A-Z][A-Z_-]/.test(l) &&
              !/^(?:X-VMS-To|X-UIDL|X-Face|To|Cc|From|Subject|References|In-Reply-To|(?:X-|Resent-|X-Original-)?Message-Id):/i.test(
                l,
              ),
          );
      case 'subject_is_all_caps': {
        const subject = this.one('Subject')
          .trim()
          .replace(/^(?:(?:Re|Fwd|Fw|Aw|Antwort|WG|SV|VB|VS|VL):\s*)+/i, '');
        if (!/\s/.test(subject) || subject.length < 10) return false;
        const charset = /=\?([^?]*)\?/.exec(this.one('Subject:raw'))?.[1];
        const only = subject.replace(/[^a-zA-Z]/g, '');
        return !(charset && FP_CHARSETS.test(charset)) && Boolean(only) && only === only.toUpperCase();
      }
      case 'sorted_recipients':
        return this.alike().sorted;
      case 'similar_recipients':
        return this.alike().similar >= Number(a) && (b === 'undef' || this.alike().similar < Number(b));
      default:
        return undefined;
    }
  }
}

function cut(text: string, limit: number, at: string[]): string {
  if (text.length <= limit) return text;
  const end = at.map((c) => text.indexOf(c, limit)).find((n) => n >= 0 && n - limit <= 1024);
  return text.slice(0, end === undefined ? limit : end + 1);
}

type Value = number | undefined;

/** Works out a rule made of others. Unknown parts only count when they decide the answer. */
function combine(text: string, value: (name: string) => Value): Value {
  const tokens = text.match(/\|\||&&|[<>=!]=|[<>!+\-*/()]|\d*\.\d+|\d+|\w+/g) ?? [];
  let at = 0;
  const steps: [string[], (a: number, b: number) => number][] = [
    [['==', '!='], () => 0],
    [['<', '>', '<=', '>='], () => 0],
    [['+', '-'], () => 0],
    [['*', '/'], () => 0],
  ];
  const act = (op: string, a: Value, b: Value): Value => {
    if (a === undefined || b === undefined) return undefined;
    switch (op) {
      case '==':
        return Number(a === b);
      case '!=':
        return Number(a !== b);
      case '<':
        return Number(a < b);
      case '>':
        return Number(a > b);
      case '<=':
        return Number(a <= b);
      case '>=':
        return Number(a >= b);
      case '+':
        return a + b;
      case '-':
        return a - b;
      case '*':
        return a * b;
      default:
        return b === 0 ? 0 : a / b;
    }
  };
  const single = (): Value => {
    const token = tokens[at++];
    if (token === '(') {
      const inner = either();
      at++;
      return inner;
    }
    if (token === '!') {
      const inner = single();
      return inner === undefined ? undefined : Number(!inner);
    }
    if (token === '-') {
      const inner = single();
      return inner === undefined ? undefined : -inner;
    }
    if (token === undefined) return undefined;
    return /^[\d.]/.test(token) ? Number(token) : value(token);
  };
  const level = (n: number): Value => {
    if (n === steps.length) return single();
    let left = level(n + 1);
    while (steps[n]![0].includes(tokens[at]!)) left = act(tokens[at++]!, left, level(n + 1));
    return left;
  };
  const both = (): Value => {
    let left = level(0);
    while (tokens[at] === '&&') {
      at++;
      const right = level(0);
      left = left === 0 || right === 0 ? 0 : left === undefined || right === undefined ? undefined : right;
    }
    return left;
  };
  const either = (): Value => {
    let left = both();
    while (tokens[at] === '||') {
      at++;
      const right = both();
      left = left ? left : right ? right : left === undefined || right === undefined ? undefined : right;
    }
    return left;
  };
  return either();
}

export type Checker = (source: string, sender?: string) => SpamReport & { all: Map<string, Value> };

/** Prepares the rules once. The answer checks one email after another. */
export function checker(set: RuleSet): Checker {
  const list = (text: string): Set<string> => new Set(text.split(' ').filter(Boolean));
  const expression = ([text, flags]: [string, string?], more = ''): RegExp | null => {
    try {
      return new RegExp(
        text.replace(/[\ue000-\uf8ff]/g, (c) => set.letters[c.charCodeAt(0) - 0xe000]!),
        (flags ?? '') + more,
      );
    } catch {
      // An older system may not know all of the notation. Such a rule is skipped and counted.
      return null;
    }
  };
  const domains: Domains = {
    tlds: list(set.tlds),
    tlds2: list(set.tlds2),
    tlds3: list(set.tlds3),
    redirects: set.redirects.flatMap((r) => expression(r) ?? []),
  };
  const finder = textFinder(domains);
  const byName = new Map(set.rules.map((r) => [r.name, r]));
  const compiled = new Map<Rule, RegExp | null>();
  const pattern = (rule: Rule): RegExp | null => {
    let re = compiled.get(rule);
    if (re === undefined) compiled.set(rule, (re = rule.re ? expression(rule.re, rule.many ? 'g' : '') : null));
    return re;
  };

  return (source, sender) => {
    const mail = new Mail(toBytes(source), sender === undefined ? undefined : toBytes(sender), set, domains, finder);
    const all = new Map<string, Value>();

    const search = (rule: Rule, texts: string[]): Value => {
      const re = pattern(rule);
      if (!re) return undefined;
      if (!rule.many) return Number(texts.some((t) => re.test(t)));
      let hits = 0;
      for (const text of texts) {
        re.lastIndex = 0;
        for (let m; hits < rule.many && (m = re.exec(text)); hits++) if (!m[0]) re.lastIndex++;
      }
      return hits;
    };

    const run = (rule: Rule): Value => {
      switch (rule.type) {
        case 'meta':
          return combine(rule.meta!, value);
        case 'test': {
          const answer = mail.test(rule, pattern(rule));
          return answer === undefined ? undefined : Number(answer);
        }
        case 'body':
          return search(rule, rule.part ? mail.body.slice(1) : mail.body);
        case 'rawbody':
          return search(rule, mail.raw);
        case 'uri':
          return search(rule, mail.uris);
        case 'full':
          return search(rule, [mail.msg.rawHeaders + mail.msg.rawBody]);
        case 'mimeheader': {
          const name = rule.head!.replace(/:raw$/, '');
          const texts = mail.msg.find(/./).map((p) => p.all(name, rule.head !== name).at(-1) ?? rule.unset ?? '');
          const found = search(rule, texts);
          return rule.not && found !== undefined ? Number(!found) : found;
        }
        case 'header': {
          const name = rule.head ?? rule.exists!;
          if (mail.travelled && /^x-spam-relays-|^ALL-/i.test(name)) return undefined;
          const values = mail.values(name);
          if (rule.exists) return Number(values.length > 0);
          const text = values.length ? values.join(values[0]!.endsWith('\n') ? '' : '\n') : (rule.unset ?? '');
          const found = search(rule, [text]);
          return rule.not && found !== undefined ? Number(!found) : found;
        }
        default:
          return undefined;
      }
    };

    const value = (name: string): Value => {
      if (all.has(name)) return all.get(name);
      const rule = byName.get(name);
      // A rule that needs itself has no answer, and a rule that is not here does not match.
      all.set(name, rule ? undefined : 0);
      if (rule) all.set(name, run(rule));
      return all.get(name);
    };

    const hits: SpamHit[] = [];
    let checked = 0;
    let skipped = 0;
    let score = 0;
    for (const rule of set.rules) {
      if (!rule.score) continue;
      const answer = value(rule.name);
      if (answer === undefined) skipped++;
      else checked++;
      if (!answer) continue;
      score += rule.score;
      hits.push({ name: rule.name, about: rule.about ?? '', score: rule.score, where: place(rule) });
    }
    hits.sort((a, b) => b.score - a.score || a.name.localeCompare(b.name));
    return { score: Math.round(score * 1000) / 1000, hits, checked, skipped, all };
  };
}

function place(rule: Rule): SpamHit['where'] {
  if (rule.type === 'header' || rule.type === 'mimeheader') return 'header';
  if (rule.type === 'uri') return 'link';
  if (rule.type === 'meta' || rule.type === 'test' || rule.type === 'full') return 'several';
  return 'text';
}
