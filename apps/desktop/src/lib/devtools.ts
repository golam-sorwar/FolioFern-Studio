/** Offline developer tools catalogue, pure local helpers, privacy maskers, and sandboxed worker dispatch. */
import { call } from '@/lib/bridge';
import { copyText } from '@/lib/clipboard';
import { compactJson, readJson, writeJson, type JsonNode } from '@/lib/exact_json';

export { lookRegex, testRegexBounded, type RegexMatchItem, type RegexResult } from '@/lib/regex';

export type DevToolId = 'structured' | 'codegen' | 'text' | 'utilities' | 'logs-env' | 'http-jwt' | 'design' | 'codes' | 'email';

export type DevToolCode = 'U01' | 'U02' | 'U03' | 'U04' | 'U05' | 'U06' | 'U07' | 'U08' | 'U09';

export interface DevToolExample {
  label: string;
  input: string;
  secondaryInput?: string;
  mode?: string;
}

export interface DevToolSpec {
  id: DevToolId;
  code: DevToolCode;
  title: string;
  category: string;
  summary: string;
  keywords: readonly string[];
  privacyBadge?: string;
  example: DevToolExample;
}

export const MASKED_SECRET = '•••••••• (masked)';
export const UNVERIFIED_JWT_BADGE = 'Unverified — signature not checked';

/** Sample unsigned demo token (alg: none) used only as a synthetic example payload. */
const EXAMPLE_JWT =
  'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.' +
  'eyJzdWIiOiJ1c2VyXzQyIiwibmFtZSI6IkFkYSBMb3ZlbGFjZSIsInJvbGUiOiJyZXZpZXdlciIsImlhdCI6MTczNTY4OTYwMCwiZXhwIjoxNzk4NzYxNjAwfQ.' +
  'synthetic_signature_not_checked';

const EXAMPLE_HAR = JSON.stringify(
  {
    log: {
      version: '1.2',
      entries: [
        {
          startedDateTime: '2026-01-15T10:20:30.000Z',
          time: 142,
          request: {
            method: 'POST',
            url: 'https://api.example.test/v1/orders?page=2&api_key=sk_live_example_998877',
            headers: [
              { name: 'Accept', value: 'application/json' },
              { name: 'Authorization', value: 'Bearer eyJhbGciOiJIUzI1NiJ9.example.sig' },
              { name: 'Cookie', value: 'session_id=sess_example_secret_123' },
            ],
            postData: {
              mimeType: 'application/json',
              text: '{"orderId":1042,"secretNote":"private"}',
            },
          },
          response: {
            status: 200,
            statusText: 'OK',
            headers: [
              { name: 'Content-Type', value: 'application/json' },
              { name: 'Set-Cookie', value: 'refresh_token=ref_example_secret_456; HttpOnly' },
            ],
            content: {
              size: 48,
              mimeType: 'application/json',
              text: '{"status":"accepted","token":"tok_hidden_body"}',
            },
          },
        },
      ],
    },
  },
  null,
  2,
);

export const DEV_TOOLS: readonly DevToolSpec[] = [
  {
    id: 'structured',
    code: 'U01',
    title: 'Structured Data',
    category: 'Data',
    summary: 'Format, minify, check and compare JSON on this computer.',
    keywords: ['json', 'format', 'minify', 'validate', 'compare', 'diff', 'u01'],
    example: {
      label: 'Sample JSON record',
      mode: 'format',
      input: '{"service":"quirehut","version":2,"offline":true,"actions":["format","minify","compare"]}',
      secondaryInput: '{"service":"quirehut","version":3,"offline":true,"actions":["format","compare"]}',
    },
  },
  {
    id: 'codegen',
    code: 'U02',
    title: 'Code from JSON',
    category: 'Code',
    summary: 'Generate TypeScript interfaces, Dart models, PHP classes, or SQL INSERT statements from records.',
    keywords: ['typescript', 'dart', 'php', 'sql', 'insert', 'model', 'codegen', 'u02'],
    example: {
      label: 'Sample invoice rows',
      mode: 'typescript',
      input: JSON.stringify(
        [
          { id: 101, customer: 'Northwind', amount: 249.5, paid: true },
          { id: 102, customer: 'Contoso', amount: 89.0, paid: false },
        ],
        null,
        2,
      ),
    },
  },
  {
    id: 'text',
    code: 'U03',
    title: 'Text & Encoding',
    category: 'Text',
    summary: 'Base64, URL and HTML entity text, Unicode code points, and sorting lines without repeats.',
    keywords: ['base64', 'url', 'html', 'entities', 'unicode', 'utf8', 'sort', 'dedup', 'escape', 'u03'],
    example: {
      label: 'Sample multilingual text',
      mode: 'base64-encode',
      input: 'QuireHut — offline tools & café 100% local',
    },
  },
  {
    id: 'utilities',
    code: 'U04',
    title: 'Dev Utilities',
    category: 'Utilities',
    summary: 'Regular expression tester, UUID v4 generator, Unix times, and a check of cron fields.',
    keywords: ['regex', 'uuid', 'unix', 'timestamp', 'cron', 'u04'],
    example: {
      label: 'Sample regex & text',
      mode: 'regex',
      input: 'INV-2026-0042 paid\nINV-2026-0043 pending\nINV-2026-0044 paid',
      secondaryInput: 'INV-(\\d{4})-(\\d{4})',
    },
  },
  {
    id: 'logs-env',
    code: 'U05',
    title: 'Logs & .env Compare',
    category: 'Diagnostics',
    summary: 'Filter log lines by level, and compare .env files with likely secrets masked by default.',
    keywords: ['log', 'logs', 'env', 'dotenv', 'compare', 'secrets', 'mask', 'u05'],
    privacyBadge: 'Likely secrets masked by default',
    example: {
      label: 'Sample .env files',
      mode: 'env-compare',
      input: 'APP_ENV=staging\nPORT=8080\nAPI_SECRET=staging_secret_value_111\nDATABASE_URL=postgres://user:pass@localhost/app',
      secondaryInput:
        'APP_ENV=production\nPORT=8080\nAPI_SECRET=prod_secret_value_999\nDATABASE_URL=postgres://user:pass@localhost/app\nFEATURE_OFFLINE=true',
    },
  },
  {
    id: 'http-jwt',
    code: 'U06',
    title: 'HAR & JWT Inspector',
    category: 'Network',
    summary:
      'Inspect local HAR captures with sensitive fields masked by default and decode JWT claims locally without signature verification. Check paths and custom fields before sharing.',
    keywords: ['har', 'http', 'jwt', 'token', 'claims', 'headers', 'cookies', 'bearer', 'unverified', 'u06'],
    privacyBadge: UNVERIFIED_JWT_BADGE,
    example: {
      label: 'Sample JWT & HAR',
      mode: 'jwt',
      input: EXAMPLE_JWT,
      secondaryInput: EXAMPLE_HAR,
    },
  },
  {
    id: 'design',
    code: 'U07',
    title: 'Design & Web Helpers',
    category: 'Design',
    summary:
      'WCAG colour contrast, CSS gradients and units, a sandboxed HTML preview, and removing scripts and remote links from HTML or SVG.',
    keywords: [
      'svg',
      'wcag',
      'contrast',
      'color',
      'colour',
      'gradient',
      'css',
      'units',
      'rem',
      'px',
      'html',
      'render',
      'preview',
      'u07',
    ],
    privacyBadge: 'Inert preview — scripts & remote resources blocked',
    example: {
      label: 'Sample HTML snippet',
      mode: 'contrast',
      input:
        '<div class="card"><h3>Offline card</h3><p>Safe text only.</p><script>alert("blocked")</script><img src="https://example.test/pixel.png" onerror="alert(1)"></div>',
    },
  },
  {
    id: 'email',
    code: 'U09',
    title: 'Email Sandbox',
    category: 'Email',
    summary:
      'Capture, inspect and test local email over SMTP without delivering anything to real recipients. Multiple projects, failure simulations, REST API and CLI.',
    keywords: [
      'email',
      'sandbox',
      'smtp',
      'mail',
      'testing',
      'mail testing',
      'email testing',
      'local mail',
      'mail catcher',
      'mailpit',
      'mailhog',
      'mailtrap',
      'email preview',
      'inbox',
      'otp',
      'verification code',
      'eml',
      'u09',
    ],
    privacyBadge: 'Local only — never delivers',
    example: {
      label: 'Local Email Sandbox',
      mode: 'inbox',
      input: '',
    },
  },
  {
    id: 'codes',
    code: 'U08',
    title: 'QR & Barcodes',
    category: 'Codes',
    summary: 'Make QR codes for links, Wi-Fi and contacts, and EAN-13 or Code 128 barcodes, to save as SVG or PNG.',
    keywords: ['qr', 'barcode', 'ean', 'ean-13', 'code128', 'code 128', 'wifi', 'vcard', 'url', 'check digit', 'u08'],
    privacyBadge: 'Preview only — links & Wi-Fi never opened automatically',
    example: {
      label: 'Sample EAN-13',
      mode: 'ean13',
      input: '4006381333931',
    },
  },
];

export function devToolById(id: DevToolId): DevToolSpec {
  return DEV_TOOLS.find((t) => t.id === id) ?? DEV_TOOLS[0]!;
}

/** Filters the developer tool catalogue by query tokens across id, code, title, category, summary, and keywords. */
export function searchDevTools(query: string): DevToolSpec[] {
  const normalized = query.trim().toLowerCase();
  if (!normalized) return [...DEV_TOOLS];
  const tokens = normalized.split(/\s+/).filter(Boolean);
  return DEV_TOOLS.filter((tool) => {
    const haystack = [tool.id, tool.code, tool.title, tool.category, tool.summary, ...tool.keywords].join(' ').toLowerCase();
    return tokens.every((tok) => haystack.includes(tok));
  });
}

/* ─────────────────────────── Bridge invocation ─────────────────────────── */

/** Runs a sandboxed developer tool operation in the worker via the broker's runTool command. */
export async function invokeDevTool<T = unknown>(
  kind: string,
  params: Record<string, unknown>,
  handles: string[] = [],
  saveGrant?: string,
): Promise<T> {
  return (await call('runTool', {
    kind,
    handles,
    params,
    ...(saveGrant ? { saveGrant } : {}),
  })) as T;
}

/* ─────────────────────────── Explicit clipboard ─────────────────────────── */

export interface CopyResult {
  ok: boolean;
  reason?: string;
}

/**
 * Copies text to the local clipboard ONLY when explicitly triggered by a user click or key action.
 * Refuses programmatic or automatic calls and keeps no clipboard history.
 */
export async function copyToClipboard(text: string, userInitiated: boolean): Promise<CopyResult> {
  if (!userInitiated) {
    return { ok: false, reason: 'Clipboard copy requires explicit user action.' };
  }
  if (!text) {
    return { ok: false, reason: 'Nothing to copy.' };
  }
  const ok = await copyText(text);
  return ok ? { ok: true } : { ok: false, reason: 'Clipboard unavailable.' };
}

/* ─────────────────────────── U07: WCAG contrast ─────────────────────────── */

export interface RgbColor {
  r: number;
  g: number;
  b: number;
}

export interface ContrastResult {
  ratio: number;
  aaNormal: boolean;
  aaLarge: boolean;
  aaaNormal: boolean;
  aaaLarge: boolean;
  foreground: string;
  background: string;
}

export function parseHexColor(raw: string): RgbColor | null {
  const clean = raw.trim().replace(/^#/, '');
  if (/^[0-9a-fA-F]{3}$/.test(clean)) {
    const r = parseInt(clean.charAt(0) + clean.charAt(0), 16);
    const g = parseInt(clean.charAt(1) + clean.charAt(1), 16);
    const b = parseInt(clean.charAt(2) + clean.charAt(2), 16);
    return { r, g, b };
  }
  if (/^[0-9a-fA-F]{6}$/.test(clean)) {
    const r = parseInt(clean.slice(0, 2), 16);
    const g = parseInt(clean.slice(2, 4), 16);
    const b = parseInt(clean.slice(4, 6), 16);
    return { r, g, b };
  }
  return null;
}

export function normalizeHex(raw: string): string | null {
  const rgb = parseHexColor(raw);
  if (!rgb) return null;
  const toHex = (n: number) => n.toString(16).padStart(2, '0');
  return `#${toHex(rgb.r)}${toHex(rgb.g)}${toHex(rgb.b)}`;
}

function linearizeChannel(channel8: number): number {
  const s = channel8 / 255;
  return s <= 0.04045 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
}

export function relativeLuminance(rgb: RgbColor): number {
  return 0.2126 * linearizeChannel(rgb.r) + 0.7152 * linearizeChannel(rgb.g) + 0.0722 * linearizeChannel(rgb.b);
}

export function wcagContrast(foreground: string, background: string): ContrastResult | null {
  const fg = parseHexColor(foreground);
  const bg = parseHexColor(background);
  if (!fg || !bg) return null;
  const l1 = relativeLuminance(fg);
  const l2 = relativeLuminance(bg);
  const lighter = Math.max(l1, l2);
  const darker = Math.min(l1, l2);
  const ratio = Number(((lighter + 0.05) / (darker + 0.05)).toFixed(2));
  return {
    ratio,
    aaNormal: ratio >= 4.5,
    aaLarge: ratio >= 3.0,
    aaaNormal: ratio >= 7.0,
    aaaLarge: ratio >= 4.5,
    foreground: normalizeHex(foreground) ?? foreground,
    background: normalizeHex(background) ?? background,
  };
}

/* ─────────────────────────── U07: CSS units & gradients ─────────────────────────── */

export type CssUnit = 'px' | 'rem' | 'em' | 'pt' | 'vw' | 'vh';

export interface CssUnitContext {
  rootPx?: number;
  parentPx?: number;
  viewportWidth?: number;
  viewportHeight?: number;
}

function positiveOr(value: number | undefined, fallback: number): number {
  return typeof value === 'number' && Number.isFinite(value) && value > 0 ? value : fallback;
}

export function convertCssUnit(value: number, from: CssUnit, to: CssUnit, ctx: CssUnitContext = {}): number {
  if (!Number.isFinite(value)) return 0;
  const rootPx = positiveOr(ctx.rootPx, 16);
  const parentPx = positiveOr(ctx.parentPx, 16);
  const vwPx = positiveOr(ctx.viewportWidth, 1440) / 100;
  const vhPx = positiveOr(ctx.viewportHeight, 900) / 100;

  let px: number;
  switch (from) {
    case 'px':
      px = value;
      break;
    case 'rem':
      px = value * rootPx;
      break;
    case 'em':
      px = value * parentPx;
      break;
    case 'pt':
      px = (value * 96) / 72;
      break;
    case 'vw':
      px = value * vwPx;
      break;
    case 'vh':
      px = value * vhPx;
      break;
  }

  let out: number;
  switch (to) {
    case 'px':
      out = px;
      break;
    case 'rem':
      out = px / rootPx;
      break;
    case 'em':
      out = px / parentPx;
      break;
    case 'pt':
      out = (px * 72) / 96;
      break;
    case 'vw':
      out = px / vwPx;
      break;
    case 'vh':
      out = px / vhPx;
      break;
  }
  return Number(out.toFixed(4));
}

export function convertCssUnitsAll(value: number, from: CssUnit, ctx: CssUnitContext = {}): Record<CssUnit, number> {
  return {
    px: convertCssUnit(value, from, 'px', ctx),
    rem: convertCssUnit(value, from, 'rem', ctx),
    em: convertCssUnit(value, from, 'em', ctx),
    pt: convertCssUnit(value, from, 'pt', ctx),
    vw: convertCssUnit(value, from, 'vw', ctx),
    vh: convertCssUnit(value, from, 'vh', ctx),
  };
}

export type GradientType = 'linear' | 'radial' | 'conic';

export interface GradientStop {
  color: string;
  position: number;
}

export interface GradientOptions {
  type: GradientType;
  angle?: number;
  stops: GradientStop[];
}

export function buildCssGradient(options: GradientOptions): string {
  const safeStops = (
    options.stops.length >= 2
      ? options.stops
      : [
          { color: '#0d5c36', position: 0 },
          { color: '#4ed98a', position: 100 },
        ]
  )
    .map((stop) => {
      const color = normalizeHex(stop.color) ?? '#0d5c36';
      const pos = Math.max(0, Math.min(100, Math.round(Number.isFinite(stop.position) ? stop.position : 0)));
      return `${color} ${pos}%`;
    })
    .join(', ');

  const angle = Math.round(Number.isFinite(options.angle) ? (options.angle ?? 135) : 135);
  switch (options.type) {
    case 'radial':
      return `radial-gradient(circle, ${safeStops})`;
    case 'conic':
      return `conic-gradient(from ${angle}deg, ${safeStops})`;
    case 'linear':
      return `linear-gradient(${angle}deg, ${safeStops})`;
  }
}

/* ─────────────────────────── U07: Inert HTML / SVG sanitizer ─────────────────────────── */

export interface InertSanitizeResult {
  html: string;
  blockedScripts: number;
  blockedEvents: number;
  blockedRemoteRefs: number;
  blockedDangerousTags: number;
}

function decodeHtmlEntitiesLoose(text: string): string {
  const named: Record<string, string> = {
    amp: '&',
    lt: '<',
    gt: '>',
    quot: '"',
    apos: "'",
    nbsp: ' ',
    colon: ':',
    tab: '\t',
    newline: '\n',
  };
  return text.replace(/&(#x[0-9a-f]+|#\d+|[a-z]+);?/gi, (full, body: string) => {
    const lower = body.toLowerCase();
    if (lower.startsWith('#x')) {
      const code = Number.parseInt(lower.slice(2), 16);
      return Number.isFinite(code) && code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : full;
    }
    if (lower.startsWith('#')) {
      const code = Number.parseInt(lower.slice(1), 10);
      return Number.isFinite(code) && code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : full;
    }
    return full.endsWith(';') ? (named[lower] ?? full) : full;
  });
}

function isBlockedAttrUrl(rawValue: string): boolean {
  const decoded = decodeHtmlEntitiesLoose(rawValue);
  const compact = decoded.replace(/[\u0000-\u0020\u007f]+/g, '');
  if (/^(?:https?:|[\\/]{2}|wss?:|file:|ftp:|javascript:|vbscript:)/i.test(compact)) return true;
  if (/^data:/i.test(compact) && !/^data:image\/(?:png|jpe?g|gif|webp|avif|bmp);/i.test(compact)) return true;
  return false;
}

/**
 * Strips scripts, active tags, inline event handlers, javascript: URIs, and remote URLs
 * so HTML/SVG previews remain strictly inert and offline.
 */
export function sanitizeInertMarkup(raw: string): InertSanitizeResult {
  const bounded = raw.slice(0, 128_000);
  let blockedScripts = 0;
  let blockedEvents = 0;
  let blockedRemoteRefs = 0;
  let blockedDangerousTags = 0;

  let html = bounded.replace(/<script\b[^>]*>[\s\S]*?<\/script\s*>/gi, () => {
    blockedScripts += 1;
    return '';
  });
  html = html.replace(/<script\b[^>]*\/?>/gi, () => {
    blockedScripts += 1;
    return '';
  });

  html = html.replace(
    /<(iframe|object|embed|foreignObject|applet|audio|video|source|link|meta|base)\b[^>]*>[\s\S]*?<\/\1\s*>/gi,
    () => {
      blockedDangerousTags += 1;
      return '';
    },
  );
  html = html.replace(/<(iframe|object|embed|foreignObject|applet|audio|video|source|link|meta|base)\b[^>]*\/?>/gi, () => {
    blockedDangerousTags += 1;
    return '';
  });

  // Sanitize attributes inside HTML/SVG open tags, including slash-separated forms like <svg/onload=...>.
  html = html.replace(/<[a-z][a-z0-9:-]*(?=[\s/>])(?:[^>"']|"[^"]*"|'[^']*')*>/gi, (tag) => {
    let clean = tag.replace(/[\s/]+on[a-z]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)/gi, () => {
      blockedEvents += 1;
      return '';
    });
    clean = clean.replace(
      /([\s/]+)(src|href|xlink:href|action|formaction|poster|srcset|background|dynsrc|lowsrc|ping)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/gi,
      (match, _sep: string, attr: string, d: string | undefined, s: string | undefined, u: string | undefined) => {
        const value = (d ?? s ?? u ?? '').trim();
        const urls =
          attr.toLowerCase() === 'srcset' ? value.split(',') : attr.toLowerCase() === 'ping' ? value.split(/\s+/) : [value];
        if (urls.some(isBlockedAttrUrl)) {
          blockedRemoteRefs += 1;
          return ` data-blocked-${attr.toLowerCase()}="blocked"`;
        }
        return match;
      },
    );
    return clean;
  });

  // Block remote CSS url(...) references.
  html = html.replace(/url\(\s*(['"]?)([^)]+?)\1\s*\)/gi, (match, _quote: string, inner: string) => {
    if (isBlockedAttrUrl(inner.trim())) {
      blockedRemoteRefs += 1;
      return 'none';
    }
    return match;
  });

  return { html, blockedScripts, blockedEvents, blockedRemoteRefs, blockedDangerousTags };
}

export function hasUnsafeMarkup(raw: string): boolean {
  const res = sanitizeInertMarkup(raw);
  return res.blockedScripts > 0 || res.blockedEvents > 0 || res.blockedRemoteRefs > 0 || res.blockedDangerousTags > 0;
}

const HTML_PREVIEW_CSP =
  "default-src 'none'; img-src data:; style-src 'unsafe-inline'; font-src data:; form-action 'none'; base-uri 'none'";

/** Wraps already sanitized markup in an offline document for a sandboxed preview frame. */
export function htmlPreviewDocument(sanitizedHtml: string): string {
  const meta = `<meta http-equiv="Content-Security-Policy" content="${HTML_PREVIEW_CSP}">`;
  if (/<\s*head\b[^>]*>/i.test(sanitizedHtml)) {
    return sanitizedHtml.replace(/<\s*head\b[^>]*>/i, (head) => `${head}${meta}`);
  }
  if (/<\s*html\b[^>]*>/i.test(sanitizedHtml)) {
    return sanitizedHtml.replace(/<\s*html\b[^>]*>/i, (html) => `${html}<head>${meta}</head>`);
  }
  return `<!doctype html><html><head><meta charset="utf-8">${meta}</head><body>${sanitizedHtml}</body></html>`;
}

function decodeHtmlEntities(text: string): string {
  const named: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: ' ' };
  return text.replace(/&(#x[0-9a-f]+|#\d+|[a-z]+);/gi, (full, body: string) => {
    const lower = body.toLowerCase();
    if (lower.startsWith('#x')) {
      const code = Number.parseInt(lower.slice(2), 16);
      return Number.isFinite(code) && code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : full;
    }
    if (lower.startsWith('#')) {
      const code = Number.parseInt(lower.slice(1), 10);
      return Number.isFinite(code) && code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : full;
    }
    return named[lower] ?? full;
  });
}

/** Visible words of sanitized HTML, with scripts, styles and tags removed. */
export function htmlTextContent(html: string): string {
  const bare = html
    .replace(/<(head|title|script|style|noscript|template)\b[^>]*>[\s\S]*?<\/\1\s*>/gi, ' ')
    .replace(/<!--[\s\S]*?-->/g, ' ')
    .replace(/<[^>]*>/g, ' ');
  return decodeHtmlEntities(bare).replace(/\s+/g, ' ').trim();
}

export interface HtmlFacts {
  characters: number;
  sanitizedCharacters: number;
  textCharacters: number;
  title: string;
  language: string;
  headings: number;
  links: number;
  images: number;
  imagesWithoutAlt: number;
  forms: number;
  tables: number;
  styles: number;
}

/** Local structure counts for the Tech Info view. */
export function htmlFacts(raw: string, sanitized = sanitizeInertMarkup(raw).html): HtmlFacts {
  const titleRaw = /<title\b[^>]*>([\s\S]*?)<\/title\s*>/i.exec(raw)?.[1] ?? '';
  const langMatch = /<html\b[^>]*\blang\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/i.exec(raw);
  return {
    characters: raw.length,
    sanitizedCharacters: sanitized.length,
    textCharacters: htmlTextContent(sanitized).length,
    title: decodeHtmlEntities(titleRaw.replace(/<[^>]*>/g, ' '))
      .replace(/\s+/g, ' ')
      .trim(),
    language: (langMatch?.[1] ?? langMatch?.[2] ?? langMatch?.[3] ?? '').trim(),
    headings: (sanitized.match(/<h[1-6]\b/gi) ?? []).length,
    links: (sanitized.match(/<a\b[^>]*\bhref\s*=/gi) ?? []).length,
    images: (sanitized.match(/<img\b/gi) ?? []).length,
    imagesWithoutAlt: (sanitized.match(/<img\b(?![^>]*\balt\s*=)[^>]*>/gi) ?? []).length,
    forms: (sanitized.match(/<form\b/gi) ?? []).length,
    tables: (sanitized.match(/<table\b/gi) ?? []).length,
    styles: (sanitized.match(/<style\b/gi) ?? []).length + (sanitized.match(/\sstyle\s*=/gi) ?? []).length,
  };
}

/** What the HTML Check view reports about the input before it is rendered. */
export function htmlCheckIssues(raw: string): string[] {
  if (!raw.trim()) return [];
  const sanitized = sanitizeInertMarkup(raw);
  const facts = htmlFacts(raw, sanitized.html);
  const out: string[] = [];
  const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
  if (sanitized.blockedScripts) out.push(`${plural(sanitized.blockedScripts, 'script', 'scripts')} removed`);
  if (sanitized.blockedEvents) out.push(`${plural(sanitized.blockedEvents, 'event handler', 'event handlers')} removed`);
  if (sanitized.blockedRemoteRefs)
    out.push(`${plural(sanitized.blockedRemoteRefs, 'remote or active reference', 'remote or active references')} removed`);
  if (sanitized.blockedDangerousTags) out.push(`${plural(sanitized.blockedDangerousTags, 'active tag', 'active tags')} removed`);
  if (facts.imagesWithoutAlt) out.push(`${plural(facts.imagesWithoutAlt, 'picture', 'pictures')} without alt text`);
  if (facts.forms) out.push(`${plural(facts.forms, 'form', 'forms')} cannot be submitted in the preview`);
  if (/<html\b/i.test(raw) && !facts.title) out.push('No title element');
  if (!out.length) out.push('No problems found by these checks');
  return out;
}

export interface EmailHeader {
  name: string;
  value: string;
}

export interface EmailSource {
  headers: EmailHeader[];
  body: string;
}

/** Splits an email source into its headers and body; plain HTML snippets have no headers. */
export function splitEmailSource(raw: string): EmailSource {
  const normalized = raw.replace(/\r\n/g, '\n');
  const blank = normalized.indexOf('\n\n');
  if (blank < 0) return { headers: [], body: raw };
  const head = normalized.slice(0, blank);
  const lines = head.split('\n');
  if (!head || /<\/?[a-z][\w-]*(?:\s[^>]*)?>/i.test(head)) return { headers: [], body: raw };
  if (!lines.every((line) => /^[ \t]/.test(line) || /^[A-Za-z][A-Za-z0-9-]*:\s?/.test(line))) return { headers: [], body: raw };
  const headers: EmailHeader[] = [];
  for (const line of lines) {
    if (/^[ \t]/.test(line) && headers.length) {
      headers[headers.length - 1]!.value += ' ' + line.trim();
      continue;
    }
    const match = /^([A-Za-z][A-Za-z0-9-]*):\s?(.*)$/.exec(line);
    if (match) headers.push({ name: match[1]!, value: match[2]! });
  }
  if (!headers.length) return { headers: [], body: raw };
  return { headers, body: normalized.slice(blank + 2) };
}

function lineNumbersOf(html: string, pattern: RegExp): number[] {
  const re = new RegExp(pattern.source, pattern.flags.includes('g') ? pattern.flags : `${pattern.flags}g`);
  const lines: number[] = [];
  let match: RegExpExecArray | null;
  let guard = 0;
  while ((match = re.exec(html)) && guard++ < 1000) {
    const line = html.slice(0, match.index).split('\n').length;
    if (!lines.includes(line)) lines.push(line);
    if (lines.length >= 20) break;
    if (match[0].length === 0) re.lastIndex += 1;
  }
  return lines;
}

export interface HtmlCheckFeature {
  name: string;
  status: 'blocked' | 'review' | 'info';
  detail: string;
  lines: number[];
}

export interface HtmlCheckReport {
  issues: string[];
  features: HtmlCheckFeature[];
  warnings: number;
  score: number;
}

/** Feature scan for the HTML Check view, with local-only scoring. */
export function htmlCheckReport(raw: string): HtmlCheckReport {
  const issues = htmlCheckIssues(raw);
  if (!raw.trim()) return { issues, features: [], warnings: 0, score: 100 };
  const rules: Array<Omit<HtmlCheckFeature, 'lines'> & { pattern: RegExp }> = [
    { name: 'Script tag', pattern: /<script\b/gi, status: 'blocked', detail: 'Removed before preview' },
    { name: 'Inline event handler', pattern: /[\s/]on[a-z]+\s*=/gi, status: 'blocked', detail: 'Removed before preview' },
    {
      name: 'Remote or active URL',
      pattern:
        /[\s/](?:src|href|xlink:href|action|formaction|poster|srcset|background|dynsrc|lowsrc|ping)\s*=\s*(?:"|')?(?:https?:|\/\/|javascript:|vbscript:|data:\s*text\/html)/gi,
      status: 'blocked',
      detail: 'Blocked before preview',
    },
    {
      name: 'Picture without alt text',
      pattern: /<img\b(?![^>]*\balt\s*=)[^>]*>/gi,
      status: 'review',
      detail: 'Add alt text',
    },
    { name: 'Form element', pattern: /<form\b/gi, status: 'review', detail: 'Cannot be submitted in the preview' },
    { name: 'Style element', pattern: /<style\b/gi, status: 'review', detail: 'Some mail clients remove style blocks' },
    {
      name: 'Flex layout',
      pattern: /display\s*:\s*(?:inline-)?flex\b/gi,
      status: 'review',
      detail: 'Not supported by many mail clients',
    },
    {
      name: 'Grid layout',
      pattern: /display\s*:\s*(?:inline-)?grid\b/gi,
      status: 'review',
      detail: 'Not supported by many mail clients',
    },
    {
      name: 'Fixed or sticky position',
      pattern: /position\s*:\s*(?:fixed|sticky)\b/gi,
      status: 'review',
      detail: 'Can be ignored by mail clients',
    },
    { name: '@media query', pattern: /@media\b/gi, status: 'info', detail: 'Check the mobile, tablet and desktop widths' },
    {
      name: 'Background image',
      pattern: /background(?:-image)?\s*:[^;"']*(?:url\(|gradient\()/gi,
      status: 'info',
      detail: 'Background images can be blocked',
    },
    { name: 'Inline style attribute', pattern: /\sstyle\s*=/gi, status: 'info', detail: 'Kept in the preview' },
    { name: 'Table layout', pattern: /<table\b/gi, status: 'info', detail: 'Tables stay usable in mail clients' },
    { name: 'Role attribute', pattern: /\srole\s*=/gi, status: 'info', detail: 'Some clients ignore ARIA roles' },
    { name: 'Lang attribute', pattern: /\slang\s*=/gi, status: 'info', detail: 'Some clients ignore the language' },
    {
      name: 'Class selector',
      pattern: /\.[a-z][\w-]*\s*(?:,[^{]*)?\{/gi,
      status: 'info',
      detail: 'Some clients rewrite class names',
    },
  ];
  const features = rules
    .map(({ pattern, ...rule }) => ({ ...rule, lines: lineNumbersOf(raw, pattern) }))
    .filter((feature) => feature.lines.length > 0);
  const warnings = features.filter((feature) => feature.status !== 'info').length;
  const penalties = features.reduce(
    (total, feature) => total + (feature.status === 'blocked' ? 2 : feature.status === 'review' ? 1 : 0),
    0,
  );
  return { issues, features, warnings, score: Math.max(0, 100 - penalties * 8) };
}

export interface SpamRuleFinding {
  points: number;
  rule: string;
  description: string;
}

export interface SpamReport {
  score: number;
  max: number;
  summary: string;
  findings: SpamRuleFinding[];
  domains: string[];
}

/** Local word, link and structure checks for Spam Analysis, with no promised score. */
export function spamReport(raw: string): SpamReport {
  if (!raw.trim()) return { score: 0, max: 5, summary: '', findings: [], domains: [] };
  const sanitized = sanitizeInertMarkup(raw);
  const text = htmlTextContent(sanitized.html);
  const facts = htmlFacts(raw, sanitized.html);
  const findings: SpamRuleFinding[] = [{ points: 0, rule: 'HTML_MESSAGE', description: 'BODY: HTML content included' }];
  const suspicious = [
    ...new Set(
      (
        text.match(
          /\b(?:free|urgent|act now|winner|congratulations|guarantee|limited time|click here|verify your account|account suspended|risk-free)\b/gi,
        ) ?? []
      ).map((word) => word.toLowerCase()),
    ),
  ];
  if (suspicious.length)
    findings.push({
      points: Math.min(2, suspicious.length * 0.5),
      rule: 'WORDS_TO_REVIEW',
      description: `Contains: ${suspicious.join(', ')}`,
    });
  if (!text && facts.images > 0)
    findings.push({ points: 1.5, rule: 'PICTURE_ONLY', description: 'Pictures without visible text are hard to check' });
  if (!/unsubscribe/i.test(raw)) findings.push({ points: 0.5, rule: 'NO_UNSUBSCRIBE', description: 'No unsubscribe text found' });
  const caps = (text.match(/\b[A-Z]{4,}\b/g) ?? []).length;
  if (caps >= 3) findings.push({ points: 0.5, rule: 'CAPITAL_WORDS', description: `${caps} words written in capitals` });
  if (facts.forms)
    findings.push({
      points: 1,
      rule: 'FORM_IN_MESSAGE',
      description: `${facts.forms} form${facts.forms === 1 ? '' : 's'} cannot be submitted in the preview`,
    });
  if (facts.imagesWithoutAlt)
    findings.push({
      points: 0.5,
      rule: 'MISSING_ALT_TEXT',
      description: `${facts.imagesWithoutAlt} picture${facts.imagesWithoutAlt === 1 ? '' : 's'} without alt text`,
    });
  const score = Math.min(5, Math.round(findings.reduce((total, row) => total + row.points, 0) * 10) / 10);
  const summary =
    score <= 0.5
      ? 'Few warning signs found'
      : score <= 1.5
        ? 'Some things to review'
        : score <= 3
          ? 'Several warning signs'
          : 'Many warning signs';
  const domains = [
    ...new Set(
      (raw.match(/https?:\/\/[^\s"'<>)]+/gi) ?? [])
        .map((url) => {
          try {
            return new URL(url).hostname.replace(/^www\./, '');
          } catch {
            return '';
          }
        })
        .filter(Boolean),
    ),
  ].slice(0, 8);
  return { score, max: 5, summary, findings, domains };
}

/* ─────────────────────────── U05: .env secret masking & diff ─────────────────────────── */

function keyWords(name: string): string[] {
  const trimmed = name.trim();
  const out: string[] = [];
  let word = '';
  for (let i = 0; i < trimmed.length; i += 1) {
    const c = trimmed[i]!;
    if (!/[A-Za-z0-9]/.test(c)) {
      if (word) {
        out.push(word.toLowerCase());
        word = '';
      }
      continue;
    }
    const prev = i > 0 ? trimmed[i - 1]! : '';
    const next = trimmed[i + 1];
    const boundary =
      word.length > 0 &&
      ((/[a-z0-9]/.test(prev) && /[A-Z]/.test(c)) ||
        (/[A-Z]/.test(c) && !!next && /[a-z]/.test(next) && /[A-Z]/.test(prev) && /[A-Z]/.test(word)));
    if (boundary) {
      out.push(word.toLowerCase());
      word = '';
    }
    word += c;
  }
  if (word) out.push(word.toLowerCase());
  return out;
}

const SECRET_KEY_WORDS = new Set([
  'pw',
  'pgpass',
  'passphrase',
  'pat',
  'seed',
  'mnemonic',
  'license',
  'basic',
  'totp',
  'mfa',
  'tan',
  'ticket',
  'rlkey',
  'pass',
  'passwd',
  'password',
  'pwd',
  'key',
  'keys',
  'secret',
  'secrets',
  'token',
  'tokens',
  'auth',
  'authorization',
  'cookie',
  'cookies',
  'apikey',
  'accesskey',
  'privatekey',
  'secretkey',
  'masterkey',
  'signing',
  'encryption',
  'cert',
  'certificate',
  'dsn',
  'credential',
  'credentials',
  'session',
  'sid',
  'sig',
  'signature',
  'bearer',
  'jwt',
  'csrf',
  'xsrf',
  'nonce',
  'saml',
  'assertion',
  'codeverifier',
  'clientcert',
  'webhook',
  'webhooks',
  'salt',
  'otp',
  'pin',
  'passcode',
  'magic',
  'state',
  'relaystate',
  'code',
  'reset',
  'recovery',
  'activation',
  'verify',
  'verification',
  'invite',
  'invitation',
  'unlock',
  'confirm',
  'confirmation',
  'api',
  'databaseurl',
  'connectionstring',
]);
const SECRET_KEY_PARTS = [
  'token',
  'secret',
  'passw',
  'auth',
  'cookie',
  'apikey',
  'accesskey',
  'privatekey',
  'clientcert',
  'csrf',
  'xsrf',
  'nonce',
  'saml',
  'assertion',
  'codeverifier',
  'credential',
  'session',
  'signature',
  'bearer',
  'jwt',
  'webhook',
  'signing',
  'encryption',
  'cert',
  'databaseurl',
  'connectionstring',
  'passcode',
  'recovery',
  'activation',
  'verification',
  'invitation',
  'relaystate',
];

function keySensitive(name: string): boolean {
  const lower = name.trim().toLowerCase();
  if (!lower || ['author', 'authors', 'authority'].includes(lower)) return false;
  if (/^(?:country[_-]?code|api[_-]?(?:url|version)|x-api-(?:url|version)|session[_-]?lifetime)$/i.test(lower)) return false;
  if (keyWords(name).some((w) => SECRET_KEY_WORDS.has(w))) return true;
  if (lower.startsWith('author')) return false;
  const compact = lower.replace(/[^a-z0-9]/g, '');
  return SECRET_KEY_PARTS.some((p) => compact.includes(p));
}

export function isSecretEnvKey(key: string): boolean {
  return keySensitive(key);
}

const JWT_RE = /eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]*/;
const KNOWN_TOKEN_RE =
  /(?:sk_(?:live|test)_|sk-proj-|sk-[A-Za-z0-9_-]{16,}|rk_(?:live|test)_|gh[pousr]_|github_pat_|glpat-|xox[baprs]-|dop_v1_|npm_|pypi-|hf_)[A-Za-z0-9_./+=-]{4,}|(?:AKIA|ASIA)[A-Z0-9]{12,}|AIza[A-Za-z0-9_-]{16,}|ya29\.[A-Za-z0-9_-]{8,}|SG\.[A-Za-z0-9_-]{8,}/;
const PEM_BLOCK_RE = /-----BEGIN [A-Z ]+-----[\s\S]*?-----END [A-Z ]+-----/;
const AUTH_SCHEME_RE = /^(?:bearer|basic|token|apikey|api-key|digest|negotiate|hmac|oauth)\s+\S/i;
const PROSE_SECRET_RE =
  /\b((?:(?:api|access|private|secret|master|signing|encryption|client|auth|session|refresh|reset|verification|recovery|bearer)\s+)?(?:password|passwd|passcode|passphrase|secret|token|apikey|key|credential|cookie|session|otp|totp|mfa|ticket|pin|jwt))\b(\s+(?:is|was)\s+|\s*[:=]\s*)("[^"]*"|'[^']*'|[^\s&;,<>()"']+)/gi;

const BENIGN_PROSE_STATUS_WORDS = new Set([
  'required',
  'invalid',
  'expired',
  'missing',
  'empty',
  'incorrect',
  'wrong',
  'valid',
  'set',
  'unset',
  'masked',
  'redacted',
  'hidden',
  'changed',
  'updated',
  'reset',
  'not',
  'too',
  'none',
  'null',
  'true',
  'false',
  'ok',
  'enabled',
  'disabled',
  'accepted',
  'rejected',
  'denied',
  'granted',
  'verified',
  'unverified',
  'checked',
  'unchecked',
  'unknown',
]);

function proseValueIsBenign(raw: string, isVerb: boolean): boolean {
  const trimmed = raw
    .trim()
    .replace(/^["']|["']$/g, '')
    .replace(/[.!?]+$/g, '');
  if (!trimmed || isMaskedValue(trimmed)) return true;
  if (!isVerb) return false;
  return BENIGN_PROSE_STATUS_WORDS.has(trimmed.toLowerCase());
}

function decodePercentLossy(input: string): string {
  const bytes: number[] = [];
  for (let i = 0; i < input.length; i += 1) {
    if (input[i] === '%' && i + 2 < input.length) {
      const hex = input.slice(i + 1, i + 3);
      if (/^[0-9a-fA-F]{2}$/.test(hex)) {
        bytes.push(Number.parseInt(hex, 16));
        i += 2;
        continue;
      }
    }
    const ch = input.charCodeAt(i);
    if (ch < 128) {
      bytes.push(ch);
    } else {
      for (const b of new TextEncoder().encode(input[i]!)) bytes.push(b);
    }
  }
  return new TextDecoder('utf-8', { fatal: false }).decode(new Uint8Array(bytes));
}

function isMaskedValue(value: string): boolean {
  return value === MASKED_SECRET || value.includes('••••') || value === 'MASKED' || value === '[REDACTED]';
}

function looksLikeJwt(value: string): boolean {
  const parts = value.split('.');
  return (
    parts.length === 3 &&
    (parts[0]?.length ?? 0) >= 8 &&
    parts[0]!.startsWith('eyJ') &&
    parts.every((p) => /^[A-Za-z0-9_=-]*$/.test(p))
  );
}

function hasKnownPrefix(value: string): boolean {
  const trimmed = value.trim().replace(/^["'<(,]+|["'>),]+$/g, '');
  if ((trimmed.startsWith('EAA') && trimmed.length >= 7) || KNOWN_TOKEN_RE.test(trimmed) || trimmed.includes('-----BEGIN '))
    return true;
  if ((trimmed.startsWith('AKIA') || trimmed.startsWith('ASIA')) && trimmed.length >= 16) return true;
  if (trimmed.startsWith('AIza') && trimmed.length >= 20) return true;
  return (trimmed.startsWith('ya29.') || trimmed.startsWith('SG.')) && trimmed.length >= 12;
}

function valueLooksOpaque(value: string): boolean {
  if (value.length < 20 || /\s/.test(value) || value.includes('://') || value.startsWith('/') || /[?&]/.test(value)) return false;
  const hasUpper = /[A-Z]/.test(value);
  const hasLower = /[a-z]/.test(value);
  const hasDigit = /[0-9]/.test(value);
  const hasSymbol = /[^A-Za-z0-9]/.test(value);
  const classes = Number(hasUpper) + Number(hasLower) + Number(hasDigit) + Number(hasSymbol);
  const bytes = new TextEncoder().encode(value);
  const counts = new Map<number, number>();
  for (const b of bytes) counts.set(b, (counts.get(b) ?? 0) + 1);
  let entropy = 0;
  for (const n of counts.values()) {
    const p = n / bytes.length;
    entropy -= p * Math.log2(p);
  }
  const hexish = bytes.length >= 32 && bytes.every((b) => /[0-9a-fA-F]/.test(String.fromCharCode(b)));
  return hexish || (classes >= 3 && entropy >= 3.8) || entropy >= 4.5;
}

function pathSegmentSensitive(part: string): boolean {
  const norm = part.toLowerCase().replace(/[^a-z0-9]/g, '');
  if (!norm) return false;
  const exact = new Set([
    'token',
    'accesstoken',
    'refreshtoken',
    'resettoken',
    'idtoken',
    'password',
    'passwd',
    'pass',
    'pwd',
    'secret',
    'secrets',
    'bearer',
    'jwt',
    'apikey',
    'accesskey',
    'accesskeyid',
    'privatekey',
    'key',
    'keys',
    'auth',
    'authorization',
    'credential',
    'credentials',
    'session',
    'sid',
    'sig',
    'signature',
    'sign',
    'reset',
    'webhook',
    'webhooks',
    'hook',
    'hooks',
    'verify',
    'verification',
    'confirm',
    'confirmation',
    'activate',
    'activation',
    'login',
    'signin',
    'sso',
    'join',
    'share',
    'invitations',
    'unsubscribe',
    'ticket',
    'mfa',
    'totp',
    'passphrase',
    'invite',
    'invitation',
    'recovery',
    'recover',
    'unlock',
    'magic',
    'otp',
    'pin',
    'passcode',
    'nonce',
    'csrf',
    'xsrf',
    'saml',
    'assertion',
    'codeverifier',
    'clientcert',
    'dsn',
    'salt',
  ]);
  if (exact.has(norm)) return true;
  if (norm === 'preset' || norm === 'presets' || norm.startsWith('author')) return false;
  const parts = [
    'token',
    'secret',
    'passw',
    'password',
    'passwd',
    'credential',
    'session',
    'signature',
    'bearer',
    'jwt',
    'apikey',
    'accesskey',
    'privatekey',
    'clientcert',
    'codeverifier',
    'webhook',
    'reset',
    'verify',
    'activation',
    'invite',
    'recovery',
    'unlock',
    'magic',
    'salt',
    'saml',
    'assertion',
    'csrf',
    'xsrf',
    'nonce',
  ];
  return parts.some((p) => norm.includes(p));
}

function segmentLooksLikeSecret(part: string): boolean {
  const segment = part.trim();
  if (segment.length < 8 || /\s/.test(segment)) return false;
  if (looksLikeJwt(segment) || hasKnownPrefix(segment) || valueLooksOpaque(segment)) return true;
  const upper = /[A-Z]/.test(segment);
  const lower = /[a-z]/.test(segment);
  const digit = /[0-9]/.test(segment);
  const separator = /[_.-]/.test(segment);
  if (segment.length >= 12 && upper && digit) return true;
  if (segment.length >= 12 && upper && !lower && separator) return true;
  if (segment.length >= 16 && upper && !lower) return true;
  return segment.length >= 16 && digit && (upper || lower) && /^[A-Za-z0-9_-]+$/.test(segment);
}

function nameLooksLikeSecret(name: string): boolean {
  const trimmed = name.trim();
  if (/^(?:Content-Security-Policy|Access-Control-Allow-Origin)$/i.test(trimmed)) return false;
  if (!trimmed) return false;
  if (textHasSecret(trimmed) || valueHasCredentialShape(trimmed)) return true;
  return trimmed
    .split(/[^A-Za-z0-9_.-]+/)
    .filter(Boolean)
    .some(segmentLooksLikeSecret);
}

function hostIsWebhook(host: string): boolean {
  const h = host
    .trim()
    .replace(/^\[|\]$/g, '')
    .toLowerCase();
  const bare = h.split(':')[0] ?? h;
  return (
    bare.startsWith('hooks.') ||
    bare.includes('webhook') ||
    bare === 'maker.ifttt.com' ||
    (bare.startsWith('hook.') && bare.endsWith('.make.com'))
  );
}

function plainQueryValue(key: string, value: string): boolean {
  if (key === 'state') return /^(?:open|closed|pending)$/i.test(value);
  if (key === 'time') return /^\d{2}:\d{2}(?::\d{2})?$/.test(value);
  if (!['q', 'search'].includes(key) || !value.includes('%20')) return false;
  const words = value.split('%20');
  return words.every((word) => /^[A-Za-z0-9]+$/.test(word) && !keySensitive(word) && !segmentLooksLikeSecret(word));
}

function queryValueSecret(value: string): boolean {
  if (!value) return false;
  if (/[%=;@?#:\s]/.test(value)) return true;
  return valueHasCredentialShape(value);
}

function privateSegment(segments: string[], i: number): boolean {
  const part = segments[i]!;
  if (segmentLooksLikeSecret(part) || /^bot(?=.{6,}).*\d/i.test(part)) return true;
  if (
    i === 1 &&
    segments[0] === 'docs' &&
    ['keys', 'webhooks'].includes(part) &&
    ['intro', 'overview'].includes(segments[2] ?? '')
  )
    return false;
  if (part === 'sessions' && /^\d{4}$/.test(segments[i + 1] ?? '') && segments[i + 2] === 'list') return false;
  return pathSegmentSensitive(part) && (i + 1 < segments.length || /[:=]/.test(part));
}

function urlHasSecret(raw: string): boolean {
  const value = raw.trim().replace(/^["'<(,]+|["'>),]+$/g, '');
  if (!value) return false;
  const scheme = /^([a-z][a-z0-9+.-]*):\/\//i.exec(value);
  let rest = value;
  if (scheme) rest = value.slice(scheme[0].length);
  else if (value.startsWith('//')) rest = value.slice(2);
  if (rest.includes('\\') || /\s/.test(value)) return value.includes('@') || value.includes('://');
  const hash = rest.indexOf('#');
  const fragment = hash >= 0 ? rest.slice(hash + 1) : null;
  const beforeHash = hash >= 0 ? rest.slice(0, hash) : rest;
  const q = beforeHash.indexOf('?');
  const query = q >= 0 ? beforeHash.slice(q + 1) : null;
  const beforeQuery = q >= 0 ? beforeHash.slice(0, q) : beforeHash;
  let authority = '';
  let path = '';
  if (!scheme && !value.startsWith('//') && value.startsWith('/')) {
    path = beforeQuery.replace(/^\/+/, '');
  } else if (scheme || value.startsWith('//')) {
    const slash = beforeQuery.indexOf('/');
    if (slash >= 0) {
      authority = beforeQuery.slice(0, slash);
      path = beforeQuery.slice(slash + 1);
    } else {
      authority = beforeQuery;
    }
  } else {
    const slash = beforeQuery.indexOf('/');
    if (slash >= 0) {
      const first = beforeQuery.slice(0, slash);
      if (first.includes('.') || first.toLowerCase() === 'localhost' || first.includes(':')) {
        authority = first;
        path = beforeQuery.slice(slash + 1);
      } else {
        path = beforeQuery;
      }
    } else {
      path = beforeQuery;
    }
  }
  if (authority.includes('@')) return true;
  const host = authority.startsWith('[')
    ? authority.slice(0, authority.indexOf(']') >= 0 ? authority.indexOf(']') + 1 : authority.length)
    : (authority.split(':')[0] ?? authority);
  if (hostIsWebhook(host)) return true;
  const checkPathSegments = (rawPath: string): boolean => {
    const segments = rawPath.split('/').filter(Boolean);
    for (let i = 0; i < segments.length; i += 1) {
      if (privateSegment(segments, i)) return true;
    }
    return false;
  };
  if (checkPathSegments(path) || (path.includes('%') && checkPathSegments(decodePercentLossy(path)))) return true;
  if (query) {
    for (const pair of query.split('&').filter(Boolean)) {
      const eq = pair.indexOf('=');
      if (eq >= 0) {
        const key = pair.slice(0, eq);
        const val = pair.slice(eq + 1);
        if (nameLooksLikeSecret(key)) return true;
        if (isMaskedValue(val) || plainQueryValue(key, val)) continue;
        if (keySensitive(key) || !/^[a-z0-9._-]+$/i.test(key) || queryValueSecret(val)) return true;
      } else if (!isMaskedValue(pair) && (keySensitive(pair) || nameLooksLikeSecret(pair) || !/^[a-z0-9._-]+$/i.test(pair))) {
        return true;
      }
    }
  }
  if (fragment && !isMaskedValue(fragment) && (fragment.includes('=') || keySensitive(fragment) || fragment.length >= 12))
    return true;
  return false;
}

function valueHasCredentialShape(raw: string): boolean {
  const value = raw.trim();
  if (!value) return false;
  if (AUTH_SCHEME_RE.test(value) || looksLikeJwt(value) || hasKnownPrefix(value)) return true;
  if ((value.includes('://') || value.startsWith('/') || value.includes('/')) && urlHasSecret(value)) return true;
  if (value.includes('@') && (value.split(/\s+/)[0] ?? '').includes(':')) return true;
  if (/^[0-9a-f]{32,}$/i.test(value)) return true;
  return valueLooksOpaque(value);
}

function textHasSecret(text: string): boolean {
  const trimmed = text.trim();
  if (!trimmed) return false;
  if (valueHasCredentialShape(trimmed)) return true;
  for (const rawToken of text.split(/[\s&,;"'<>()]+/)) {
    const token = rawToken.replace(/[.:]+$/g, '');
    if (!token) continue;
    if (valueHasCredentialShape(token)) return true;
    const sep = token.search(/[=:]/);
    if (sep > 0) {
      const key = token.slice(0, sep);
      const value = token.slice(sep + 1);
      if (nameLooksLikeSecret(key)) return true;
      if (keySensitive(key) && value && !isMaskedValue(value)) return true;
    }
  }
  const proseRe = new RegExp(PROSE_SECRET_RE.source, 'gi');
  let proseMatch: RegExpExecArray | null;
  while ((proseMatch = proseRe.exec(text)) !== null) {
    const sep = proseMatch[2] ?? '';
    const val = proseMatch[3] ?? '';
    const isVerb = !sep.includes(':') && !sep.includes('=');
    if (!proseValueIsBenign(val, isVerb)) return true;
  }
  return false;
}

export function isSecretEnvValue(value: string): boolean {
  const trimmed = value.trim();
  if (!trimmed) return false;
  return valueHasCredentialShape(trimmed) || textHasSecret(trimmed);
}

export function maskEnvValue(key: string, value: string, revealSecrets = false): { masked: boolean; display: string } {
  if (!revealSecrets && (isSecretEnvKey(key) || isSecretEnvValue(value))) {
    return { masked: true, display: MASKED_SECRET };
  }
  return { masked: false, display: value };
}

export function parseEnvText(text: string): Record<string, string> {
  const out: Record<string, string> = Object.create(null);
  const lines = text.replace(/\r\n/g, '\n').split('\n');
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]!.trim();
    if (!line || line.startsWith('#')) continue;
    const cleaned = line.replace(/^export\s+/, '');
    const eq = cleaned.indexOf('=');
    if (eq <= 0) continue;
    const key = cleaned.slice(0, eq).trim();
    let value = cleaned.slice(eq + 1).trimStart();
    const quote = value[0];
    if (quote === '"' || quote === "'") {
      // A line inside a quoted certificate might itself look like KEY=VALUE.
      const pieces: string[] = [];
      let part = value.slice(1);
      while (true) {
        let j = 0;
        for (; j < part.length && part[j] !== quote; j++) {
          if (quote === '"' && part[j] === '\\') j++;
        }
        pieces.push(part.slice(0, j));
        if (j < part.length || i + 1 === lines.length) break;
        part = lines[++i]!;
      }
      value = pieces.join('\n');
      if (quote === '"')
        value = value.replace(/\\([nrt"\\])/g, (_, c: string) => (c === 'n' ? '\n' : c === 'r' ? '\r' : c === 't' ? '\t' : c));
    } else value = value.replace(/\s+#.*$/, '').trimEnd();
    if (key) out[key] = value;
  }
  return out;
}

export type EnvDiffStatus = 'same' | 'changed' | 'added' | 'removed';

export interface EnvDiffRow {
  key: string;
  status: EnvDiffStatus;
  isSecret: boolean;
  leftDisplay: string | null;
  rightDisplay: string | null;
}

export function compareEnvTexts(leftText: string, rightText: string, options: { revealSecrets?: boolean } = {}): EnvDiffRow[] {
  const reveal = options.revealSecrets === true;
  const left = parseEnvText(leftText);
  const right = parseEnvText(rightText);
  const keys = Array.from(new Set([...Object.keys(left), ...Object.keys(right)])).sort();

  return keys.map((key) => {
    const hasLeft = Object.prototype.hasOwnProperty.call(left, key);
    const hasRight = Object.prototype.hasOwnProperty.call(right, key);
    const leftVal = left[key] ?? '';
    const rightVal = right[key] ?? '';
    const secret = isSecretEnvKey(key) || (hasLeft && isSecretEnvValue(leftVal)) || (hasRight && isSecretEnvValue(rightVal));

    let status: EnvDiffStatus;
    if (hasLeft && !hasRight) status = 'removed';
    else if (!hasLeft && hasRight) status = 'added';
    else if (leftVal === rightVal) status = 'same';
    else status = 'changed';

    const mask = secret && !reveal;
    return {
      key,
      status,
      isSecret: secret,
      leftDisplay: hasLeft ? (mask ? MASKED_SECRET : leftVal) : null,
      rightDisplay: hasRight ? (mask ? MASKED_SECRET : rightVal) : null,
    };
  });
}

export function formatEnvDiffPreview(rows: EnvDiffRow[]): string {
  if (rows.length === 0) return 'No .env keys parsed.';
  return rows
    .map((r) => {
      const tag = r.status === 'added' ? '+' : r.status === 'removed' ? '-' : r.status === 'changed' ? '~' : '=';
      const secretNote = r.isSecret ? ' [secret]' : '';
      if (r.status === 'added') return `${tag} ${r.key}${secretNote} = ${r.rightDisplay ?? ''}`;
      if (r.status === 'removed') return `${tag} ${r.key}${secretNote} = ${r.leftDisplay ?? ''}`;
      if (r.status === 'same') return `${tag} ${r.key}${secretNote} = ${r.leftDisplay ?? ''}`;
      return `${tag} ${r.key}${secretNote}: ${r.leftDisplay ?? ''} -> ${r.rightDisplay ?? ''}`;
    })
    .join('\n');
}

/* ─────────────────────────── U06: HAR secret masking & JWT decode ─────────────────────────── */

const HEADER_NAME = /^:?[!#$%&'*+.^_`|~0-9a-z-]+$/i;
const URL_HEADER_RE = /^(?:location|content-location|referer|referrer|origin|:path)$|(?:url|uri)$/i;

function publicHeader(name: string, value: string): boolean {
  if (/[\r\n]/.test(value)) return false;
  if (name.toLowerCase() === 'accept') {
    return value
      .split(',')
      .every(
        (item) =>
          /^(?:[a-z*]+)\/[a-z0-9*.+-]+(?:;\s*q=[01](?:\.\d{1,3})?)?$/i.test(item.trim()) &&
          !hasKnownPrefix(item) &&
          !segmentLooksLikeSecret(item.split('/')[1]!.split(';')[0]!),
      );
  }
  if (name.toLowerCase() !== 'content-security-policy') return false;
  return value
    .split(/[\s;]+/)
    .every(
      (item) =>
        /^(?:[a-z-]+-src|'self'|'none'|https?:\/\/[a-z0-9.-]+|)$/i.test(item) && !hasKnownPrefix(item) && !urlHasSecret(item),
    );
}

export function isSecretHeaderName(name: string): boolean {
  const trimmed = name.trim();
  return keySensitive(trimmed) || /^(?:link|refresh|content-security-policy(?:-report-only)?)$/i.test(trimmed);
}

export function isSecretQueryParam(name: string): boolean {
  return keySensitive(name);
}

export function maskHarUrl(rawUrl: string, revealSecrets = false): { url: string; maskedCount: number } {
  if (revealSecrets || !rawUrl) return { url: rawUrl, maskedCount: 0 };
  const hidden = { url: MASKED_SECRET, maskedCount: 1 };
  try {
    const parsed = new URL(rawUrl, 'https://local.invalid/');
    if (!['http:', 'https:', 'ws:', 'wss:'].includes(parsed.protocol)) return hidden;
    // Do not guess where a malformed URL, embedded credentials or a second link ends.
    if (/[\s\\<>]/.test(rawUrl)) return hidden;
    const [beforeHash = '', ...fragment] = rawUrl.split('#', 2);
    const [base = '', query] = beforeHash.split('?', 2);
    if (/[@=;%]/.test(base) || beforeHash.indexOf('?') !== beforeHash.lastIndexOf('?')) return hidden;
    if (hostIsWebhook(parsed.hostname)) return hidden;
    // A token can be the next path segment instead of a query parameter.
    const path = base.replace(/^(?:[a-z]+:)?\/\/[^/]*/i, '');
    const segments = path.split('/').filter(Boolean);
    let publicBase = base;
    let maskedCount = fragment.length;
    const at = segments.findIndex((_, i) => privateSegment(segments, i));
    if (at >= 0) {
      // Keep the host and route. A webhook or reset may contain several secret pieces.
      const marker = segments[at]!;
      const count =
        at +
        Number(
          /^(?:reset(?:-password)?|login|signin|sso|verify|invite|invitations|unsubscribe|join|share|webhooks?|sessions?|auth|password|token)$/i.test(
            marker,
          ),
        );
      publicBase =
        base.slice(0, base.length - path.length) +
        (path.startsWith('/') ? '/' : '') +
        [...segments.slice(0, count), 'MASKED'].join('/');
      maskedCount++;
    }
    const clean = query
      ?.split('&')
      .map((pair) => {
        if (!pair) return pair;
        const eq = pair.indexOf('=');
        const key = pair.slice(0, eq);
        // Encoded names, nested URLs and malformed pairs can hide another key.
        if (eq <= 0 || !/^[a-z0-9._-]+$/i.test(key) || nameLooksLikeSecret(key)) {
          maskedCount++;
          return 'MASKED';
        }
        const value = pair.slice(eq + 1);
        if (plainQueryValue(key, value)) return pair;
        if (isSecretQueryParam(key) || /[%=;@:]/.test(value) || (!isMaskedValue(value) && valueHasCredentialShape(value))) {
          maskedCount++;
          return key + '=MASKED';
        }
        return pair;
      })
      .join('&');
    return { url: publicBase + (clean === undefined ? '' : '?' + clean) + (fragment.length ? '#MASKED' : ''), maskedCount };
  } catch {
    return hidden;
  }
}

function redactJsonValue(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(redactJsonValue);
  if (value && typeof value === 'object') {
    const out: Record<string, unknown> = {};
    for (const [key, item] of Object.entries(value as Record<string, unknown>)) {
      if (nameLooksLikeSecret(key)) {
        out[MASKED_SECRET] = MASKED_SECRET;
      } else if (keySensitive(key)) {
        out[key] = MASKED_SECRET;
      } else {
        const clean = redactJsonValue(item);
        out[key] = typeof clean === 'string' && (textHasSecret(clean) || valueHasCredentialShape(clean)) ? MASKED_SECRET : clean;
      }
    }
    return out;
  }
  if (typeof value === 'string' && (textHasSecret(value) || valueHasCredentialShape(value))) return MASKED_SECRET;
  return value;
}

function redactFormBody(body: string): string | null {
  const trimmed = body.trim();
  if (!trimmed || !trimmed.includes('=') || /[\r\n<>]/.test(trimmed) || /\s/.test(trimmed)) return null;
  const pairs = trimmed.split('&').filter(Boolean);
  if (!pairs.length || pairs.some((p) => !p.includes('='))) return null;
  if (pairs.some((p) => !/^[A-Za-z0-9._-]+$/.test(p.split('=')[0] ?? '') || nameLooksLikeSecret(p.split('=')[0] ?? '')))
    return MASKED_SECRET;
  return pairs
    .map((pair) => {
      const eq = pair.indexOf('=');
      const key = pair.slice(0, eq);
      const value = pair.slice(eq + 1);
      if (plainQueryValue(key, value)) return pair;
      if (keySensitive(key) || /[%=;@?#:\s]/.test(value) || (!isMaskedValue(value) && valueHasCredentialShape(value))) {
        return key + '=' + MASKED_SECRET;
      }
      return pair;
    })
    .join('&');
}

function redactFreeText(body: string): string {
  let out = body.replace(new RegExp(PEM_BLOCK_RE.source, 'g'), MASKED_SECRET);
  out = out.replace(new RegExp(JWT_RE.source, 'g'), MASKED_SECRET);
  out = out.replace(new RegExp(KNOWN_TOKEN_RE.source, 'g'), MASKED_SECRET);
  out = out.replace(
    /\b(?:bearer|basic|token|apikey|api-key|digest|negotiate|hmac|oauth)\s+[A-Za-z0-9._~+/=-]{4,}/gi,
    MASKED_SECRET,
  );
  out = out.replace(/[a-z][a-z0-9+.-]*:\/\/[^\s"'<>]+/gi, (url) => {
    const masked = maskHarUrl(url);
    return masked.maskedCount > 0 ? masked.url : url;
  });
  out = out.replace(/(^|[\s"'=(,;:])(\/[^\s"'<>]+)/g, (match, prefix: string, path: string) => {
    if (!urlHasSecret(path)) return match;
    const masked = maskHarUrl(path);
    return masked.maskedCount > 0 ? prefix + masked.url : prefix + MASKED_SECRET;
  });
  out = out.replace(
    /([A-Za-z0-9_.-]+)(\s*[:=]\s*)("[^"]*"|'[^']*'|[^\s&;,<>"']+)/g,
    (match, key: string, sep: string, raw: string) => {
      const value = raw.replace(/^["']|["']$/g, '');
      if (nameLooksLikeSecret(key)) return MASKED_SECRET;
      if (!isMaskedValue(value) && (keySensitive(key) || valueHasCredentialShape(value) || textHasSecret(value))) {
        return key + sep + MASKED_SECRET;
      }
      return match;
    },
  );
  out = out.replace(new RegExp(PROSE_SECRET_RE.source, 'gi'), (match, label: string, sep: string, raw: string) => {
    const isVerb = !sep.includes(':') && !sep.includes('=');
    if (proseValueIsBenign(raw, isVerb)) return match;
    return label + sep + MASKED_SECRET;
  });
  return textHasSecret(out) ? MASKED_SECRET : out;
}

export function maskLogLine(line: string, revealSecrets = false): string {
  if (revealSecrets || !line) return line;
  return redactFreeText(line);
}

function maskScalarText(text: string): string {
  if (nameLooksLikeSecret(text)) return MASKED_SECRET;
  const cleaned = redactFreeText(text);
  return cleaned !== text ? cleaned : text;
}

function redactBodySecrets(body: string): string {
  try {
    const parsed: unknown = JSON.parse(body);
    return JSON.stringify(redactJsonValue(parsed));
  } catch {
    // Not JSON; try form fields and then free text.
  }
  const form = redactFormBody(body);
  if (form !== null) return form;
  return redactFreeText(body);
}

export interface HarHeaderView {
  name: string;
  value: string;
  masked: boolean;
}

export interface HarEntryView {
  method: string;
  url: string;
  status: number;
  timeMs: number;
  requestHeaders: HarHeaderView[];
  responseHeaders: HarHeaderView[];
  requestBody: string | null;
  responseBody: string | null;
  requestBodyMasked: boolean;
  responseBodyMasked: boolean;
}

export interface HarInspectionResult {
  ok: boolean;
  error: string | null;
  entries: HarEntryView[];
  headerCount: number;
  maskedHeaderCount: number;
  maskedQueryCount: number;
  maskedBodyCount: number;
}

interface RawHarHeader {
  name?: unknown;
  value?: unknown;
}

interface RawHarEntry {
  time?: unknown;
  request?: {
    method?: unknown;
    url?: unknown;
    headers?: unknown;
    postData?: { text?: unknown };
  };
  response?: {
    status?: unknown;
    headers?: unknown;
    content?: { text?: unknown };
  };
}

export function inspectHar(
  rawJson: string,
  options: { revealSecrets?: boolean; revealBodies?: boolean } = {},
): HarInspectionResult {
  const revealSecrets = options.revealSecrets === true;
  const revealBodies = options.revealBodies === true;
  const fail = (error: string): HarInspectionResult => ({
    ok: false,
    error,
    entries: [],
    headerCount: 0,
    maskedHeaderCount: 0,
    maskedQueryCount: 0,
    maskedBodyCount: 0,
  });
  if (!rawJson.trim()) return fail('Paste a local HAR JSON file to inspect.');
  if (rawJson.length > 5_000_000) return fail('HAR preview supports up to 5 million characters. Try a smaller capture.');
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawJson);
  } catch {
    // A parser message can include a snippet of the capture.
    return fail('Invalid HAR JSON. Check the capture and try again.');
  }
  const log = (parsed as { log?: { entries?: unknown } })?.log;
  if (!log || !Array.isArray(log.entries)) return fail('Expected a HAR object with log.entries[].');
  if (log.entries.length > 50000) return fail('This capture exceeds 50,000 entries. Nothing was processed.');
  let headerCount = 0;
  for (const entry of log.entries) {
    if (!entry || typeof entry !== 'object' || Array.isArray(entry)) return fail('Invalid HAR entry. Nothing was processed.');
    for (const part of [entry.request, entry.response]) {
      if (part?.headers === undefined) continue;
      if (
        !Array.isArray(part.headers) ||
        part.headers.some((h: RawHarHeader) => typeof h?.name !== 'string' || typeof h?.value !== 'string')
      )
        return fail('Invalid HAR header. Nothing was processed.');
      headerCount += part.headers.length;
      if (headerCount > 100000) return fail('This capture exceeds 100,000 headers. Nothing was processed.');
    }
  }
  let maskedHeaderCount = 0;
  let maskedQueryCount = 0;
  let maskedBodyCount = 0;

  const mapHeaders = (rawHeaders: unknown): HarHeaderView[] => {
    if (!Array.isArray(rawHeaders)) return [];
    return rawHeaders.map(({ name, value }: { name: string; value: string }) => {
      if (!revealSecrets) {
        if (!HEADER_NAME.test(name) || nameLooksLikeSecret(name)) {
          maskedHeaderCount++;
          return { name: MASKED_SECRET, value: MASKED_SECRET, masked: true };
        }
        if (publicHeader(name, value)) return { name, value, masked: false };
        const authScheme = /^\s*(?:bearer|basic|token|apikey|api-key|digest|negotiate|hmac|oauth)(?:\s|$)/i.test(value);
        const link =
          URL_HEADER_RE.test(name.trim()) || /[?#@%]|:\/\//.test(value) || value.startsWith('/') || value.startsWith('//');
        const clean =
          isSecretHeaderName(name) || /[\r\n]/.test(value) || authScheme
            ? MASKED_SECRET
            : link
              ? maskHarUrl(value).url
              : textHasSecret(value) || valueHasCredentialShape(value)
                ? MASKED_SECRET
                : value;
        if (clean !== value) {
          maskedHeaderCount++;
          return { name, value: clean, masked: true };
        }
      }
      return { name, value, masked: false };
    });
  };

  const entries: HarEntryView[] = log.entries.map((raw) => {
    const entry = raw as RawHarEntry;
    const rawUrl = typeof entry?.request?.url === 'string' ? entry.request.url : '';
    const { url, maskedCount } = maskHarUrl(rawUrl, revealSecrets);
    maskedQueryCount += maskedCount;

    const rawReqBody = typeof entry?.request?.postData?.text === 'string' ? entry.request.postData.text : null;
    const rawResBody = typeof entry?.response?.content?.text === 'string' ? entry.response.content.text : null;

    const requestBodyMasked = rawReqBody !== null && !revealBodies;
    const responseBodyMasked = rawResBody !== null && !revealBodies;
    if (requestBodyMasked) maskedBodyCount += 1;
    if (responseBodyMasked) maskedBodyCount += 1;
    const showBody = (rawBody: string | null, masked: boolean): string | null => {
      if (rawBody === null) return null;
      if (masked) return MASKED_SECRET;
      if (revealSecrets) return rawBody;
      const clean = redactBodySecrets(rawBody);
      if (clean !== rawBody) maskedBodyCount += 1;
      return clean;
    };

    const rawMethod = typeof entry.request?.method === 'string' ? entry.request.method.toUpperCase() : 'UNKNOWN';
    const method = revealSecrets ? rawMethod : maskScalarText(rawMethod);
    return {
      method,
      url,
      status: typeof entry.response?.status === 'number' ? entry.response.status : 0,
      timeMs: typeof entry.time === 'number' ? Math.round(entry.time) : 0,
      requestHeaders: mapHeaders(entry?.request?.headers),
      responseHeaders: mapHeaders(entry?.response?.headers),
      requestBody: showBody(rawReqBody, requestBodyMasked),
      responseBody: showBody(rawResBody, responseBodyMasked),
      requestBodyMasked,
      responseBodyMasked,
    };
  });

  return { ok: true, error: null, entries, headerCount, maskedHeaderCount, maskedQueryCount, maskedBodyCount };
}

export interface JwtDecodeResult {
  valid: boolean;
  /** Local decoder never checks cryptographic signatures. Always false. */
  verified: false;
  warning: typeof UNVERIFIED_JWT_BADGE;
  header: Record<string, unknown> | null;
  payload: Record<string, unknown> | null;
  /** The two parts as the token holds them. The objects above round long numbers. */
  headerJson: string | null;
  payloadJson: string | null;
  signaturePresent: boolean;
  algorithm: string | null;
  expiresAt: string | null;
  issuedAt: string | null;
  expired: boolean | null;
  error: string | null;
}

export function decodeBase64Url(segment: string): string {
  const base64 = segment.replace(/-/g, '+').replace(/_/g, '/');
  const padded = base64 + '='.repeat((4 - (base64.length % 4)) % 4);
  const binary = atob(padded);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    bytes[i] = binary.charCodeAt(i);
  }
  return new TextDecoder('utf-8', { fatal: false }).decode(bytes);
}

/** Locally decodes a JWT header and payload without signature verification. Always marks verified: false. */
export function decodeJwtUnverified(rawToken: string, nowMs: number = Date.now()): JwtDecodeResult {
  const token = rawToken.trim().replace(/^Bearer\s+/i, '');
  const fail = (error: string): JwtDecodeResult => ({
    valid: false,
    verified: false,
    warning: UNVERIFIED_JWT_BADGE,
    header: null,
    payload: null,
    headerJson: null,
    payloadJson: null,
    signaturePresent: false,
    algorithm: null,
    expiresAt: null,
    issuedAt: null,
    expired: null,
    error,
  });

  if (!token) return fail('Paste a JWT to inspect its claims locally.');
  const parts = token.split('.');
  if (parts.length !== 3) return fail('A JWT must contain three dot-separated segments.');

  const [headerPart, payloadPart, sigPart] = parts;
  if (!headerPart || !payloadPart) return fail('Missing JWT header or payload segment.');

  try {
    const headerJson = decodeBase64Url(headerPart);
    const payloadJson = decodeBase64Url(payloadPart);
    const headerObj = JSON.parse(headerJson) as unknown;
    const payloadObj = JSON.parse(payloadJson) as unknown;
    if (!headerObj || typeof headerObj !== 'object' || Array.isArray(headerObj)) {
      return fail('JWT header must be a JSON object.');
    }
    if (!payloadObj || typeof payloadObj !== 'object' || Array.isArray(payloadObj)) {
      return fail('JWT payload must be a JSON object.');
    }
    const header = headerObj as Record<string, unknown>;
    const payload = payloadObj as Record<string, unknown>;
    const exp = typeof payload.exp === 'number' && Number.isFinite(payload.exp) ? payload.exp : null;
    const iat = typeof payload.iat === 'number' && Number.isFinite(payload.iat) ? payload.iat : null;
    return {
      valid: true,
      verified: false,
      warning: UNVERIFIED_JWT_BADGE,
      header,
      payload,
      headerJson,
      payloadJson,
      signaturePresent: Boolean(sigPart && sigPart.length > 0),
      algorithm: typeof header.alg === 'string' ? header.alg : null,
      expiresAt: exp !== null ? new Date(exp * 1000).toISOString() : null,
      issuedAt: iat !== null ? new Date(iat * 1000).toISOString() : null,
      expired: exp !== null ? exp * 1000 < nowMs : null,
      error: null,
    };
  } catch {
    return fail('Could not decode Base64URL JSON segments.');
  }
}

/* ─────────────────────────── U08: EAN-13 & Payload Builders ─────────────────────────── */

export function computeEan13CheckDigit(twelveDigits: string): number | null {
  const digits = twelveDigits.replace(/[\s-]/g, '');
  if (!/^\d{12}$/.test(digits)) return null;
  let sum = 0;
  for (let i = 0; i < 12; i += 1) {
    const d = digits.charCodeAt(i) - 48;
    sum += i % 2 === 0 ? d : d * 3;
  }
  return (10 - (sum % 10)) % 10;
}

export interface Ean13Validation {
  valid: boolean;
  digits: string;
  expectedCheckDigit: number | null;
  actualCheckDigit: number | null;
  error: string | null;
}

export function validateEan13(code: string): Ean13Validation {
  const digits = code.replace(/[\s-]/g, '');
  if (!/^\d{13}$/.test(digits)) {
    return {
      valid: false,
      digits,
      expectedCheckDigit: digits.length === 12 && /^\d{12}$/.test(digits) ? computeEan13CheckDigit(digits) : null,
      actualCheckDigit: null,
      error: 'EAN-13 requires exactly 13 digits.',
    };
  }
  const expected = computeEan13CheckDigit(digits.slice(0, 12));
  const actual = digits.charCodeAt(12) - 48;
  const valid = expected === actual;
  return {
    valid,
    digits,
    expectedCheckDigit: expected,
    actualCheckDigit: actual,
    error: valid ? null : `Check digit mismatch: expected ${expected}, got ${actual}.`,
  };
}

function escapeWifiField(value: string): string {
  return value.replace(/([\\;,:"])/g, '\\$1');
}

export function buildWifiPayload(
  ssid: string,
  password: string,
  security: 'WPA' | 'WEP' | 'nopass' = 'WPA',
  hidden = false,
): string {
  const safeSsid = escapeWifiField(ssid);
  const safePass = security === 'nopass' ? '' : escapeWifiField(password);
  return `WIFI:T:${security};S:${safeSsid};P:${safePass};H:${hidden ? 'true' : 'false'};;`;
}

export function buildVCardPayload(fields: { name: string; org?: string; email?: string; phone?: string }): string {
  // A comma or semicolon would otherwise split the value in the phone that reads the card.
  const text = (value: string) =>
    value
      .trim()
      .replace(/[\r\n]+/g, ' ')
      .replace(/([\\;,])/g, '\\$1');
  const lines = ['BEGIN:VCARD', 'VERSION:3.0', `FN:${text(fields.name)}`];
  if (fields.org?.trim()) lines.push(`ORG:${text(fields.org)}`);
  if (fields.email?.trim()) lines.push(`EMAIL:${text(fields.email)}`);
  if (fields.phone?.trim()) lines.push(`TEL:${text(fields.phone)}`);
  lines.push('END:VCARD');
  return lines.join('\n');
}

/* ─────────────────────────── U01–U05 lightweight instant transforms ─────────────────────────── */

export function formatJsonLocal(
  input: string,
  indent = 2,
): { ok: boolean; output: string; error: string | null; repeated: string[] } {
  const read = readJson(input);
  if (!read.ok) return { ok: false, output: '', error: read.error, repeated: [] };
  return { ok: true, output: writeJson(read.tokens, indent), error: null, repeated: read.repeated };
}

/* ─────────────────────────── U02: code from records ─────────────────────────── */

/** Rows times fields. Above this the text would be too large to show. */
const MOST_CELLS = 1_000_000;

type Kind = 'int' | 'float' | 'bool' | 'string' | 'array' | 'object';

interface RecordField {
  name: string;
  /** Some records do not have it. */
  missing: boolean;
  /** Some records hold null. */
  empty: boolean;
  kinds: Set<Kind>;
  /** A whole number that does not fit in 64 bits. */
  long: boolean;
}

function fieldsOf(records: Map<string, JsonNode>[], names: Set<string>): RecordField[] {
  return [...names].map((name) => {
    const field: RecordField = { name, missing: false, empty: false, kinds: new Set(), long: false };
    for (const record of records) {
      const value = record.get(name);
      if (!value) field.missing = true;
      else if (value.kind === 'null') field.empty = true;
      else if (value.kind === 'boolean') field.kinds.add('bool');
      else if (value.kind !== 'number') field.kinds.add(value.kind);
      else if (/^-?\d+$/.test(value.text)) {
        field.kinds.add('int');
        const whole = BigInt(value.text);
        field.long ||= whole !== BigInt.asIntN(64, whole);
      } else field.kinds.add('float');
    }
    return field;
  });
}

/** A name that may be used as it is, once, in the generated language. */
function identifier(name: string, unwanted: RegExp, reserved: ReadonlySet<string>, used: Set<string>): string {
  let plain = name.replace(unwanted, '_').replace(/^_+/, '') || 'field';
  if (/^\d/.test(plain)) plain = `field${plain}`;
  if (reserved.has(plain)) plain = `${plain}_`;
  let free = plain;
  for (let n = 2; used.has(free); n += 1) free = `${plain}${n}`;
  used.add(free);
  return free;
}

const DART_RESERVED = new Set(
  (
    'assert async await break case catch class const continue default do else enum extends false final finally for if in ' +
    'is new null rethrow return super switch this throw true try var void when while with yield ' +
    'int double num bool String List Map Object BigInt dynamic hashCode runtimeType toString noSuchMethod'
  ).split(' '),
);
const TYPE_WORDS = new Set(
  (
    'abstract arguments as async await boolean break case catch class const continue debugger declare default delete do else enum ' +
    'eval export extends false finally for from function if implements import in instanceof interface let module namespace new null ' +
    'number object package private protected public return static string super switch symbol this throw true try typeof var void ' +
    'while with yield any bigint never undefined unknown'
  ).split(' '),
);
const PHP_TYPES = new Set(
  (
    'and array callable clone die echo elseif empty enddeclare endfor endforeach endif endswitch endwhile exit final float foreach ' +
    'global goto include include_once insteadof int isset iterable list match mixed or parent print readonly require require_once ' +
    'self trait unset use xor bool resource numeric __halt_compiler fn yield'
  ).split(' '),
);
const DART_TYPES = new Set(
  (
    'abstract as base covariant deferred export extension external factory Function get hide implements import interface late ' +
    'library mixin Never Null on operator part required sealed set show static typedef _'
  ).split(' '),
);
const PHP_RESERVED = new Set(['this', 'GLOBALS']);

const typeScript = (field: RecordField): string => {
  const names: Record<Kind, string> = {
    int: 'number',
    float: 'number',
    bool: 'boolean',
    string: 'string',
    array: 'unknown[]',
    object: 'object',
  };
  const types = new Set([...field.kinds].map((k) => names[k]));
  if (field.empty) types.add('null');
  return [...types].join(' | ');
};

function dartLine(field: RecordField, name: string): string {
  const kinds = new Set(field.kinds);
  let type = 'Object';
  if (kinds.has('float') && [...kinds].every((k) => k === 'int' || k === 'float')) type = kinds.has('int') ? 'num' : 'double';
  else if (kinds.size === 1) {
    const [only] = kinds;
    type = {
      int: field.long ? 'BigInt' : 'int',
      float: 'double',
      bool: 'bool',
      string: 'String',
      array: 'List<dynamic>',
      object: 'Map<String, dynamic>',
    }[only!];
  }
  const optional = field.missing || field.empty || !kinds.size;
  return `  final ${type}${optional ? '?' : ''} ${name};`;
}

function phpType(field: RecordField): string {
  const kinds = new Set(field.kinds);
  if (kinds.has('float')) kinds.delete('int');
  const names: Record<Kind, string> = {
    int: 'int',
    float: 'float',
    bool: 'bool',
    string: 'string',
    array: 'array',
    object: 'array',
  };
  const types = [...new Set([...kinds].map((k) => names[k]))];
  if (!types.length) return 'mixed';
  if (!field.missing && !field.empty) return types.join('|');
  return types.length === 1 ? `?${types[0]}` : `${types.join('|')}|null`;
}

const sqlName = (name: string) => `"${name.replace(/"/g, '""')}"`;
const sqlText = (text: string) => `'${text.replace(/'/g, "''")}'`;

function sqlValue(value: JsonNode | undefined): string {
  if (!value || value.kind === 'null') return 'NULL';
  if (value.kind === 'number') return value.text;
  if (value.kind === 'boolean') return value.value ? 'TRUE' : 'FALSE';
  return sqlText(value.kind === 'string' ? value.value : compactJson(value));
}

export function generateCodeFromJson(
  input: string,
  target: 'typescript' | 'dart' | 'php' | 'sql',
  typeName = 'RecordItem',
): { ok: boolean; output: string; error: string | null } {
  const refuse = (error: string) => ({ ok: false, output: '', error });
  const read = readJson(input);
  if (!read.ok) return refuse(read.error);
  const rows = read.root.kind === 'array' ? read.root.items : [read.root];
  if (!rows.length) return refuse('Provide a JSON object or an array of objects.');
  const records: Map<string, JsonNode>[] = [];
  for (const [i, row] of rows.entries()) {
    if (row.kind !== 'object') {
      return refuse(
        read.root.kind === 'array'
          ? `Item ${i + 1} is not an object, so nothing was generated.`
          : 'Provide a JSON object or an array of objects.',
      );
    }
    const record = new Map<string, JsonNode>();
    for (const [name, value] of row.entries) {
      if (record.has(name)) return refuse(`“${name}” is written more than once in one object. Remove the repeat first.`);
      record.set(name, value);
    }
    records.push(record);
  }
  const names = new Set(records.flatMap((record) => [...record.keys()]));
  if (!names.size) return refuse('The records have no fields.');
  if (records.length * names.size > MOST_CELLS) return refuse('There are too many records and fields to show at once.');
  const fields = fieldsOf(records, names);
  const cleaned = typeName.replace(/[^A-Za-z0-9_]/g, '') || 'RecordItem';
  const reserved =
    target === 'dart'
      ? DART_RESERVED.has(cleaned) || DART_TYPES.has(cleaned)
      : target === 'php'
        ? TYPE_WORDS.has(cleaned.toLowerCase()) || PHP_TYPES.has(cleaned.toLowerCase())
        : TYPE_WORDS.has(cleaned);
  const safeName = /^\d/.test(cleaned) ? `T${cleaned}` : reserved ? `${cleaned}Item` : cleaned;
  const done = (output: string) => ({ ok: true, output, error: null });

  if (target === 'typescript') {
    const lines = fields.map((f) => {
      const name = /^[A-Za-z_$][\w$]*$/.test(f.name) ? f.name : JSON.stringify(f.name);
      return `  ${name}${f.missing ? '?' : ''}: ${typeScript(f)};`;
    });
    return done(`export interface ${safeName} {\n${lines.join('\n')}\n}`);
  }
  // Where a name had to change, the one in the data is noted above it.
  const note = (name: string, used: string) =>
    name === used ? '' : `  // JSON key: ${JSON.stringify(name).replace(/\?>/g, '? >')}\n`;
  if (target === 'dart') {
    const used = new Set<string>([safeName]);
    const named = fields.map((f) => ({ f, name: identifier(f.name, /[^A-Za-z0-9_$]/g, DART_RESERVED, used) }));
    const lines = named.map(({ f, name }) => note(f.name, name) + dartLine(f, name));
    const ctor = named.map(({ f, name }) => `    ${f.missing || f.empty || !f.kinds.size ? '' : 'required '}this.${name},`);
    return done(`class ${safeName} {\n${lines.join('\n')}\n\n  const ${safeName}({\n${ctor.join('\n')}\n  });\n}`);
  }
  if (target === 'php') {
    const used = new Set<string>();
    const props = fields.map((f) => {
      const name = identifier(f.name, /[^A-Za-z0-9_\u0080-\uffff]/g, PHP_RESERVED, used);
      return `${note(f.name, name)}    public ${phpType(f)} $${name},`;
    });
    return done(`final class ${safeName}\n{\n  public function __construct(\n${props.join('\n')}\n  ) {}\n}`);
  }

  // SQL INSERT, with the quoting of the SQL standard.
  if (fields.some((f) => !f.name || f.name.includes('\0'))) return refuse('A field name can’t be used as an SQL column.');
  if (typeName.includes('\0')) return refuse('An SQL table name cannot contain a null character.');
  // Keep the existing lowercase convention for ordinary names. Preserve quoted identifiers verbatim.
  const table = sqlName(/^[A-Za-z_][A-Za-z0-9_]*$/.test(typeName) ? typeName.toLowerCase() : typeName || 'recorditem');
  const columns = fields.map((f) => sqlName(f.name)).join(', ');
  const statements: string[] = [];
  for (const record of records) {
    const values = fields.map((f) => sqlValue(record.get(f.name)));
    if (values.some((v) => v.includes('\0'))) return refuse('A value holds a null character, which SQL text can’t carry.');
    statements.push(`INSERT INTO ${table} (${columns}) VALUES (${values.join(', ')});`);
  }
  // MySQL reads a backslash inside quotes as the start of an escape unless it is told not to.
  if (statements.some((line) => line.includes('\\'))) {
    statements.unshift('-- Holds backslashes. In MySQL, turn on NO_BACKSLASH_ESCAPES and ANSI_QUOTES first.');
  }
  return done(statements.join('\n'));
}

export function transformTextLocal(
  input: string,
  mode: 'base64-encode' | 'base64-decode' | 'url-encode' | 'url-decode' | 'html-escape' | 'unicode' | 'sort-dedup',
): { ok: boolean; output: string; error: string | null } {
  try {
    switch (mode) {
      case 'base64-encode': {
        const bytes = new TextEncoder().encode(input);
        let bin = '';
        for (const b of bytes) bin += String.fromCharCode(b);
        return { ok: true, output: btoa(bin), error: null };
      }
      case 'base64-decode': {
        const bin = atob(input.trim());
        const bytes = new Uint8Array(bin.length);
        for (let i = 0; i < bin.length; i += 1) bytes[i] = bin.charCodeAt(i);
        return { ok: true, output: new TextDecoder().decode(bytes), error: null };
      }
      case 'url-encode':
        return { ok: true, output: encodeURIComponent(input), error: null };
      case 'url-decode':
        return { ok: true, output: decodeURIComponent(input), error: null };
      case 'html-escape':
        return {
          ok: true,
          output: input.replace(/[&<>"']/g, (ch) => {
            const map: Record<string, string> = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
            return map[ch] ?? ch;
          }),
          error: null,
        };
      case 'unicode': {
        const chars = Array.from(input.slice(0, 256));
        const lines = chars.map((ch) => {
          const cp = ch.codePointAt(0) ?? 0;
          return `${JSON.stringify(ch)}  U+${cp.toString(16).toUpperCase().padStart(4, '0')}`;
        });
        return { ok: true, output: lines.join('\n'), error: null };
      }
      case 'sort-dedup': {
        const lines = Array.from(new Set(input.replace(/\r\n/g, '\n').split('\n'))).sort();
        return { ok: true, output: lines.join('\n'), error: null };
      }
    }
  } catch (e) {
    return { ok: false, output: '', error: e instanceof Error ? e.message : 'Transform failed.' };
  }
}

export function generateUuidV4(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID();
  }
  const bytes = new Uint8Array(16);
  if (typeof crypto !== 'undefined' && typeof crypto.getRandomValues === 'function') {
    crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < 16; i += 1) bytes[i] = Math.floor(Math.random() * 256);
  }
  bytes[6] = ((bytes[6] ?? 0) & 0x0f) | 0x40;
  bytes[8] = ((bytes[8] ?? 0) & 0x3f) | 0x80;
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

const CRON_FIELDS: { label: string; min: number; max: number; names?: string[]; first?: number }[] = [
  { label: 'Minute', min: 0, max: 59 },
  { label: 'Hour', min: 0, max: 23 },
  { label: 'Day of month', min: 1, max: 31 },
  { label: 'Month', min: 1, max: 12, names: 'jan feb mar apr may jun jul aug sep oct nov dec'.split(' '), first: 1 },
  { label: 'Day of week', min: 0, max: 7, names: 'sun mon tue wed thu fri sat'.split(' '), first: 0 },
];

/** Whether one field is a list of `*`, values or ranges, each with an optional step. */
function cronFieldFits(text: string, field: (typeof CRON_FIELDS)[number]): boolean {
  const value = (word: string): number => {
    const named = field.names?.indexOf(word.toLowerCase()) ?? -1;
    if (named >= 0) return named + field.first!;
    return /^\d+$/.test(word) && Number(word) >= field.min && Number(word) <= field.max ? Number(word) : NaN;
  };
  return text.split(',').every((item) => {
    const [range = '', step, ...rest] = item.split('/');
    if (rest.length || (step !== undefined && !(/^\d+$/.test(step) && Number(step) > 0))) return false;
    if (range === '*') return true;
    const [from = '', to, ...more] = range.split('-');
    return !more.length && (to === undefined ? !Number.isNaN(value(from)) : value(from) <= value(to));
  });
}

export function describeCronExpression(expr: string): { ok: boolean; summary: string; error: string | null } {
  const parts = expr.trim().split(/\s+/).filter(Boolean);
  if (parts.length !== 5) {
    return { ok: false, summary: '', error: 'Standard cron expects 5 fields: minute hour day-of-month month day-of-week.' };
  }
  for (const [i, field] of CRON_FIELDS.entries()) {
    if (!cronFieldFits(parts[i]!, field)) {
      return {
        ok: false,
        summary: '',
        error: `${field.label} “${parts[i]}” is not valid. It takes ${field.min} to ${field.max}.`,
      };
    }
  }
  return {
    ok: true,
    summary: CRON_FIELDS.map((field, i) => `${field.label}: ${parts[i]}`).join(' | '),
    error: null,
  };
}

export type TimeUnit = 'auto' | 'seconds' | 'milliseconds';

/** From here up a number is taken as milliseconds: as seconds it would lie after the year 5000. */
const MILLISECONDS_FROM = 1e11;

export function readTimestamp(
  raw: string,
  unit: TimeUnit = 'auto',
): { ok: true; ms: number; unit: 'seconds' | 'milliseconds' } | { ok: false; error: string } {
  const text = raw.trim();
  if (!/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/.test(text))
    return { ok: false, error: 'Enter a decimal Unix timestamp.' };
  const num = Number(text);
  if (!Number.isFinite(num)) return { ok: false, error: 'Enter a numeric Unix timestamp in seconds or milliseconds.' };
  if (unit === 'auto' && Math.abs(num) >= 1e14) {
    return { ok: false, error: 'This looks like microseconds or nanoseconds. Enter seconds or milliseconds.' };
  }
  const used = unit === 'auto' ? (Math.abs(num) >= MILLISECONDS_FROM ? 'milliseconds' : 'seconds') : unit;
  // Shift the decimal point before converting to binary so 1.001 seconds becomes exactly 1001 ms.
  const [digits, power = '0'] = text.toLowerCase().split('e');
  const ms = used === 'seconds' ? Number(digits + 'e' + (Number(power) + 3)) : num;
  if (!Number.isInteger(ms)) return { ok: false, error: 'Use whole milliseconds or seconds with millisecond precision.' };
  const year = new Date(ms).getUTCFullYear();
  if (!(year >= 0 && year <= 9999)) return { ok: false, error: 'Timestamp out of range.' };
  return { ok: true, ms, unit: used };
}
