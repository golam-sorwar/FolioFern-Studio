/** Pure offline helpers for QR & Barcodes: extended QR payloads, EAN-13 check digit helper, print sizing, and batch CSV/JSON validation. */
import { validateEan13, computeEan13CheckDigit } from '@/lib/devtools';

export function buildEmailQrPayload(to: string, subject: string, body: string): string {
  const params: string[] = [];
  if (subject.trim()) params.push(`subject=${encodeURIComponent(subject.trim())}`);
  if (body.trim()) params.push(`body=${encodeURIComponent(body.trim())}`);
  return `mailto:${encodeURIComponent(to.trim()).replace(/%40/g, '@')}${params.length ? '?' + params.join('&') : ''}`;
}

export function buildPhoneQrPayload(phone: string): string {
  const clean = phone.trim().replace(/[^0-9+*#()\- ]/g, '');
  return clean ? `tel:${clean}` : '';
}

export function buildSmsQrPayload(phone: string, message: string): string {
  const clean = phone.trim().replace(/[^0-9+*#()\- ]/g, '');
  if (!clean) return '';
  return message.trim() ? `SMSTO:${clean}:${message.trim()}` : `SMSTO:${clean}`;
}

function escapeIcsText(text: string): string {
  return text
    .replace(/\\/g, '\\\\')
    .replace(/\r?\n/g, '\\n')
    .replace(/([;,])/g, '\\$1');
}

function toIcsUtc(isoOrLocal: string): string {
  const ms = Date.parse(isoOrLocal);
  if (!Number.isFinite(ms)) return '';
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getUTCFullYear()}${pad(d.getUTCMonth() + 1)}${pad(d.getUTCDate())}T${pad(d.getUTCHours())}${pad(d.getUTCMinutes())}${pad(d.getUTCSeconds())}Z`;
}

export function buildCalendarQrPayload(fields: { summary: string; start: string; end?: string; location?: string }): string {
  if (!fields.summary.trim() || !fields.start.trim()) return '';
  const startUtc = toIcsUtc(fields.start);
  if (!startUtc) return '';
  const endUtc = fields.end?.trim() ? toIcsUtc(fields.end) : '';
  const lines = ['BEGIN:VEVENT', `SUMMARY:${escapeIcsText(fields.summary.trim())}`, `DTSTART:${startUtc}`];
  if (endUtc) lines.push(`DTEND:${endUtc}`);
  if (fields.location?.trim()) lines.push(`LOCATION:${escapeIcsText(fields.location.trim())}`);
  lines.push('END:VEVENT');
  return lines.join('\n');
}

/** Suggests the complete 13-digit EAN-13 string when given 12 digits. */
export function calculateMissingEan13Digit(twelveDigits: string): string | null {
  const digit = computeEan13CheckDigit(twelveDigits);
  if (digit === null) return null;
  return `${twelveDigits.replace(/[\s-]/g, '')}${digit}`;
}

export interface PrintDimensions {
  moduleScalePx: number;
  targetPixels: number;
  achievedWidthMm: number;
}

export function computePrintDimensions(targetWidthMm: number, dpi: number, moduleCount: number): PrintDimensions {
  const safeMm = Math.max(10, Math.min(300, Number.isFinite(targetWidthMm) ? targetWidthMm : 40));
  const safeDpi = Math.max(72, Math.min(1200, Number.isFinite(dpi) ? dpi : 300));
  const safeModules = Math.max(21, moduleCount);
  const targetPixels = Math.round((safeMm / 25.4) * safeDpi);
  const moduleScalePx = Math.max(1, Math.floor(targetPixels / safeModules));
  const actualPixels = moduleScalePx * safeModules;
  const achievedWidthMm = Number(((actualPixels / safeDpi) * 25.4).toFixed(2));
  return { moduleScalePx, targetPixels: actualPixels, achievedWidthMm };
}

/* ─────────────────────────── Batch import & sheet capacity ─────────────────────────── */

export type BatchSymbology = 'qr' | 'ean13' | 'code128';

export interface BatchRowValidation {
  row: number;
  payload: string;
  label: string;
  fileName: string;
  copies: number;
  valid: boolean;
  error: string | null;
  warning: string | null;
}

export interface BatchValidationSummary {
  rows: BatchRowValidation[];
  validCount: number;
  invalidCount: number;
  totalLabels: number;
  duplicateNames: number;
}

function sanitizeFileStem(raw: string, fallback: string): string {
  const cleaned = raw
    .trim()
    .replace(/[<>:"/\\|?*\x00-\x1f]/g, '_')
    .slice(0, 64);
  return cleaned || fallback;
}

export function parseBatchInput(
  raw: string,
  symbology: BatchSymbology,
  maxRows = 500,
): { ok: true; summary: BatchValidationSummary; truncated: boolean } | { ok: false; error: string } {
  if (raw.length > 2_000_000) return { ok: false, error: 'Use a batch up to 2 million characters.' };
  const trimmed = raw.trim();
  if (!trimmed) return { ok: false, error: 'Paste or import a CSV table or JSON records array.' };

  let records: { row: number; payload: string; label: string; fileName: string; copies: number; lostZeroWarning: boolean }[] = [];
  if (trimmed.startsWith('[')) {
    let parsed: unknown;
    try {
      parsed = JSON.parse(trimmed);
    } catch {
      return { ok: false, error: 'JSON batch input is invalid.' };
    }
    if (!Array.isArray(parsed)) return { ok: false, error: 'Expected a JSON array of records.' };
    for (let i = 0; i < Math.min(parsed.length, maxRows); i += 1) {
      const item = parsed[i] as Record<string, unknown> | null;
      if (!item || typeof item !== 'object') {
        records.push({ row: i + 1, payload: '', label: '', fileName: '', copies: 1, lostZeroWarning: false });
        continue;
      }
      const rawVal = item.payload ?? item.code ?? item.value ?? '';
      const lostZeroWarning = typeof rawVal === 'number';
      records.push({
        row: i + 1,
        payload: typeof rawVal === 'string' || typeof rawVal === 'number' ? String(rawVal) : '',
        label: typeof item.label === 'string' ? item.label : '',
        fileName: typeof item.fileName === 'string' ? item.fileName : '',
        copies: item.copies === undefined ? 1 : typeof item.copies === 'number' ? item.copies : 0,
        lostZeroWarning,
      });
    }
    const truncated = parsed.length > maxRows;
    return { ok: true, summary: validateBatchRecords(records, symbology), truncated };
  }

  // A quoted delimiter must never silently shorten the value encoded in a label.
  const splitRow = (line: string) => {
    const fields: string[] = [];
    const field = /,[ \t]*(?:"((?:[^"]|"")*)"|([^",]*))[ \t]*(?=,|$)/y;
    const source = ',' + line;
    let offset = 0;
    do {
      field.lastIndex = offset;
      const match = field.exec(source);
      if (!match) return null;
      fields.push(match[1] !== undefined ? match[1].replace(/""/g, '"') : match[2]!.trim());
      if (field.lastIndex === source.length) break;
      if (field.lastIndex === offset) return null;
      offset = field.lastIndex;
    } while (offset < source.length);
    return fields;
  };
  const lines = trimmed
    .replace(/\r\n?/g, '\n')
    .split('\n')
    .filter((l) => l.trim().length > 0);
  const parsedRows = lines.slice(0, maxRows + 1).map(splitRow);
  if (parsedRows.some((row) => !row)) return { ok: false, error: 'Check the CSV quotes. Use one line per record.' };
  const firstCols = parsedRows[0]!.map((c) => c.trim().toLowerCase());
  const hasHeader = firstCols.some((c) => ['payload', 'code', 'value', 'label', 'filename', 'copies'].includes(c));
  const payloadIdx = hasHeader
    ? Math.max(
        0,
        firstCols.findIndex((c) => ['payload', 'code', 'value'].includes(c)),
      )
    : 0;
  const labelIdx = hasHeader ? firstCols.findIndex((c) => c === 'label') : 1;
  const fileIdx = hasHeader ? firstCols.findIndex((c) => c === 'filename') : 2;
  const copiesIdx = hasHeader ? firstCols.findIndex((c) => c === 'copies') : 3;

  const dataLines = hasHeader ? lines.slice(1) : lines;
  const truncated = dataLines.length > maxRows;
  records = dataLines.slice(0, maxRows).map((_, i) => {
    const cols = parsedRows[i + (hasHeader ? 1 : 0)]!;
    const rawCopies = copiesIdx >= 0 && cols[copiesIdx] ? Number(cols[copiesIdx]) : 1;
    return {
      row: i + (hasHeader ? 2 : 1),
      payload: cols[payloadIdx] ?? '',
      label: labelIdx >= 0 ? (cols[labelIdx] ?? '') : '',
      fileName: fileIdx >= 0 ? (cols[fileIdx] ?? '') : '',
      copies: rawCopies,
      lostZeroWarning: false,
    };
  });

  return { ok: true, summary: validateBatchRecords(records, symbology), truncated };
}

function validateBatchRecords(
  records: { row: number; payload: string; label: string; fileName: string; copies: number; lostZeroWarning: boolean }[],
  symbology: BatchSymbology,
): BatchValidationSummary {
  const usedNames = new Map<string, number>();
  let validCount = 0;
  let invalidCount = 0;
  let totalLabels = 0;
  let duplicateNames = 0;

  const rows: BatchRowValidation[] = records.map((rec) => {
    let valid = true;
    let error: string | null = null;
    if (!Number.isInteger(rec.copies) || rec.copies < 1 || rec.copies > 100) {
      valid = false;
      error = 'Copies must be a whole number from 1 to 100.';
    } else if (!rec.payload.trim()) {
      valid = false;
      error = 'Empty payload.';
    } else if (symbology === 'ean13') {
      const check = validateEan13(rec.payload);
      if (!check.valid) {
        valid = false;
        error = check.error ?? 'Invalid EAN-13 code.';
      }
    } else if (symbology === 'code128') {
      if (rec.payload.length > 80) {
        valid = false;
        error = 'Code 128 exceeds 80 characters.';
      } else if (!/^[\x20-\x7e]+$/.test(rec.payload)) {
        valid = false;
        error = 'Code 128 supports printable ASCII characters only.';
      }
    }

    const baseStem = sanitizeFileStem(rec.fileName || rec.label || `row-${rec.row}`, `row-${rec.row}`);
    const seen = (usedNames.get(baseStem) ?? 0) + 1;
    usedNames.set(baseStem, seen);
    if (seen > 1) duplicateNames += 1;
    const fileName = seen === 1 ? baseStem : `${baseStem}-${seen}`;

    if (valid) {
      validCount += 1;
      totalLabels += rec.copies;
    } else {
      invalidCount += 1;
    }

    const warning = rec.lostZeroWarning
      ? 'JSON numeric value may have dropped leading zeros. Use a string instead.'
      : seen > 1
        ? `Duplicate output name resolved as “${fileName}”.`
        : null;

    return {
      row: rec.row,
      payload: rec.payload,
      label: rec.label,
      fileName,
      copies: rec.copies,
      valid,
      error,
      warning,
    };
  });

  return { rows, validCount, invalidCount, totalLabels, duplicateNames };
}

export interface SheetLayoutResult {
  perPage: number;
  pageCount: number;
  cellWidthMm: number;
  cellHeightMm: number;
  fits: boolean;
  reason: string | null;
}

export function calculateSheetCapacity(params: {
  pageWidthMm: number;
  pageHeightMm: number;
  marginMm: number;
  gapMm: number;
  columns: number;
  rows: number;
  totalLabels: number;
  startSlot?: number;
}): SheetLayoutResult {
  const cols = Math.max(1, Math.floor(params.columns));
  const rows = Math.max(1, Math.floor(params.rows));
  const perPage = cols * rows;
  const usableW = params.pageWidthMm - params.marginMm * 2 - params.gapMm * (cols - 1);
  const usableH = params.pageHeightMm - params.marginMm * 2 - params.gapMm * (rows - 1);
  const cellWidthMm = usableW / cols;
  const cellHeightMm = usableH / rows;
  if (cellWidthMm < 10 || cellHeightMm < 10) {
    return {
      perPage,
      pageCount: 0,
      cellWidthMm: Number(cellWidthMm.toFixed(1)),
      cellHeightMm: Number(cellHeightMm.toFixed(1)),
      fits: false,
      reason: 'Cells are smaller than 10 mm. Reduce rows, columns, margins, or gaps.',
    };
  }
  const offset = Math.max(0, Math.min(perPage - 1, Math.floor((params.startSlot ?? 1) - 1)));
  const pageCount = params.totalLabels > 0 ? Math.ceil((params.totalLabels + offset) / perPage) : 0;
  return {
    perPage,
    pageCount,
    cellWidthMm: Number(cellWidthMm.toFixed(1)),
    cellHeightMm: Number(cellHeightMm.toFixed(1)),
    fits: true,
    reason: null,
  };
}
