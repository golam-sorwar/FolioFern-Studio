/** Pure offline helpers for UUID v4/v7 generation, timezone-aware timestamps, and cron builder/next-runs. */

/* ─────────────────────────── UUID v4 & v7 ─────────────────────────── */

export type UuidVersion = 'v4' | 'v7';

function randomBytes(count: number): Uint8Array {
  const bytes = new Uint8Array(count);
  if (typeof crypto !== 'undefined' && typeof crypto.getRandomValues === 'function') {
    crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < count; i += 1) bytes[i] = Math.floor(Math.random() * 256);
  }
  return bytes;
}

function bytesToUuid(bytes: Uint8Array): string {
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

/** Generates a canonical lowercase RFC 9562 UUID v4 or time-ordered UUID v7. */
export function generateUuid(version: UuidVersion = 'v4', nowMs: number = Date.now()): string {
  const bytes = randomBytes(16);
  if (version === 'v7') {
    const ts = BigInt(Math.max(0, Math.floor(nowMs)));
    bytes[0] = Number((ts >> 40n) & 0xffn);
    bytes[1] = Number((ts >> 32n) & 0xffn);
    bytes[2] = Number((ts >> 24n) & 0xffn);
    bytes[3] = Number((ts >> 16n) & 0xffn);
    bytes[4] = Number((ts >> 8n) & 0xffn);
    bytes[5] = Number(ts & 0xffn);
    bytes[6] = ((bytes[6] ?? 0) & 0x0f) | 0x70; // version 7
  } else {
    bytes[6] = ((bytes[6] ?? 0) & 0x0f) | 0x40; // version 4
  }
  bytes[8] = ((bytes[8] ?? 0) & 0x3f) | 0x80; // RFC 4122/9562 variant 10xx
  return bytesToUuid(bytes);
}

export function generateUuidBatch(
  version: UuidVersion,
  count: number,
  nowMs: number = Date.now(),
): { ok: true; ids: string[] } | { ok: false; error: string } {
  if (!Number.isInteger(count) || count < 1 || count > 500) {
    return { ok: false, error: 'Enter a whole count between 1 and 500.' };
  }
  const ids = Array.from({ length: count }, (_, i) => generateUuid(version, nowMs + (version === 'v7' ? 0 : i)));
  return { ok: true, ids };
}

export function validateUuidBits(uuid: string): { valid: boolean; version: number | null; variant: string | null } {
  const clean = uuid.replace(/-/g, '').toLowerCase();
  if (!/^[0-9a-f]{32}$/.test(clean)) return { valid: false, version: null, variant: null };
  const versionNibble = Number.parseInt(clean.charAt(12), 16);
  const variantNibble = Number.parseInt(clean.charAt(16), 16);
  const variant =
    (variantNibble & 0x8) === 0
      ? 'NCS'
      : (variantNibble & 0xc) === 0x8
        ? 'RFC'
        : (variantNibble & 0xe) === 0xc
          ? 'Microsoft'
          : 'Future';
  return { valid: (versionNibble === 4 || versionNibble === 7) && variant === 'RFC', version: versionNibble, variant };
}

export function formatUuidList(
  ids: readonly string[],
  options: { uppercase: boolean; hyphens: boolean; format: 'text' | 'csv' | 'json' },
): string {
  const formatted = ids.map((id) => {
    const base = options.hyphens ? id : id.replace(/-/g, '');
    return options.uppercase ? base.toUpperCase() : base.toLowerCase();
  });
  if (options.format === 'json') return JSON.stringify(formatted, null, 2);
  if (options.format === 'csv') return ['uuid', ...formatted.map((v) => `"${v}"`)].join('\n');
  return formatted.join('\n');
}

/* ─────────────────────────── Timestamp converter ─────────────────────────── */

export type TimestampInputKind = 'auto' | 'seconds' | 'milliseconds' | 'iso' | 'local';

export const COMMON_TIMEZONES = [
  'UTC',
  'America/New_York',
  'America/Chicago',
  'America/Denver',
  'America/Los_Angeles',
  'Europe/London',
  'Europe/Paris',
  'Europe/Berlin',
  'Asia/Dhaka',
  'Asia/Kolkata',
  'Asia/Singapore',
  'Asia/Tokyo',
  'Australia/Sydney',
] as const;

export interface ZoneParts {
  year: number;
  month: number;
  day: number;
  hour: number;
  minute: number;
  second: number;
  offsetMinutes: number;
  offsetLabel: string;
  formatted: string;
}

export function formatOffsetMinutes(minutes: number): string {
  const sign = minutes >= 0 ? '+' : '-';
  const abs = Math.abs(Math.round(minutes));
  const h = String(Math.floor(abs / 60)).padStart(2, '0');
  const m = String(abs % 60).padStart(2, '0');
  return `UTC${sign}${h}:${m}`;
}

export function getZoneParts(ms: number, timeZone: string): ZoneParts | null {
  try {
    const dtf = new Intl.DateTimeFormat('en-CA', {
      timeZone,
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
      hourCycle: 'h23',
    });
    const parts = dtf.formatToParts(new Date(ms));
    const map: Record<string, number> = {};
    for (const p of parts) {
      if (p.type !== 'literal') map[p.type] = Number.parseInt(p.value, 10);
    }
    const year = map.year!;
    const month = map.month!;
    const day = map.day!;
    const hour = map.hour === 24 ? 0 : map.hour!;
    const minute = map.minute!;
    const second = map.second!;
    const asUtcMs = Date.UTC(year, month - 1, day, hour, minute, second);
    const wholeSecMs = Math.floor(ms / 1000) * 1000;
    const offsetMinutes = Math.round((asUtcMs - wholeSecMs) / 60_000);
    const offsetLabel = formatOffsetMinutes(offsetMinutes);
    const formatted = `${String(year).padStart(4, '0')}-${String(month).padStart(2, '0')}-${String(day).padStart(2, '0')} ${String(hour).padStart(2, '0')}:${String(minute).padStart(2, '0')}:${String(second).padStart(2, '0')} ${offsetLabel}`;
    return { year, month, day, hour, minute, second, offsetMinutes, offsetLabel, formatted };
  } catch {
    return null;
  }
}

export type LocalTimeResolution =
  | { status: 'unique'; ms: number; offsetLabel: string }
  | { status: 'ambiguous'; candidates: { ms: number; offsetLabel: string }[] }
  | { status: 'nonexistent'; message: string };

/** Resolves a wall-clock YYYY-MM-DD HH:mm(:ss)? in an IANA timezone, detecting DST fall-back ambiguity and spring-forward gaps. */
export function resolveLocalInZone(
  year: number,
  month: number,
  day: number,
  hour: number,
  minute: number,
  second: number,
  timeZone: string,
): LocalTimeResolution {
  const targetUtc = Date.UTC(year, month - 1, day, hour, minute, second);
  const probes = [-14, -12, -10, -8, -6, -4, -2, 0, 2, 4, 6, 8, 10, 12, 14];
  const matches = new Map<number, string>();
  for (const hOff of probes) {
    const guess = targetUtc - hOff * 3_600_000;
    const p = getZoneParts(guess, timeZone);
    if (!p) continue;
    const corrected = targetUtc - p.offsetMinutes * 60_000;
    const verify = getZoneParts(corrected, timeZone);
    if (
      verify &&
      verify.year === year &&
      verify.month === month &&
      verify.day === day &&
      verify.hour === hour &&
      verify.minute === minute &&
      verify.second === second
    ) {
      matches.set(corrected, verify.offsetLabel);
    }
  }
  const sorted = Array.from(matches.entries())
    .sort((a, b) => a[0] - b[0])
    .map(([ms, offsetLabel]) => ({ ms, offsetLabel }));
  if (sorted.length === 1) return { status: 'unique', ms: sorted[0]!.ms, offsetLabel: sorted[0]!.offsetLabel };
  if (sorted.length > 1) return { status: 'ambiguous', candidates: sorted };
  return {
    status: 'nonexistent',
    message: `That local wall-clock time does not exist in ${timeZone} (skipped during a clock change).`,
  };
}

export interface TimestampConverted {
  ok: true;
  ms: number;
  usedKind: 'seconds' | 'milliseconds' | 'iso' | 'local';
  utcIso: string;
  localFormatted: string;
  zoneFormatted: string;
  zoneOffset: string;
  unixSeconds: number;
  unixMilliseconds: number;
  warnings: string[];
  candidates?: { ms: number; offsetLabel: string; utcIso: string }[];
}

export function convertTimestamp(
  raw: string,
  kind: TimestampInputKind = 'auto',
  timeZone = 'UTC',
): TimestampConverted | { ok: false; error: string } {
  const text = raw.trim();
  if (!text) return { ok: false, error: 'Enter a Unix timestamp, ISO 8601 date, or local date/time.' };

  if (kind === 'local' || (kind === 'auto' && /^\d{4}-\d{2}-\d{2}[ T]\d{2}:\d{2}(?::\d{2})?$/.test(text))) {
    const m = /^(\d{4})-(\d{2})-(\d{2})[ T](\d{2}):(\d{2})(?::(\d{2}))?$/.exec(text);
    if (!m) return { ok: false, error: 'Use YYYY-MM-DD HH:mm or YYYY-MM-DD HH:mm:ss for local date/time.' };
    const [, ys, msStr, ds, hs, mins, ss = '0'] = m;
    const res = resolveLocalInZone(Number(ys), Number(msStr), Number(ds), Number(hs), Number(mins), Number(ss), timeZone);
    if (res.status === 'nonexistent') return { ok: false, error: res.message };
    const ms = res.status === 'unique' ? res.ms : res.candidates[0]!.ms;
    const zp = getZoneParts(ms, timeZone);
    const warnings =
      res.status === 'ambiguous'
        ? [`Ambiguous local time in ${timeZone}: matches ${res.candidates.map((c) => c.offsetLabel).join(' and ')}.`]
        : [];
    return {
      ok: true,
      ms,
      usedKind: 'local',
      utcIso: new Date(ms).toISOString(),
      localFormatted: new Date(ms).toLocaleString(),
      zoneFormatted: zp?.formatted ?? new Date(ms).toISOString(),
      zoneOffset: zp?.offsetLabel ?? 'UTC+00:00',
      unixSeconds: ms / 1000,
      unixMilliseconds: ms,
      warnings,
      ...(res.status === 'ambiguous'
        ? { candidates: res.candidates.map((c) => ({ ...c, utcIso: new Date(c.ms).toISOString() })) }
        : {}),
    };
  }

  if (kind === 'iso' || (kind === 'auto' && /^\d{4}-\d{2}-\d{2}T/.test(text))) {
    const ms = Date.parse(text);
    if (!Number.isFinite(ms)) return { ok: false, error: 'Could not parse ISO 8601 date/time.' };
    const zp = getZoneParts(ms, timeZone);
    return {
      ok: true,
      ms,
      usedKind: 'iso',
      utcIso: new Date(ms).toISOString(),
      localFormatted: new Date(ms).toLocaleString(),
      zoneFormatted: zp?.formatted ?? new Date(ms).toISOString(),
      zoneOffset: zp?.offsetLabel ?? 'UTC+00:00',
      unixSeconds: ms / 1000,
      unixMilliseconds: ms,
      warnings: [],
    };
  }

  if (!/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/.test(text)) {
    return { ok: false, error: 'Enter a numeric Unix timestamp, ISO 8601 string, or YYYY-MM-DD HH:mm.' };
  }
  const num = Number(text);
  if (!Number.isFinite(num)) return { ok: false, error: 'Timestamp number is out of range.' };
  if (kind === 'auto' && Math.abs(num) >= 1e14) {
    return { ok: false, error: 'This looks like microseconds or nanoseconds. Enter seconds or milliseconds.' };
  }
  const used: 'seconds' | 'milliseconds' = kind === 'auto' ? (Math.abs(num) >= 1e11 ? 'milliseconds' : 'seconds') : kind;
  const [digits, power = '0'] = text.toLowerCase().split('e');
  const ms = used === 'seconds' ? Number(digits + 'e' + (Number(power) + 3)) : num;
  if (!Number.isFinite(ms) || Math.abs(ms) > 8.64e15) {
    return { ok: false, error: 'Timestamp is outside the valid calendar range.' };
  }
  const roundedMs = Math.round(ms);
  const warnings = !Number.isInteger(ms)
    ? ['Fractional milliseconds were rounded to the nearest millisecond for calendar display.']
    : [];
  const zp = getZoneParts(roundedMs, timeZone);
  return {
    ok: true,
    ms: roundedMs,
    usedKind: used,
    utcIso: new Date(roundedMs).toISOString(),
    localFormatted: new Date(roundedMs).toLocaleString(),
    zoneFormatted: zp?.formatted ?? new Date(roundedMs).toISOString(),
    zoneOffset: zp?.offsetLabel ?? 'UTC+00:00',
    unixSeconds: ms / 1000,
    unixMilliseconds: ms,
    warnings,
  };
}

export interface BatchTimestampRow {
  row: number;
  raw: string;
  ok: boolean;
  utcIso: string | null;
  zoneFormatted: string | null;
  error: string | null;
}

export function convertTimestampBatch(
  text: string,
  kind: TimestampInputKind,
  timeZone: string,
  maxRows = 500,
): { rows: BatchTimestampRow[]; truncated: boolean } {
  const lines = text.replace(/\r\n?/g, '\n').split('\n');
  const truncated = lines.length > maxRows;
  const rows: BatchTimestampRow[] = [];
  for (let i = 0; i < Math.min(lines.length, maxRows); i += 1) {
    const raw = lines[i]!.trim();
    if (!raw) continue;
    const res = convertTimestamp(raw, kind, timeZone);
    if (res.ok) {
      rows.push({ row: i + 1, raw, ok: true, utcIso: res.utcIso, zoneFormatted: res.zoneFormatted, error: null });
    } else {
      rows.push({ row: i + 1, raw, ok: false, utcIso: null, zoneFormatted: null, error: res.error });
    }
  }
  return { rows, truncated };
}

/* ─────────────────────────── Cron builder & next runs ─────────────────────────── */

export interface CronFieldMeta {
  label: string;
  min: number;
  max: number;
  names?: readonly string[];
  first?: number;
}

export const CRON_FIELDS: readonly CronFieldMeta[] = [
  { label: 'Minute', min: 0, max: 59 },
  { label: 'Hour', min: 0, max: 23 },
  { label: 'Day of month', min: 1, max: 31 },
  {
    label: 'Month',
    min: 1,
    max: 12,
    names: ['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec'],
    first: 1,
  },
  { label: 'Day of week', min: 0, max: 7, names: ['sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat'], first: 0 },
];

function parseCronToken(word: string, field: CronFieldMeta): number | null {
  const idx = field.names?.indexOf(word.toLowerCase()) ?? -1;
  if (idx >= 0) return idx + (field.first ?? 0);
  if (!/^\d+$/.test(word)) return null;
  const n = Number(word);
  return n >= field.min && n <= field.max ? n : null;
}

export function parseCronFieldSet(
  expr: string,
  field: CronFieldMeta,
): { ok: true; values: Set<number>; wildcard: boolean } | { ok: false; error: string } {
  const values = new Set<number>();
  const trimmed = expr.trim();
  if (!trimmed) return { ok: false, error: `${field.label} cannot be empty.` };
  const wildcard = trimmed === '*';

  for (const item of trimmed.split(',')) {
    const [range = '', stepStr, ...extra] = item.split('/');
    if (extra.length) return { ok: false, error: `${field.label} “${item}” has too many slashes.` };
    let step = 1;
    if (stepStr !== undefined) {
      if (!/^\d+$/.test(stepStr) || Number(stepStr) < 1) {
        return { ok: false, error: `${field.label} step “${stepStr}” must be a positive integer.` };
      }
      step = Number(stepStr);
    }
    let start: number;
    let end: number;
    if (range === '*') {
      start = field.min;
      end = field.max;
    } else if (range.includes('-')) {
      const [fromStr = '', toStr = '', ...more] = range.split('-');
      if (more.length) return { ok: false, error: `${field.label} range “${range}” is invalid.` };
      const from = parseCronToken(fromStr, field);
      const to = parseCronToken(toStr, field);
      if (from === null || to === null || from > to) {
        return { ok: false, error: `${field.label} range “${range}” must be between ${field.min} and ${field.max}.` };
      }
      start = from;
      end = to;
    } else {
      const single = parseCronToken(range, field);
      if (single === null) {
        return { ok: false, error: `${field.label} “${range}” is not valid (${field.min}–${field.max}).` };
      }
      start = single;
      end = stepStr !== undefined ? field.max : single;
    }
    for (let v = start; v <= end; v += step) {
      // Day-of-week 7 aliases Sunday (0).
      values.add(field.label === 'Day of week' && v === 7 ? 0 : v);
    }
  }
  return { ok: true, values, wildcard };
}

export interface CronOccurrence {
  ms: number;
  utcIso: string;
  formatted: string;
  offsetLabel: string;
}

export function computeCronNextRuns(
  expr: string,
  fromMs: number = Date.now(),
  timeZone = 'UTC',
  count = 5,
): { ok: true; runs: CronOccurrence[]; note: string } | { ok: false; error: string } {
  const parts = expr.trim().split(/\s+/).filter(Boolean);
  if (parts.length !== 5) {
    return { ok: false, error: 'Standard cron expects 5 fields: minute hour day-of-month month day-of-week.' };
  }
  const parsed = parts.map((p, i) => parseCronFieldSet(p, CRON_FIELDS[i]!));
  for (const r of parsed) {
    if (!r.ok) return { ok: false, error: r.error };
  }
  const [minSet, hourSet, domSet, monSet, dowSet] = parsed as { ok: true; values: Set<number>; wildcard: boolean }[];
  const useOr = !domSet!.wildcard && !dowSet!.wildcard;
  const note = useOr
    ? 'Both day-of-month and day-of-week are restricted: a date matches when either matches (standard Vixie cron OR rule).'
    : 'Matches when all restricted fields match in the selected timezone. Preview only — never schedules a job.';

  const runs: CronOccurrence[] = [];
  // Start at the next whole minute strictly after fromMs.
  let cursor = Math.floor(fromMs / 60_000) * 60_000 + 60_000;
  const maxSteps = 525_600 * 2; // Up to 2 years of minute checks (fast jump skips non-matching hours/days).
  let steps = 0;

  while (runs.length < count && steps < maxSteps) {
    const zp = getZoneParts(cursor, timeZone);
    if (!zp) return { ok: false, error: `Unknown timezone “${timeZone}”.` };
    if (!monSet!.values.has(zp.month)) {
      cursor += 86_400_000;
      steps += 1440;
      continue;
    }
    const dow = new Date(Date.UTC(zp.year, zp.month - 1, zp.day)).getUTCDay();
    const domMatch = domSet!.values.has(zp.day);
    const dowMatch = dowSet!.values.has(dow);
    const dayMatches = useOr ? domMatch || dowMatch : domMatch && dowMatch;
    if (!dayMatches) {
      cursor += 3_600_000;
      steps += 60;
      continue;
    }
    if (!hourSet!.values.has(zp.hour)) {
      cursor += (60 - zp.minute) * 60_000;
      steps += 60 - zp.minute;
      continue;
    }
    if (minSet!.values.has(zp.minute)) {
      runs.push({
        ms: cursor,
        utcIso: new Date(cursor).toISOString(),
        formatted: zp.formatted,
        offsetLabel: zp.offsetLabel,
      });
    }
    cursor += 60_000;
    steps += 1;
  }

  return { ok: true, runs, note };
}

export interface CronBuilderState {
  minute: string;
  hour: string;
  dayOfMonth: string;
  month: string;
  dayOfWeek: string;
}

export function cronToBuilderState(expr: string): CronBuilderState | null {
  const parts = expr.trim().split(/\s+/).filter(Boolean);
  if (parts.length !== 5) return null;
  const simple = /^(?:\*|\*\/\d+|\d+|\d+-\d+)$/;
  if (!parts.every((p) => simple.test(p))) return null;
  return {
    minute: parts[0]!,
    hour: parts[1]!,
    dayOfMonth: parts[2]!,
    month: parts[3]!,
    dayOfWeek: parts[4]!,
  };
}

export function builderStateToCron(state: CronBuilderState): string {
  return `${state.minute} ${state.hour} ${state.dayOfMonth} ${state.month} ${state.dayOfWeek}`;
}
