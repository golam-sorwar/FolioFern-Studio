/** Pure offline helpers for Diagnostics: structured logs, multi-.env compare, HAR analysis/compare, and JWT timeline. */
import {
  MASKED_SECRET,
  UNVERIFIED_JWT_BADGE,
  isSecretEnvKey,
  isSecretEnvValue,
  maskLogLine,
  type HarEntryView,
} from '@/lib/devtools';

/* ─────────────────────────── Logs ─────────────────────────── */

export type LogSeverity = 'ERROR' | 'WARN' | 'INFO' | 'DEBUG' | 'TRACE' | 'UNKNOWN';

export interface ParsedLogEvent {
  id: number;
  lineStart: number;
  lineEnd: number;
  timestamp: string | null;
  timestampMs: number | null;
  severity: LogSeverity;
  message: string;
  rawLines: string[];
  continuationLines: string[];
  jsonFields: Record<string, unknown> | null;
  truncatedStack: boolean;
}

const MAX_STACK_FRAMES = 200;
const ISO_TS_RE = /\b(\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:?\d{2})?)\b/;
const LEVEL_RE = /\b(FATAL|ERROR|ERR|WARN|WARNING|INFO|DEBUG|TRACE)\b/i;

function normalizeSeverity(raw: string | undefined): LogSeverity {
  if (!raw) return 'UNKNOWN';
  const up = raw.toUpperCase();
  if (up === 'FATAL' || up === 'ERROR' || up === 'ERR') return 'ERROR';
  if (up === 'WARN' || up === 'WARNING') return 'WARN';
  if (up === 'INFO') return 'INFO';
  if (up === 'DEBUG') return 'DEBUG';
  if (up === 'TRACE') return 'TRACE';
  return 'UNKNOWN';
}

function isContinuationLine(line: string): boolean {
  return /^\s+(?:at\s|\.{3}\s|Caused by:|Traceback|File\s")/.test(line) || /^Caused by:/.test(line) || /^Traceback\s/.test(line);
}

/** Parses log lines into structured events while preserving original line numbers and grouping stack traces. */
export function parseLogEntries(raw: string, customSensitiveKeys: readonly string[] = []): ParsedLogEvent[] {
  if (!raw) return [];
  const lines = raw.replace(/\r\n?/g, '\n').split('\n');
  const events: ParsedLogEvent[] = [];

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i]!;
    if (!line.trim()) continue;

    if (events.length > 0 && isContinuationLine(line)) {
      const parent = events[events.length - 1]!;
      parent.lineEnd = i + 1;
      parent.rawLines.push(line);
      if (parent.continuationLines.length < MAX_STACK_FRAMES) {
        parent.continuationLines.push(line);
      } else {
        parent.truncatedStack = true;
      }
      continue;
    }

    let timestamp: string | null = null;
    let timestampMs: number | null = null;
    let severity: LogSeverity = 'UNKNOWN';
    let message = line;
    let jsonFields: Record<string, unknown> | null = null;

    const trimmed = line.trim();
    if (trimmed.startsWith('{') && trimmed.endsWith('}')) {
      try {
        const obj = JSON.parse(trimmed) as Record<string, unknown>;
        if (obj && typeof obj === 'object' && !Array.isArray(obj)) {
          jsonFields = obj;
          const tsRaw = obj.timestamp ?? obj.time ?? obj.ts ?? obj['@timestamp'];
          if (typeof tsRaw === 'string') {
            timestamp = tsRaw;
            const parsed = Date.parse(tsRaw);
            timestampMs = Number.isFinite(parsed) ? parsed : null;
          } else if (typeof tsRaw === 'number' && Number.isFinite(tsRaw)) {
            const ms = Math.abs(tsRaw) >= 1e11 ? tsRaw : tsRaw * 1000;
            if (Number.isFinite(new Date(ms).getTime())) {
              timestampMs = ms;
              timestamp = new Date(ms).toISOString();
            }
          }
          const lvl = obj.level ?? obj.severity ?? obj.lvl;
          if (typeof lvl === 'string') severity = normalizeSeverity(lvl);
          const msg = obj.message ?? obj.msg ?? obj.error;
          if (typeof msg === 'string') message = msg;
        }
      } catch {
        // Fall through to plain line parsing.
      }
    }

    if (!timestamp) {
      const tsMatch = ISO_TS_RE.exec(line);
      if (tsMatch) {
        timestamp = tsMatch[1]!;
        const parsed = Date.parse(timestamp.replace(' ', 'T'));
        timestampMs = Number.isFinite(parsed) ? parsed : null;
      }
    }
    if (severity === 'UNKNOWN') {
      const lvlMatch = LEVEL_RE.exec(line);
      if (lvlMatch) severity = normalizeSeverity(lvlMatch[1]);
    }
    if (!jsonFields) {
      let stripped = line;
      if (timestamp) stripped = stripped.replace(timestamp, '');
      stripped = stripped.replace(/^\s*[\[\(]?\s*(?:FATAL|ERROR|ERR|WARN|WARNING|INFO|DEBUG|TRACE)\s*[\]\):-]?\s*/i, '').trim();
      if (stripped) message = stripped;
    }

    // Check custom session sensitive keys for logging awareness (applied at display/export masking time).
    void customSensitiveKeys;

    events.push({
      id: events.length + 1,
      lineStart: i + 1,
      lineEnd: i + 1,
      timestamp,
      timestampMs,
      severity,
      message,
      rawLines: [line],
      continuationLines: [],
      jsonFields,
      truncatedStack: false,
    });
  }
  return events;
}

export function maskWithCustomKeys(text: string, customKeys: readonly string[], reveal = false): string {
  return maskLogLine(text, reveal, customKeys.map((key) => key.trim()).filter(Boolean));
}

/** Masks a part of an event that was taken out of a JSON line, where its own name could be a hidden one. */
function maskField(ev: ParsedLogEvent, names: readonly string[], value: string, customKeys: readonly string[]): string {
  const from = names.find((name) => ev.jsonFields?.[name] !== undefined && ev.jsonFields[name] !== null);
  const line = from ? JSON.stringify({ [from]: value }) : value;
  const masked = maskWithCustomKeys(line, customKeys);
  if (!from) return masked;
  try {
    const parsed = JSON.parse(masked) as Record<string, unknown>;
    const first = Object.values(parsed)[0];
    return first === undefined ? MASKED_SECRET : String(first);
  } catch {
    // Whole-line fallback masking (e.g. sentinel characters with a secret) returns MASKED_SECRET directly.
    return MASKED_SECRET;
  }
}

export function maskedMessage(ev: ParsedLogEvent, customKeys: readonly string[], reveal = false): string {
  return reveal ? ev.message : maskField(ev, ['message', 'msg', 'error'], ev.message, customKeys);
}

export interface LogFilterOptions {
  severity: 'ALL' | LogSeverity;
  query: string;
  caseSensitive: boolean;
  includeUntimed: boolean;
  fromMs?: number | null;
  toMs?: number | null;
}

export function filterLogEntries(
  events: readonly ParsedLogEvent[],
  opts: LogFilterOptions,
): { matched: ParsedLogEvent[]; excludedUntimed: number } {
  const hasTimeFilter =
    (opts.fromMs != null && Number.isFinite(opts.fromMs)) || (opts.toMs != null && Number.isFinite(opts.toMs));
  const needle = opts.caseSensitive ? opts.query : opts.query.toLowerCase();
  const matched: ParsedLogEvent[] = [];
  let excludedUntimed = 0;

  for (const ev of events) {
    if (opts.severity !== 'ALL' && ev.severity !== opts.severity) continue;
    if (hasTimeFilter) {
      if (ev.timestampMs === null) {
        if (!opts.includeUntimed) {
          excludedUntimed += 1;
          continue;
        }
      } else {
        if (opts.fromMs != null && ev.timestampMs < opts.fromMs) continue;
        if (opts.toMs != null && ev.timestampMs > opts.toMs) continue;
      }
    }
    if (needle) {
      const hay = opts.caseSensitive ? ev.rawLines.join('\n') : ev.rawLines.join('\n').toLowerCase();
      if (!hay.includes(needle)) continue;
    }
    matched.push(ev);
  }
  return { matched, excludedUntimed };
}

export interface FoldedLogEvent {
  key: string;
  severity: LogSeverity;
  message: string;
  count: number;
  firstTime: string | null;
  lastTime: string | null;
  events: ParsedLogEvent[];
}

export function foldRepeatedEvents(events: readonly ParsedLogEvent[]): FoldedLogEvent[] {
  const map = new Map<string, FoldedLogEvent>();
  for (const ev of events) {
    const key = `${ev.severity}|${ev.message}`;
    const existing = map.get(key);
    if (existing) {
      existing.count += 1;
      existing.events.push(ev);
      if (ev.timestamp && (!existing.lastTime || ev.timestamp > existing.lastTime)) existing.lastTime = ev.timestamp;
      if (ev.timestamp && (!existing.firstTime || ev.timestamp < existing.firstTime)) existing.firstTime = ev.timestamp;
    } else {
      map.set(key, {
        key,
        severity: ev.severity,
        message: ev.message,
        count: 1,
        firstTime: ev.timestamp,
        lastTime: ev.timestamp,
        events: [ev],
      });
    }
  }
  return Array.from(map.values());
}

/** Always returns masked event JSON for safe copying/sharing. */
export function maskedEventJson(ev: ParsedLogEvent, customKeys: readonly string[] = []): string {
  const obj = {
    lines: `${ev.lineStart}${ev.lineEnd !== ev.lineStart ? `-${ev.lineEnd}` : ''}`,
    timestamp: ev.timestamp && maskField(ev, ['timestamp', 'time', 'ts', '@timestamp'], ev.timestamp, customKeys),
    severity: ev.severity,
    message: maskedMessage(ev, customKeys),
    raw: ev.rawLines.map((l) => maskWithCustomKeys(l, customKeys, false)),
    ...(ev.truncatedStack ? { truncatedStack: true } : {}),
  };
  return JSON.stringify(obj, null, 2);
}

/* ─────────────────────────── .env comparison ─────────────────────────── */

export interface EnvWarning {
  line: number;
  kind: 'duplicate' | 'parse' | 'expansion';
  key?: string;
  message: string;
}

export interface ParsedEnvDetailed {
  values: Record<string, string>;
  order: string[];
  comments: { line: number; text: string }[];
  warnings: EnvWarning[];
}

export function parseEnvDetailed(text: string): ParsedEnvDetailed {
  const values: Record<string, string> = Object.create(null);
  const order: string[] = [];
  const comments: { line: number; text: string }[] = [];
  const warnings: EnvWarning[] = [];
  const seenLines = new Map<string, number>();

  const lines = text.replace(/\r\n?/g, '\n').split('\n');
  for (let i = 0; i < lines.length; i += 1) {
    const raw = lines[i]!;
    const trimmed = raw.trim();
    if (!trimmed) continue;
    if (trimmed.startsWith('#')) {
      comments.push({ line: i + 1, text: raw });
      continue;
    }
    const cleaned = trimmed.replace(/^export\s+/, '');
    const eq = cleaned.indexOf('=');
    if (eq <= 0) {
      warnings.push({ line: i + 1, kind: 'parse', message: `Line ${i + 1}: could not parse KEY=VALUE syntax.` });
      continue;
    }
    const key = cleaned.slice(0, eq).trim();
    if (!/^[A-Za-z_][A-Za-z0-9_.-]*$/.test(key)) {
      warnings.push({ line: i + 1, kind: 'parse', message: `Line ${i + 1}: unusual key name “${key}”.` });
    }
    let val = cleaned.slice(eq + 1);
    const lead = val.trimStart();
    if (lead.startsWith('"') || lead.startsWith("'")) {
      const quote = lead[0]!;
      const pieces: string[] = [];
      let part = lead.slice(1);
      while (true) {
        let j = 0;
        for (; j < part.length && part[j] !== quote; j += 1) {
          if (quote === '"' && part[j] === '\\') j += 1;
        }
        pieces.push(part.slice(0, j));
        if (j < part.length || i + 1 === lines.length) break;
        i += 1;
        part = lines[i]!;
      }
      val = pieces.join('\n');
      if (quote === '"') {
        val = val.replace(/\\([nrt"\\])/g, (_, c: string) => (c === 'n' ? '\n' : c === 'r' ? '\r' : c === 't' ? '\t' : c));
      }
    } else {
      val = val.replace(/\s+#.*$/, '');
    }

    if (/\$\{[^}]+\}|\$[A-Za-z_]/.test(val)) {
      warnings.push({
        line: i + 1,
        kind: 'expansion',
        key,
        message: `Line ${i + 1} (${key}): shell expansion syntax is kept as literal data and never evaluated.`,
      });
    }

    const prevLine = seenLines.get(key);
    if (prevLine !== undefined) {
      warnings.push({
        line: i + 1,
        kind: 'duplicate',
        key,
        message: `Line ${i + 1}: duplicate key “${key}” (previously on line ${prevLine}).`,
      });
    } else {
      order.push(key);
    }
    seenLines.set(key, i + 1);
    values[key] = val;
  }

  return { values, order, comments, warnings };
}

export interface EnvCompareRowDetailed {
  key: string;
  status: 'same' | 'changed' | 'added' | 'removed';
  isSecret: boolean;
  baselinePresent: boolean;
  comparePresent: boolean;
  baselineRaw: string | null;
  compareRaw: string | null;
  baselineMasked: string | null;
  compareMasked: string | null;
}

export interface EnvCompareDetailedResult {
  rows: EnvCompareRowDetailed[];
  counts: { same: number; changed: number; added: number; removed: number };
  baselineWarnings: EnvWarning[];
  compareWarnings: EnvWarning[];
  baselineComments: { line: number; text: string }[];
  compareComments: { line: number; text: string }[];
}

export function compareEnvDetailed(
  baselineText: string,
  compareText: string,
  options: { trimValues?: boolean; preserveOrder?: boolean; customSecretKeys?: readonly string[] } = {},
): EnvCompareDetailedResult {
  const left = parseEnvDetailed(baselineText);
  const right = parseEnvDetailed(compareText);
  const customSet = new Set((options.customSecretKeys ?? []).map((k) => k.trim().toLowerCase()).filter(Boolean));
  const keys = options.preserveOrder
    ? Array.from(new Set([...left.order, ...right.order]))
    : Array.from(new Set([...left.order, ...right.order])).sort();

  const counts = { same: 0, changed: 0, added: 0, removed: 0 };
  const rows: EnvCompareRowDetailed[] = keys.map((key) => {
    const hasL = Object.prototype.hasOwnProperty.call(left.values, key);
    const hasR = Object.prototype.hasOwnProperty.call(right.values, key);
    const rawL = hasL ? (options.trimValues ? left.values[key]!.trim() : left.values[key]!) : null;
    const rawR = hasR ? (options.trimValues ? right.values[key]!.trim() : right.values[key]!) : null;

    const secret =
      isSecretEnvKey(key) ||
      customSet.has(key.toLowerCase()) ||
      (rawL !== null && isSecretEnvValue(rawL)) ||
      (rawR !== null && isSecretEnvValue(rawR));

    let status: EnvCompareRowDetailed['status'];
    if (hasL && !hasR) status = 'removed';
    else if (!hasL && hasR) status = 'added';
    else if (rawL === rawR) status = 'same';
    else status = 'changed';
    counts[status] += 1;

    return {
      key,
      status,
      isSecret: secret,
      baselinePresent: hasL,
      comparePresent: hasR,
      baselineRaw: rawL,
      compareRaw: rawR,
      baselineMasked: hasL ? (secret ? MASKED_SECRET : rawL) : null,
      compareMasked: hasR ? (secret ? MASKED_SECRET : rawR) : null,
    };
  });

  return {
    rows,
    counts,
    baselineWarnings: left.warnings,
    compareWarnings: right.warnings,
    baselineComments: left.comments,
    compareComments: right.comments,
  };
}

/** Ordinary report export is ALWAYS masked regardless of temporary reveal toggles. */
export function exportMaskedEnvReport(rows: readonly EnvCompareRowDetailed[]): string {
  if (!rows.length) return 'No .env keys parsed.';
  return rows
    .map((r) => {
      const tag = r.status === 'added' ? '+' : r.status === 'removed' ? '-' : r.status === 'changed' ? '~' : '=';
      const secretNote = r.isSecret ? ' [secret]' : '';
      if (r.status === 'added') return `${tag} ${r.key}${secretNote} = ${r.compareMasked ?? ''}`;
      if (r.status === 'removed') return `${tag} ${r.key}${secretNote} = ${r.baselineMasked ?? ''}`;
      if (r.status === 'same') return `${tag} ${r.key}${secretNote} = ${r.baselineMasked ?? ''}`;
      return `${tag} ${r.key}${secretNote}: ${r.baselineMasked ?? ''} -> ${r.compareMasked ?? ''}`;
    })
    .join('\n');
}

export function exportKeysOnlyTemplate(rows: readonly EnvCompareRowDetailed[]): string {
  return rows.map((r) => `${r.key}=`).join('\n');
}

export interface MultiEnvMatrix {
  keys: string[];
  names: string[];
  rows: { key: string; isSecret: boolean; cells: { present: boolean; status: 'baseline' | 'same' | 'changed' | 'missing' }[] }[];
}

export function compareMultiEnv(sources: readonly { name: string; text: string }[]): MultiEnvMatrix {
  if (!sources.length) return { keys: [], names: [], rows: [] };
  const parsed = sources.map((s) => parseEnvDetailed(s.text));
  const keys = Array.from(new Set(parsed.flatMap((p) => p.order))).sort();
  const base = parsed[0]!;
  const rows = keys.map((key) => {
    const baseHas = Object.prototype.hasOwnProperty.call(base.values, key);
    const baseVal = baseHas ? base.values[key]! : '';
    const isSecret =
      isSecretEnvKey(key) ||
      parsed.some((p) => Object.prototype.hasOwnProperty.call(p.values, key) && isSecretEnvValue(p.values[key]!));
    const cells = parsed.map((p, i) => {
      const has = Object.prototype.hasOwnProperty.call(p.values, key);
      if (i === 0) return { present: has, status: has ? ('baseline' as const) : ('missing' as const) };
      if (!has) return { present: false, status: 'missing' as const };
      if (!baseHas || p.values[key] !== baseVal) return { present: true, status: 'changed' as const };
      return { present: true, status: 'same' as const };
    });
    return { key, isSecret, cells };
  });
  return { keys, names: sources.map((s) => s.name), rows };
}

/* ─────────────────────────── HAR browser & compare ─────────────────────────── */

export interface HarRowMeta {
  index: number;
  entry: HarEntryView;
  host: string;
  path: string;
  contentType: string;
  transferBytes: number | null;
}

export interface HarSummaryStats {
  total: number;
  failed: number;
  knownBytes: number;
  unknownByteCount: number;
  summedDurationMs: number;
  slowestMs: number;
}

function splitUrlParts(url: string): { host: string; path: string } {
  try {
    const parsed = new URL(url, 'https://local.invalid/');
    const host = parsed.hostname === 'local.invalid' ? '(relative)' : parsed.host;
    return { host, path: parsed.pathname + (parsed.search || '') };
  } catch {
    return { host: '(unknown)', path: url };
  }
}

function headerValue(headers: readonly { name: string; value: string }[], target: string): string {
  const low = target.toLowerCase();
  return headers.find((h) => h.name.toLowerCase() === low)?.value ?? '';
}

export function buildHarRows(entries: readonly HarEntryView[]): HarRowMeta[] {
  return entries.map((entry, index) => {
    const { host, path } = splitUrlParts(entry.url);
    const contentType = headerValue(entry.responseHeaders, 'content-type').split(';')[0]?.trim() || '';
    const clRaw = headerValue(entry.responseHeaders, 'content-length');
    const cl = clRaw && /^\d+$/.test(clRaw.trim()) ? Number(clRaw.trim()) : null;
    return { index, entry, host, path, contentType, transferBytes: cl };
  });
}

export function summarizeHar(rows: readonly HarRowMeta[]): HarSummaryStats {
  let failed = 0;
  let knownBytes = 0;
  let unknownByteCount = 0;
  let summedDurationMs = 0;
  let slowestMs = 0;
  for (const r of rows) {
    if (r.entry.status >= 400 || r.entry.status === 0) failed += 1;
    if (r.transferBytes !== null) knownBytes += r.transferBytes;
    else unknownByteCount += 1;
    const dur = Math.max(0, r.entry.timeMs ?? 0);
    summedDurationMs += dur;
    if (dur > slowestMs) slowestMs = dur;
  }
  return { total: rows.length, failed, knownBytes, unknownByteCount, summedDurationMs, slowestMs };
}

export interface HarFilterState {
  query: string;
  method: string;
  statusFamily: 'ALL' | '2xx' | '3xx' | '4xx' | '5xx' | 'failed';
  host: string;
  sortBy: 'index' | 'duration' | 'status' | 'size';
  sortDir: 'asc' | 'desc';
}

export function filterAndSortHarRows(rows: readonly HarRowMeta[], state: HarFilterState): HarRowMeta[] {
  const q = state.query.trim().toLowerCase();
  const filtered = rows.filter((r) => {
    if (state.method !== 'ALL' && r.entry.method !== state.method) return false;
    if (state.host !== 'ALL' && r.host !== state.host) return false;
    const s = r.entry.status;
    if (state.statusFamily === '2xx' && !(s >= 200 && s < 300)) return false;
    if (state.statusFamily === '3xx' && !(s >= 300 && s < 400)) return false;
    if (state.statusFamily === '4xx' && !(s >= 400 && s < 500)) return false;
    if (state.statusFamily === '5xx' && !(s >= 500 && s < 600)) return false;
    if (state.statusFamily === 'failed' && !(s >= 400 || s === 0)) return false;
    if (q && !`${r.entry.method} ${r.host} ${r.path} ${r.entry.status} ${r.contentType}`.toLowerCase().includes(q)) return false;
    return true;
  });
  const dir = state.sortDir === 'asc' ? 1 : -1;
  return [...filtered].sort((a, b) => {
    let cmp = 0;
    if (state.sortBy === 'duration') cmp = (a.entry.timeMs ?? -1) - (b.entry.timeMs ?? -1);
    else if (state.sortBy === 'status') cmp = a.entry.status - b.entry.status;
    else if (state.sortBy === 'size') cmp = (a.transferBytes ?? -1) - (b.transferBytes ?? -1);
    else cmp = a.index - b.index;
    return cmp === 0 ? a.index - b.index : cmp * dir;
  });
}

export interface HarCompareItem {
  key: string;
  status: 'added' | 'removed' | 'changed' | 'same';
  baselineStatus: number | null;
  compareStatus: number | null;
  baselineMs: number | null;
  compareMs: number | null;
  durationDeltaMs: number | null;
}

export function compareHarEntries(baseline: readonly HarRowMeta[], compare: readonly HarRowMeta[]): HarCompareItem[] {
  const bucket = (list: readonly HarRowMeta[]) => {
    const counts = new Map<string, number>();
    const map = new Map<string, HarRowMeta>();
    for (const r of list) {
      const basePath = r.path.split('?')[0] ?? r.path;
      const sig = `${r.entry.method} ${r.host}${basePath}`;
      const occ = (counts.get(sig) ?? 0) + 1;
      counts.set(sig, occ);
      map.set(occ === 1 ? sig : `${sig} (#${occ})`, r);
    }
    return map;
  };
  const bMap = bucket(baseline);
  const cMap = bucket(compare);
  const keys = Array.from(new Set([...bMap.keys(), ...cMap.keys()])).sort();
  return keys.map((key) => {
    const b = bMap.get(key);
    const c = cMap.get(key);
    if (b && !c) {
      return {
        key,
        status: 'removed',
        baselineStatus: b.entry.status,
        compareStatus: null,
        baselineMs: b.entry.timeMs,
        compareMs: null,
        durationDeltaMs: null,
      };
    }
    if (!b && c) {
      return {
        key,
        status: 'added',
        baselineStatus: null,
        compareStatus: c.entry.status,
        baselineMs: null,
        compareMs: c.entry.timeMs,
        durationDeltaMs: null,
      };
    }
    const statusSame = b!.entry.status === c!.entry.status;
    return {
      key,
      status: statusSame ? 'same' : 'changed',
      baselineStatus: b!.entry.status,
      compareStatus: c!.entry.status,
      baselineMs: b!.entry.timeMs,
      compareMs: c!.entry.timeMs,
      durationDeltaMs: c!.entry.timeMs === null || b!.entry.timeMs === null ? null : c!.entry.timeMs - b!.entry.timeMs,
    };
  });
}

/* ─────────────────────────── JWT inspector & timeline ─────────────────────────── */

export type JwtTimingStatus = 'Past stated expiry' | 'Before stated start' | 'No expiry supplied' | 'Within stated window';

export interface JwtDetailedInspection {
  valid: boolean;
  verified: false;
  warning: typeof UNVERIFIED_JWT_BADGE;
  algorithm: string | null;
  keyId: string | null;
  issuer: string | null;
  subject: string | null;
  audience: string[];
  iat: number | null;
  nbf: number | null;
  exp: number | null;
  timingStatus: JwtTimingStatus;
  headerJson: string | null;
  payloadJson: string | null;
  signaturePresent: boolean;
  failedSegment: 'layout' | 'header' | 'payload' | 'timestamp' | null;
  error: string | null;
}

function decodeB64UrlSegment(seg: string): { ok: true; text: string } | { ok: false; error: string } {
  if (!/^[A-Za-z0-9_-]*={0,2}$/.test(seg)) return { ok: false, error: 'contains invalid Base64URL characters.' };
  try {
    const padded = seg.replace(/-/g, '+').replace(/_/g, '/') + '='.repeat((4 - (seg.length % 4)) % 4);
    const bin = atob(padded);
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i += 1) bytes[i] = bin.charCodeAt(i);
    return { ok: true, text: new TextDecoder('utf-8', { fatal: true }).decode(bytes) };
  } catch {
    return { ok: false, error: 'is not valid Base64URL-encoded UTF-8.' };
  }
}

export function inspectJwtDetailed(raw: string, referenceMs: number = Date.now()): JwtDetailedInspection {
  const token = raw.trim().replace(/^Bearer\s+/i, '');
  const empty = (failedSegment: JwtDetailedInspection['failedSegment'], error: string): JwtDetailedInspection => ({
    valid: false,
    verified: false,
    warning: UNVERIFIED_JWT_BADGE,
    algorithm: null,
    keyId: null,
    issuer: null,
    subject: null,
    audience: [],
    iat: null,
    nbf: null,
    exp: null,
    timingStatus: 'No expiry supplied',
    headerJson: null,
    payloadJson: null,
    signaturePresent: false,
    failedSegment,
    error,
  });

  if (!token) return empty(null, 'Paste a JWT token to inspect its claims locally.');
  const parts = token.split('.');
  if (parts.length !== 3) return empty('layout', `Expected 3 dot-separated segments, found ${parts.length}.`);
  const [hPart, pPart, sPart] = parts;
  if (!hPart) return empty('header', 'Header segment is empty.');
  if (!pPart) return empty('payload', 'Payload segment is empty.');

  const hDec = decodeB64UrlSegment(hPart);
  if (!hDec.ok) return empty('header', `Header ${hDec.error}`);
  let headerObj: Record<string, unknown>;
  try {
    const parsed = JSON.parse(hDec.text) as unknown;
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return empty('header', 'Header must be a JSON object.');
    headerObj = parsed as Record<string, unknown>;
  } catch {
    return empty('header', 'Header is not valid JSON.');
  }

  const pDec = decodeB64UrlSegment(pPart);
  if (!pDec.ok) return empty('payload', `Payload ${pDec.error}`);
  let payloadObj: Record<string, unknown>;
  try {
    const parsed = JSON.parse(pDec.text) as unknown;
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      return empty('payload', 'Payload must be a JSON object.');
    }
    payloadObj = parsed as Record<string, unknown>;
  } catch {
    return empty('payload', 'Payload is not valid JSON.');
  }

  const readTime = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);
  const iat = readTime(payloadObj.iat);
  const nbf = readTime(payloadObj.nbf);
  const exp = readTime(payloadObj.exp);

  for (const [key, value] of Object.entries({ iat, nbf, exp })) {
    if (value !== null && !Number.isFinite(new Date(value * 1000).getTime()))
      return empty('payload', key + ' is out of range. Use seconds since 1970.');
  }
  const nowSec = referenceMs / 1000;
  let timingStatus: JwtTimingStatus = 'No expiry supplied';
  if (nbf !== null && nowSec < nbf) timingStatus = 'Before stated start';
  else if (exp !== null && nowSec >= exp) timingStatus = 'Past stated expiry';
  else if (exp !== null) timingStatus = 'Within stated window';

  const aud = Array.isArray(payloadObj.aud)
    ? payloadObj.aud.map((v) => String(v))
    : typeof payloadObj.aud === 'string'
      ? [payloadObj.aud]
      : [];

  return {
    valid: true,
    verified: false,
    warning: UNVERIFIED_JWT_BADGE,
    algorithm: typeof headerObj.alg === 'string' ? headerObj.alg : null,
    keyId: typeof headerObj.kid === 'string' ? headerObj.kid : null,
    issuer: typeof payloadObj.iss === 'string' ? payloadObj.iss : null,
    subject: typeof payloadObj.sub === 'string' ? payloadObj.sub : null,
    audience: aud,
    iat,
    nbf,
    exp,
    timingStatus,
    headerJson: hDec.text,
    payloadJson: pDec.text,
    signaturePresent: Boolean(sPart && sPart.length > 0),
    failedSegment: null,
    error: null,
  };
}
