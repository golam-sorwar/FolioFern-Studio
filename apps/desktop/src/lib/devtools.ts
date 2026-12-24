/** Offline developer tools catalogue, pure local helpers, privacy maskers, and sandboxed worker dispatch. */
import { call } from '@/lib/bridge';
import { copyText } from '@/lib/clipboard';

export type DevToolId = 'structured' | 'codegen' | 'text' | 'utilities' | 'logs-env' | 'http-jwt' | 'design' | 'codes';

export type DevToolCode = 'U01' | 'U02' | 'U03' | 'U04' | 'U05' | 'U06' | 'U07' | 'U08';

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
    summary: 'Format, minify, validate, compare JSON/XML, and convert JSON, YAML, and TOML offline.',
    keywords: ['json', 'xml', 'yaml', 'toml', 'format', 'minify', 'validate', 'compare', 'diff', 'u01'],
    example: {
      label: 'Sample JSON record',
      mode: 'format',
      input: '{"service":"quirehut","version":2,"offline":true,"formats":["json","yaml","toml","xml"]}',
      secondaryInput: '{"service":"quirehut","version":3,"offline":true,"formats":["json","yaml","xml"]}',
    },
  },
  {
    id: 'codegen',
    code: 'U02',
    title: 'Schema & Codegen',
    category: 'Code',
    summary: 'Generate TypeScript interfaces, Dart models, PHP classes, or SQL INSERT statements from records.',
    keywords: ['typescript', 'dart', 'php', 'sql', 'insert', 'schema', 'model', 'codegen', 'u02'],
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
    summary: 'Base64, Data URI, URL, HTML entities, Unicode code points, line endings, case, sort, and deduplicate.',
    keywords: ['base64', 'data uri', 'url', 'html', 'entities', 'unicode', 'utf8', 'crlf', 'sort', 'dedup', 'escape', 'u03'],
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
    summary: 'Bounded regex tester, UUID v4/v7 generator, Unix timestamps and timezones, cron preview, and checksums.',
    keywords: ['regex', 'uuid', 'unix', 'timestamp', 'timezone', 'dst', 'cron', 'checksum', 'sha256', 'hash', 'u04'],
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
    summary: 'Filter logs, inspect stack traces, and compare .env files with secret values masked by default.',
    keywords: ['log', 'logs', 'stack', 'trace', 'env', 'dotenv', 'compare', 'secrets', 'mask', 'u05'],
    privacyBadge: 'Secrets masked by default',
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
    summary: 'Inspect local HAR captures with secrets masked and decode JWT claims locally without signature verification.',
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
    summary: 'WCAG colour contrast, CSS gradient builder, CSS unit converter, safe SVG and inert HTML previews.',
    keywords: ['svg', 'wcag', 'contrast', 'color', 'colour', 'gradient', 'css', 'units', 'rem', 'px', 'html', 'markdown', 'u07'],
    privacyBadge: 'Inert preview — scripts & remote resources blocked',
    example: {
      label: 'Sample HTML snippet',
      mode: 'contrast',
      input:
        '<div class="card"><h3>Offline card</h3><p>Safe text only.</p><script>alert("blocked")</script><img src="https://example.test/pixel.png" onerror="alert(1)"></div>',
    },
  },
  {
    id: 'codes',
    code: 'U08',
    title: 'QR & Barcodes',
    category: 'Codes',
    summary: 'Validate EAN-13 check digits, inspect Code 128 strings, and build plain-data Wi-Fi, vCard, or URL payloads.',
    keywords: ['qr', 'barcode', 'ean', 'ean-13', 'code128', 'wifi', 'vcard', 'url', 'check digit', 'u08'],
    privacyBadge: 'Preview only — links & Wi-Fi never opened automatically',
    example: {
      label: 'Sample EAN-13 & Wi-Fi',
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

  // Remove inline event handler attributes (onload, onclick, onerror, etc.).
  html = html.replace(/\s+on[a-z]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)/gi, () => {
    blockedEvents += 1;
    return '';
  });

  // Block remote URLs and active URI schemes in attributes.
  html = html.replace(
    /\s+(src|href|xlink:href|action|formaction|poster|srcset)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/gi,
    (match, attr: string, d: string | undefined, s: string | undefined, u: string | undefined) => {
      const value = (d ?? s ?? u ?? '').trim();
      if (/^(?:https?:|\/\/|ftp:|javascript:|vbscript:|data:\s*text\/html)/i.test(value)) {
        blockedRemoteRefs += 1;
        return ` data-blocked-${attr.toLowerCase()}="blocked"`;
      }
      return match;
    },
  );

  // Block remote CSS url(...) references.
  html = html.replace(/url\(\s*(['"]?)(https?:|\/\/|javascript:|data:\s*text\/html)[^)]*\1\s*\)/gi, () => {
    blockedRemoteRefs += 1;
    return 'none';
  });

  return { html, blockedScripts, blockedEvents, blockedRemoteRefs, blockedDangerousTags };
}

export function hasUnsafeMarkup(raw: string): boolean {
  const res = sanitizeInertMarkup(raw);
  return res.blockedScripts > 0 || res.blockedEvents > 0 || res.blockedRemoteRefs > 0 || res.blockedDangerousTags > 0;
}

/* ─────────────────────────── U05: .env secret masking & diff ─────────────────────────── */

const SECRET_KEY_RE =
  /(?:^|_)(?:SECRET|TOKEN|PASSWORD|PASSWD|PWD|APIKEY|API_KEY|PRIVATE_KEY|ACCESS_KEY|CLIENT_SECRET|AUTH|CREDENTIAL|CREDENTIALS|DSN|DATABASE_URL|CONNECTION_STRING|BEARER|COOKIE|SESSION|SIGNING|ENCRYPTION|CERT|CERTIFICATE|JWT|WEBHOOK|SALT|MASTER_KEY|KEY)(?:$|_)/i;

export function isSecretEnvKey(key: string): boolean {
  const trimmed = key.trim();
  if (!trimmed) return false;
  return SECRET_KEY_RE.test(trimmed);
}

export function maskEnvValue(key: string, value: string, revealSecrets = false): { masked: boolean; display: string } {
  if (!revealSecrets && isSecretEnvKey(key)) {
    return { masked: true, display: MASKED_SECRET };
  }
  return { masked: false, display: value };
}

export function parseEnvText(text: string): Record<string, string> {
  const out: Record<string, string> = {};
  const lines = text.replace(/\r\n/g, '\n').split('\n');
  for (const rawLine of lines) {
    const line = rawLine.trim();
    if (!line || line.startsWith('#')) continue;
    const cleaned = line.startsWith('export ') ? line.slice(7).trim() : line;
    const eq = cleaned.indexOf('=');
    if (eq <= 0) continue;
    const key = cleaned.slice(0, eq).trim();
    let value = cleaned.slice(eq + 1).trim();
    if (
      (value.startsWith('"') && value.endsWith('"') && value.length >= 2) ||
      (value.startsWith("'") && value.endsWith("'") && value.length >= 2)
    ) {
      value = value.slice(1, -1);
    }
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
    const secret = isSecretEnvKey(key);

    let status: EnvDiffStatus;
    if (hasLeft && !hasRight) status = 'removed';
    else if (!hasLeft && hasRight) status = 'added';
    else if (leftVal === rightVal) status = 'same';
    else status = 'changed';

    return {
      key,
      status,
      isSecret: secret,
      leftDisplay: hasLeft ? maskEnvValue(key, leftVal, reveal).display : null,
      rightDisplay: hasRight ? maskEnvValue(key, rightVal, reveal).display : null,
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

const SECRET_HEADER_RE =
  /^(?:authorization|proxy-authorization|cookie|set-cookie|x-api-key|api-key|x-auth-token|x-access-token|x-csrf-token|x-xsrf-token|x-secret|x-session-token)$|(?:token|secret|password|auth|cookie|api[-_]?key)/i;

const SECRET_QUERY_RE =
  /^(?:token|access_token|refresh_token|id_token|api_key|apikey|key|secret|password|passwd|pwd|auth|sig|signature|session|session_id|jwt|code|client_secret|x-amz-signature|x-amz-security-token)$/i;

export function isSecretHeaderName(name: string): boolean {
  return SECRET_HEADER_RE.test(name.trim());
}

export function isSecretQueryParam(name: string): boolean {
  return SECRET_QUERY_RE.test(name.trim());
}

export function maskHarUrl(rawUrl: string, revealSecrets = false): { url: string; maskedCount: number } {
  if (revealSecrets) return { url: rawUrl, maskedCount: 0 };
  try {
    const parsed = new URL(rawUrl);
    let maskedCount = 0;
    if (parsed.username || parsed.password) {
      parsed.username = 'masked';
      parsed.password = 'masked';
      maskedCount += 1;
    }
    const keys = Array.from(parsed.searchParams.keys());
    for (const key of keys) {
      if (isSecretQueryParam(key)) {
        parsed.searchParams.set(key, 'MASKED');
        maskedCount += 1;
      }
    }
    return { url: parsed.toString(), maskedCount };
  } catch {
    return { url: rawUrl, maskedCount: 0 };
  }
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
  if (!rawJson.trim()) {
    return {
      ok: false,
      error: 'Paste a local HAR JSON file to inspect.',
      entries: [],
      maskedHeaderCount: 0,
      maskedQueryCount: 0,
      maskedBodyCount: 0,
    };
  }
  if (rawJson.length > 5_000_000) {
    return {
      ok: false,
      error: 'HAR input exceeds 5 MB local preview limit.',
      entries: [],
      maskedHeaderCount: 0,
      maskedQueryCount: 0,
      maskedBodyCount: 0,
    };
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawJson);
  } catch (e) {
    return {
      ok: false,
      error: `Invalid HAR JSON: ${e instanceof Error ? e.message : 'parse error'}`,
      entries: [],
      maskedHeaderCount: 0,
      maskedQueryCount: 0,
      maskedBodyCount: 0,
    };
  }
  const log = (parsed as { log?: { entries?: unknown } })?.log;
  if (!log || !Array.isArray(log.entries)) {
    return {
      ok: false,
      error: 'Expected a HAR object with log.entries[].',
      entries: [],
      maskedHeaderCount: 0,
      maskedQueryCount: 0,
      maskedBodyCount: 0,
    };
  }

  let maskedHeaderCount = 0;
  let maskedQueryCount = 0;
  let maskedBodyCount = 0;

  const mapHeaders = (rawHeaders: unknown): HarHeaderView[] => {
    if (!Array.isArray(rawHeaders)) return [];
    return rawHeaders.slice(0, 200).map((item) => {
      const h = item as RawHarHeader;
      const name = String(h?.name ?? '');
      const value = String(h?.value ?? '');
      const shouldMask = !revealSecrets && isSecretHeaderName(name);
      if (shouldMask) maskedHeaderCount += 1;
      return { name, value: shouldMask ? MASKED_SECRET : value, masked: shouldMask };
    });
  };

  const entries: HarEntryView[] = log.entries.slice(0, 500).map((raw) => {
    const entry = raw as RawHarEntry;
    const rawUrl = String(entry?.request?.url ?? '');
    const { url, maskedCount } = maskHarUrl(rawUrl, revealSecrets);
    maskedQueryCount += maskedCount;

    const rawReqBody = typeof entry?.request?.postData?.text === 'string' ? entry.request.postData.text : null;
    const rawResBody = typeof entry?.response?.content?.text === 'string' ? entry.response.content.text : null;

    const requestBodyMasked = rawReqBody !== null && !revealBodies;
    const responseBodyMasked = rawResBody !== null && !revealBodies;
    if (requestBodyMasked) maskedBodyCount += 1;
    if (responseBodyMasked) maskedBodyCount += 1;

    return {
      method: String(entry?.request?.method ?? 'GET').toUpperCase(),
      url,
      status: Number(entry?.response?.status ?? 0),
      timeMs: Math.round(Number(entry?.time ?? 0)),
      requestHeaders: mapHeaders(entry?.request?.headers),
      responseHeaders: mapHeaders(entry?.response?.headers),
      requestBody: rawReqBody === null ? null : requestBodyMasked ? MASKED_SECRET : rawReqBody,
      responseBody: rawResBody === null ? null : responseBodyMasked ? MASKED_SECRET : rawResBody,
      requestBodyMasked,
      responseBodyMasked,
    };
  });

  return { ok: true, error: null, entries, maskedHeaderCount, maskedQueryCount, maskedBodyCount };
}

export interface JwtDecodeResult {
  valid: boolean;
  /** Local decoder never checks cryptographic signatures. Always false. */
  verified: false;
  warning: typeof UNVERIFIED_JWT_BADGE;
  header: Record<string, unknown> | null;
  payload: Record<string, unknown> | null;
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
    const headerObj = JSON.parse(decodeBase64Url(headerPart)) as unknown;
    const payloadObj = JSON.parse(decodeBase64Url(payloadPart)) as unknown;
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
  const safeSsid = escapeWifiField(ssid.trim());
  const safePass = security === 'nopass' ? '' : escapeWifiField(password);
  return `WIFI:T:${security};S:${safeSsid};P:${safePass};H:${hidden ? 'true' : 'false'};;`;
}

export function buildVCardPayload(fields: { name: string; org?: string; email?: string; phone?: string }): string {
  const lines = ['BEGIN:VCARD', 'VERSION:3.0', `FN:${fields.name.trim()}`];
  if (fields.org?.trim()) lines.push(`ORG:${fields.org.trim()}`);
  if (fields.email?.trim()) lines.push(`EMAIL:${fields.email.trim()}`);
  if (fields.phone?.trim()) lines.push(`TEL:${fields.phone.trim()}`);
  lines.push('END:VCARD');
  return lines.join('\n');
}

/* ─────────────────────────── U01–U05 lightweight instant transforms ─────────────────────────── */

export function formatJsonLocal(input: string, indent = 2): { ok: boolean; output: string; error: string | null } {
  try {
    const parsed = JSON.parse(input) as unknown;
    return { ok: true, output: JSON.stringify(parsed, null, indent), error: null };
  } catch (e) {
    return { ok: false, output: '', error: e instanceof Error ? e.message : 'Invalid JSON' };
  }
}

export function generateCodeFromJson(
  input: string,
  target: 'typescript' | 'dart' | 'php' | 'sql',
  typeName = 'RecordItem',
): { ok: boolean; output: string; error: string | null } {
  let parsed: unknown;
  try {
    parsed = JSON.parse(input);
  } catch (e) {
    return { ok: false, output: '', error: e instanceof Error ? e.message : 'Invalid JSON' };
  }
  const rows = Array.isArray(parsed) ? parsed : [parsed];
  const sample = rows.find((r): r is Record<string, unknown> => Boolean(r) && typeof r === 'object' && !Array.isArray(r));
  if (!sample) {
    return { ok: false, output: '', error: 'Provide a JSON object or an array of objects.' };
  }
  const keys = Object.keys(sample);
  const safeName = typeName.replace(/[^A-Za-z0-9_]/g, '') || 'RecordItem';

  if (target === 'typescript') {
    const lines = keys.map((k) => {
      const v = sample[k];
      const t = v === null ? 'null' : Array.isArray(v) ? 'unknown[]' : typeof v;
      return `  ${k}: ${t};`;
    });
    return { ok: true, output: `export interface ${safeName} {\n${lines.join('\n')}\n}`, error: null };
  }
  if (target === 'dart') {
    const dartType = (v: unknown) =>
      typeof v === 'number' ? (Number.isInteger(v) ? 'int' : 'double') : typeof v === 'boolean' ? 'bool' : 'String';
    const fields = keys.map((k) => `  final ${dartType(sample[k])} ${k};`);
    const ctor = keys.map((k) => `    required this.${k},`);
    return {
      ok: true,
      output: `class ${safeName} {\n${fields.join('\n')}\n\n  const ${safeName}({\n${ctor.join('\n')}\n  });\n}`,
      error: null,
    };
  }
  if (target === 'php') {
    const phpType = (v: unknown) =>
      typeof v === 'number' ? (Number.isInteger(v) ? 'int' : 'float') : typeof v === 'boolean' ? 'bool' : 'string';
    const props = keys.map((k) => `    public ${phpType(sample[k])} $${k},`);
    return {
      ok: true,
      output: `final class ${safeName}\n{\n  public function __construct(\n${props.join('\n')}\n  ) {}\n}`,
      error: null,
    };
  }

  // SQL INSERT
  const table = safeName.toLowerCase();
  const cols = keys.join(', ');
  const statements = rows
    .filter((r): r is Record<string, unknown> => Boolean(r) && typeof r === 'object' && !Array.isArray(r))
    .map((row) => {
      const vals = keys.map((k) => {
        const v = row[k];
        if (v === null || v === undefined) return 'NULL';
        if (typeof v === 'number') return String(v);
        if (typeof v === 'boolean') return v ? 'TRUE' : 'FALSE';
        return `'${String(v).replace(/'/g, "''")}'`;
      });
      return `INSERT INTO ${table} (${cols}) VALUES (${vals.join(', ')});`;
    });
  return { ok: true, output: statements.join('\n'), error: null };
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

export interface RegexMatchItem {
  match: string;
  index: number;
  groups: string[];
}

/** Bounded regex evaluation that caps pattern length, input length, and match count. */
export function testRegexBounded(
  pattern: string,
  text: string,
  flags = 'g',
  maxMatches = 200,
): { ok: boolean; matches: RegexMatchItem[]; truncated: boolean; error: string | null } {
  if (!pattern) return { ok: true, matches: [], truncated: false, error: null };
  if (pattern.length > 512) return { ok: false, matches: [], truncated: false, error: 'Pattern exceeds 512 characters.' };
  const boundedText = text.slice(0, 64_000);
  const safeFlags = flags.replace(/[^gimsu]/g, '');
  const effFlags = safeFlags.includes('g') ? safeFlags : `${safeFlags}g`;
  try {
    const re = new RegExp(pattern, effFlags);
    const matches: RegexMatchItem[] = [];
    let truncated = false;
    let m: RegExpExecArray | null;
    while ((m = re.exec(boundedText)) !== null) {
      matches.push({ match: m[0], index: m.index, groups: m.slice(1).map((g) => g ?? '') });
      if (m[0].length === 0) re.lastIndex += 1;
      if (matches.length >= maxMatches) {
        truncated = true;
        break;
      }
    }
    return { ok: true, matches, truncated, error: null };
  } catch (e) {
    return { ok: false, matches: [], truncated: false, error: e instanceof Error ? e.message : 'Invalid regular expression.' };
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

export function describeCronExpression(expr: string): { ok: boolean; summary: string; error: string | null } {
  const parts = expr.trim().split(/\s+/).filter(Boolean);
  if (parts.length !== 5) {
    return { ok: false, summary: '', error: 'Standard cron expects 5 fields: minute hour day-of-month month day-of-week.' };
  }
  const [min, hour, dom, month, dow] = parts;
  return {
    ok: true,
    summary: `Minute: ${min} | Hour: ${hour} | Day of month: ${dom} | Month: ${month} | Day of week: ${dow}`,
    error: null,
  };
}
