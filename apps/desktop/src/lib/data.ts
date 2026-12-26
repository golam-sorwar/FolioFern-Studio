/** Pure data types, column mapping, virtual windowing, and reversible stacks for Data Studio. */
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Warning } from '@/bindings/Warning';
import { reviewedTotals } from '@/lib/amounts';
import { call } from '@/lib/bridge';

export type DataSourceKind =
  'csv' | 'tsv' | 'xlsx' | 'json' | 'xml' | 'html' | 'markdown' | 'clipboard' | 'pdf-table' | 'ocr-table';

export type DataCellType = 'text' | 'number' | 'decimal' | 'date' | 'boolean' | 'empty';

export interface DataImportOptions {
  sheet: string | null;
  delimiter: string | null;
  encoding: string | null;
  headerRow: number | null;
  hasHeader: boolean;
  recordPath: string | null;
  dateConvention: string | null;
}

export interface DataColumnMeta {
  index: number;
  name: string;
  inferred: DataCellType;
  emptyCount: number;
  hasLeadingZeros: boolean;
  hasLongDigits: boolean;
}

export interface DataRow {
  sourceRow: number;
  cells: string[];
  formulas?: Array<string | null>;
  doubtful?: number[];
}

export interface DataTable {
  sourceName: string;
  sourceKind: DataSourceKind;
  sheetName: string | null;
  availableSheets: string[];
  delimiter: string | null;
  encoding: string;
  dateConvention: string;
  headers: string[];
  columns: DataColumnMeta[];
  rows: DataRow[];
  warnings: Warning[];
}

/** Reviewed PDF table cells, kept in order, with the pages they came from. */
export function tableFromPdf(
  found: {
    name: string;
    columns: number;
    cells: { row: number; column: number; text: string; doubt: string }[];
    parts: { page: number }[];
    notes?: string[];
  },
  sourceName: string,
): DataTable {
  const columns = found.cells.reduce((max, cell) => Math.max(max, cell.column + 1), Math.max(0, found.columns));
  const rowCount = found.cells.reduce((max, c) => Math.max(max, c.row + 1), 0);
  const grid = Array.from({ length: rowCount }, () => Array<string>(columns).fill(''));
  const doubts = new Map<number, number[]>();
  for (const cell of found.cells) {
    const row = grid[cell.row];
    if (!row || cell.column < 0 || cell.column >= columns) continue;
    row[cell.column] = cell.text;
    if (cell.doubt) {
      const at = doubts.get(cell.row) ?? [];
      at.push(cell.column);
      doubts.set(cell.row, at);
    }
  }
  const headers = Array.from({ length: columns }, (_, i) => `Column ${i + 1}`);
  const pages = [...new Set(found.parts.map((p) => p.page + 1))].filter((p) => p > 0).sort((a, b) => a - b);
  let doubtCount = 0;
  const rows: DataRow[] = grid.map((cells, row) => {
    const doubtful = doubts.get(row);
    doubtCount += doubtful?.length ?? 0;
    return { sourceRow: row + 1, cells, ...(doubtful ? { doubtful } : {}) };
  });
  const where = pages.length ? `pages ${pages.join(', ')} of ${sourceName}` : sourceName;
  const look = doubtCount === 1 ? '1 cell still needs a look' : `${doubtCount} cells still need a look`;
  return {
    sourceName,
    sourceKind: 'pdf-table',
    sheetName: found.name,
    availableSheets: found.name ? [found.name] : [],
    delimiter: null,
    encoding: 'utf-8',
    dateConvention: 'ymd',
    headers,
    columns: headers.map((name, index) => ({
      index,
      name,
      inferred: 'text',
      emptyCount: rows.filter((r) => !r.cells[index]).length,
      hasLeadingZeros: false,
      hasLongDigits: false,
    })),
    rows,
    warnings: [
      {
        code: 'Source',
        detail: doubtCount ? `${where}. ${look}.` : `${where}.`,
      },
      ...(found.notes ?? []).map((detail) => ({ code: 'table-note', detail })),
    ],
  };
}

export interface ColumnMapping {
  left: string;
  right: string;
  isKey: boolean;
  isAmount: boolean;
  isDate: boolean;
  isCurrency: boolean;
  isPhone: boolean;
}

export interface ReconcileOptions {
  version: number;
  mappings: ColumnMapping[];
  trim: boolean;
  ignoreCase: boolean;
  normalizePhone: boolean;
  defaultCountryCode: string | null;
  dateWindowDays: number | null;
  amountTolerance: string | null;
  defaultCurrency: string | null;
  requireMatchingCurrency: boolean;
}

export type MatchStatus = 'matched' | 'changed' | 'left-only' | 'right-only' | 'ambiguous' | 'invalid';

export interface FieldDiff {
  leftColumn: string;
  rightColumn: string;
  leftValue: string;
  rightValue: string;
  reason: string;
  delta: string | null;
}

export interface RowLocation {
  side: string;
  rowIndex: number;
  sourceRow: number;
  sheet: string | null;
}

export type DecisionAction =
  | 'accept-left'
  | 'accept-right'
  | 'mark-matched'
  | { 'pair-rows': { left_source_row: number; right_source_row: number } }
  | 'ignore';

export interface ManualDecision {
  entryId: string;
  action: DecisionAction;
  note: string;
}

export interface CurrencyTotal {
  currency: string;
  leftTotal: string;
  rightTotal: string;
  difference: string;
  matchedTotal: string;
  changedLeftTotal: string;
  changedRightTotal: string;
}

export interface ReconcileSummary {
  leftTotalRows: number;
  rightTotalRows: number;
  leftAccountedRows: number;
  rightAccountedRows: number;
  matched: number;
  changed: number;
  leftOnly: number;
  rightOnly: number;
  ambiguousGroups: number;
  ambiguousLeftRows: number;
  ambiguousRightRows: number;
  invalidLeftRows: number;
  invalidRightRows: number;
  currencyTotals: CurrencyTotal[];
}

/** Two rows of one repeated key that belong together, by their places in the entry. */
export interface RowPair {
  left: number;
  right: number;
  diffs: FieldDiff[];
}

export interface ReconcileEntry {
  id: string;
  status: MatchStatus;
  keyValues: string[];
  leftRows: RowLocation[];
  rightRows: RowLocation[];
  leftValues: Array<Record<string, string>>;
  rightValues: Array<Record<string, string>>;
  diffs: FieldDiff[];
  reason: string;
  currency: string | null;
  leftAmount: string | null;
  rightAmount: string | null;
  decision: ManualDecision | null;
  /** For a repeated key: the rows the engine would put together. */
  pairs?: RowPair[];
  /** One pair or left-over row taken out of a repeated key. */
  split?: boolean;
}

export interface ReconcileReport {
  version: number;
  leftSource: string;
  rightSource: string;
  options: ReconcileOptions;
  summary: ReconcileSummary;
  entries: ReconcileEntry[];
  warnings: Warning[];
}

export type FilterOp =
  'equals' | 'not-equals' | 'contains' | 'starts-with' | 'ends-with' | 'greater-than' | 'less-than' | 'empty' | 'not-empty';

export interface FilterCondition {
  column: string;
  op: FilterOp;
  value: string;
}

export type JoinKind = 'inner' | 'left' | 'full';

export type TransformStep =
  | { op: 'sort'; column: string; descending: boolean; numeric: boolean }
  | { op: 'filter'; conditions: FilterCondition[]; matchAll: boolean }
  | { op: 'remove-duplicates'; columns: string[]; keepLast: boolean }
  | { op: 'split-column'; column: string; delimiter: string; into: string[] }
  | { op: 'merge-columns'; columns: string[]; separator: string; into: string }
  | { op: 'find-replace'; column: string | null; find: string; replace: string; caseSensitive: boolean; regex: boolean }
  | { op: 'normalize-date'; column: string; inputConvention: string }
  | { op: 'normalize-phone'; column: string; defaultCountryCode: string }
  | { op: 'join'; leftKey: string; rightKey: string; kind: JoinKind; prefix: string }
  | { op: 'append' };

export interface ReconcileProfile {
  version: number;
  name: string;
  options: ReconcileOptions;
}

export interface VirtualWindow {
  start: number;
  end: number;
  offsetY: number;
  totalHeight: number;
}

export interface DecisionStack {
  base: ReconcileReport;
  past: ManualDecision[][];
  decisions: ManualDecision[];
  future: ManualDecision[][];
  report: ReconcileReport;
}

export interface TransformStack {
  past: TransformStep[][];
  steps: TransformStep[];
  future: TransformStep[][];
}

export interface EntryFilter {
  status?: MatchStatus | 'all';
  query?: string;
}

type RawBridgeCall = (name: string, args?: Record<string, unknown>) => Promise<unknown>;

/** Calls a broker command by name without coupling to commands not yet in the generated union. */
export async function invokeDataCommand<T>(name: string, args?: Record<string, unknown>): Promise<T> {
  const a = args ?? {};
  const map: Record<string, { kind: string; handles: string[]; saveGrant?: string; params: Record<string, unknown> }> = {
    dataLoad: {
      kind: 'data.import',
      handles: a.handle ? [String(a.handle)] : [],
      params: { options: a.options ?? {} },
    },
    dataPaste: {
      kind: 'data.paste',
      handles: [],
      params: { text: a.text ?? '' },
    },
    dataReconcile: {
      kind: 'data.reconcile',
      handles: [a.leftTable ? null : a.leftHandle, a.rightTable ? null : a.rightHandle].filter(Boolean).map(String),
      params: {
        options: a.options ?? {},
        leftOptions: a.leftOptions ?? {},
        rightOptions: a.rightOptions ?? {},
        leftTable: a.leftTable ?? null,
        rightTable: a.rightTable ?? null,
      },
    },
    dataTransform: {
      kind: 'data.transform',
      handles: [a.table ? null : a.handle, a.rightTable ? null : a.rightHandle].filter(Boolean).map(String),
      params: { steps: a.steps ?? [], options: a.options ?? {}, table: a.table ?? null, rightTable: a.rightTable ?? null },
    },
    dataLoadProfile: {
      kind: 'data.loadProfile',
      handles: a.handle ? [String(a.handle)] : [],
      params: {},
    },
    dataSaveProfile: {
      kind: 'data.saveProfile',
      handles: Array.isArray(a.origins) ? a.origins.map(String) : [],
      saveGrant: a.grant ? String(a.grant) : undefined,
      params: { profile: a.profile ?? {} },
    },
    dataExport: {
      kind: 'data.export',
      handles: Array.isArray(a.origins) ? a.origins.map(String) : [],
      saveGrant: a.grant ? String(a.grant) : undefined,
      params: { format: a.format ?? 'xlsx', report: a.report ?? {} },
    },
  };
  const mapped = map[name];
  if (mapped) {
    return (await call('runTool', {
      kind: mapped.kind,
      handles: mapped.handles,
      params: mapped.params,
      ...(mapped.saveGrant ? { saveGrant: mapped.saveGrant } : {}),
    })) as T;
  }
  const raw = call as unknown as RawBridgeCall;
  return (await raw(name, args)) as T;
}

export function defaultImportOptions(): DataImportOptions {
  return {
    sheet: null,
    delimiter: null,
    encoding: null,
    headerRow: null,
    hasHeader: true,
    recordPath: null,
    dateConvention: null,
  };
}

/** Exact comparison defaults: every normalization and tolerance is off until explicitly turned on. */
export function defaultReconcileOptions(mappings: ColumnMapping[] = []): ReconcileOptions {
  return {
    version: 1,
    mappings,
    trim: false,
    ignoreCase: false,
    normalizePhone: false,
    defaultCountryCode: null,
    dateWindowDays: null,
    amountTolerance: null,
    defaultCurrency: null,
    requireMatchingCurrency: false,
  };
}

type ColumnRole = 'key' | 'amount' | 'date' | 'currency' | 'phone' | null;

const DATE_TOKENS = new Set(['date', 'day', 'posted', 'posting', 'issued', 'issue', 'due', 'created', 'timestamp', 'time']);
const CURRENCY_TOKENS = new Set(['currency', 'ccy', 'curr', 'iso']);
const PHONE_TOKENS = new Set(['phone', 'tel', 'telephone', 'mobile', 'cell', 'fax']);
const AMOUNT_TOKENS = new Set([
  'amount',
  'amt',
  'total',
  'price',
  'value',
  'balance',
  'net',
  'gross',
  'subtotal',
  'sum',
  'debit',
  'credit',
  'paid',
  'cost',
  'fee',
  'charge',
]);
const KEY_TOKENS = new Set([
  'id',
  'key',
  'ref',
  'reference',
  'invoice',
  'inv',
  'order',
  'tx',
  'txn',
  'transaction',
  'sku',
  'code',
  'no',
  'num',
  'number',
  'receipt',
  'voucher',
  'account',
  'record',
  'doc',
]);
const STRONG_KEY_TOKENS = new Set([
  'id',
  'key',
  'ref',
  'reference',
  'invoice',
  'inv',
  'order',
  'tx',
  'txn',
  'transaction',
  'sku',
]);

function tokenizeHeader(name: string): string[] {
  return name
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, ' ')
    .trim()
    .split(/\s+/)
    .filter(Boolean);
}

function normalizeHeader(name: string): string {
  return tokenizeHeader(name).join('');
}

function detectRole(name: string): ColumnRole {
  const tokens = tokenizeHeader(name);
  if (!tokens.length) return null;
  if (tokens.some((t) => DATE_TOKENS.has(t))) return 'date';
  if (tokens.some((t) => CURRENCY_TOKENS.has(t))) return 'currency';
  if (tokens.some((t) => PHONE_TOKENS.has(t))) return 'phone';
  if (tokens.some((t) => AMOUNT_TOKENS.has(t))) return 'amount';
  if (tokens.some((t) => KEY_TOKENS.has(t))) return 'key';
  return null;
}

function isStrongKeyHeader(name: string): boolean {
  return tokenizeHeader(name).some((t) => STRONG_KEY_TOKENS.has(t));
}

function buildMapping(left: string, right: string, role: ColumnRole): ColumnMapping {
  return {
    left,
    right,
    isKey: role === 'key',
    isAmount: role === 'amount',
    isDate: role === 'date',
    isCurrency: role === 'currency',
    isPhone: role === 'phone',
  };
}

/** Auto-maps exact, normalized, and role-compatible headers while guessing key, amount, date, currency, and phone roles. */
export function suggestMappings(leftHeaders: string[], rightHeaders: string[]): ColumnMapping[] {
  const usedRight = new Set<number>();
  const pairedLeft = new Map<number, number>();

  // Pass 1: exact header name match.
  for (let li = 0; li < leftHeaders.length; li++) {
    const lh = leftHeaders[li];
    if (!lh) continue;
    const ri = rightHeaders.findIndex((rh, idx) => !usedRight.has(idx) && rh === lh);
    if (ri >= 0) {
      pairedLeft.set(li, ri);
      usedRight.add(ri);
    }
  }

  // Pass 2: normalized match (case, camelCase, punctuation, and whitespace differences).
  const rightNorms = rightHeaders.map(normalizeHeader);
  for (let li = 0; li < leftHeaders.length; li++) {
    if (pairedLeft.has(li)) continue;
    const lh = leftHeaders[li];
    if (!lh) continue;
    const norm = normalizeHeader(lh);
    if (!norm) continue;
    const ri = rightNorms.findIndex((rn, idx) => !usedRight.has(idx) && rn === norm);
    if (ri >= 0) {
      pairedLeft.set(li, ri);
      usedRight.add(ri);
    }
  }

  // Pass 3: semantic role match for renamed columns (e.g. Invoice No <-> Ref, Total <-> Amount, Ccy <-> Currency).
  const rightRoles = rightHeaders.map(detectRole);
  for (let li = 0; li < leftHeaders.length; li++) {
    if (pairedLeft.has(li)) continue;
    const lh = leftHeaders[li];
    if (!lh) continue;
    const role = detectRole(lh);
    if (!role) continue;
    const ri = rightRoles.findIndex((rr, idx) => !usedRight.has(idx) && rr === role);
    if (ri >= 0) {
      pairedLeft.set(li, ri);
      usedRight.add(ri);
    }
  }

  const mappings: ColumnMapping[] = [];
  for (let li = 0; li < leftHeaders.length; li++) {
    const ri = pairedLeft.get(li);
    if (ri === undefined) continue;
    const left = leftHeaders[li];
    const right = rightHeaders[ri];
    if (left === undefined || right === undefined) continue;
    const role = detectRole(left) ?? detectRole(right);
    mappings.push(buildMapping(left, right, role));
  }

  // If multiple key-like columns matched, prefer the strongest primary identifier unless none is strong.
  const keyIndices = mappings.map((m, i) => (m.isKey ? i : -1)).filter((i) => i >= 0);
  if (keyIndices.length > 1) {
    const strong = keyIndices.filter((i) => {
      const m = mappings[i];
      return m ? isStrongKeyHeader(m.left) || isStrongKeyHeader(m.right) : false;
    });
    const keep = strong.length ? new Set(strong) : new Set([keyIndices[0]!]);
    for (const i of keyIndices) {
      const m = mappings[i];
      if (m && !keep.has(i)) m.isKey = false;
    }
  }

  return mappings;
}

/** Returns plain-English errors for missing headers or incomplete column mappings. */
export function validateRequiredHeaders(mappings: ColumnMapping[], leftHeaders: string[], rightHeaders: string[]): string[] {
  const errors: string[] = [];
  if (!mappings.length) {
    errors.push('Map at least one column before comparing.');
    return errors;
  }

  const leftSet = new Set(leftHeaders);
  const rightSet = new Set(rightHeaders);
  const seen = new Set<string>();
  let hasKey = false;

  for (const mapping of mappings) {
    if (mapping.isKey) hasKey = true;

    if (!mapping.left.trim()) {
      const msg = 'Choose a left column for every mapping.';
      if (!seen.has(msg)) {
        seen.add(msg);
        errors.push(msg);
      }
    } else if (!leftSet.has(mapping.left)) {
      const msg = `Left column "${mapping.left}" is missing from the left table.`;
      if (!seen.has(msg)) {
        seen.add(msg);
        errors.push(msg);
      }
    }

    if (!mapping.right.trim()) {
      const msg = 'Choose a right column for every mapping.';
      if (!seen.has(msg)) {
        seen.add(msg);
        errors.push(msg);
      }
    } else if (!rightSet.has(mapping.right)) {
      const msg = `Right column "${mapping.right}" is missing from the right table.`;
      if (!seen.has(msg)) {
        seen.add(msg);
        errors.push(msg);
      }
    }
  }

  if (!hasKey) {
    errors.push('Mark at least one mapped column as a Key to match rows.');
  }

  return errors;
}

/** Computes the visible row slice so large tables never render all rows in the DOM. */
export function sliceWindow(
  totalRows: number,
  scrollTop: number,
  viewportHeight: number,
  rowHeight: number,
  overscan = 5,
): VirtualWindow {
  const safeTotal = Math.max(0, Math.floor(totalRows));
  const safeRowHeight = Math.max(1, rowHeight);
  const safeViewport = Math.max(0, viewportHeight);
  const safeOverscan = Math.max(0, Math.floor(overscan));
  const totalHeight = safeTotal * safeRowHeight;

  if (safeTotal === 0) {
    return { start: 0, end: 0, offsetY: 0, totalHeight: 0 };
  }

  const maxScroll = Math.max(0, totalHeight - safeViewport);
  const clampedScroll = Math.max(0, Math.min(scrollTop, maxScroll));
  const firstVisible = Math.floor(clampedScroll / safeRowHeight);
  const visibleCount = Math.ceil(safeViewport / safeRowHeight);
  const start = Math.max(0, firstVisible - safeOverscan);
  const end = Math.min(safeTotal, firstVisible + visibleCount + safeOverscan);

  return {
    start,
    end,
    offsetY: start * safeRowHeight,
    totalHeight,
  };
}

/** Whether two loaded tables hold the same columns and rows, without building one large JSON string. */
function sameStringArray(a: string[] | undefined, b: string[] | undefined): boolean {
  if (a === b) return true;
  if (!a || !b || a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
}

function sameOptionalArray<T>(a: T[] | undefined, b: T[] | undefined, same: (x: T, y: T) => boolean): boolean {
  if (a === b) return true;
  if (!a || !b || a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (!same(a[i]!, b[i]!)) return false;
  return true;
}

export function sameTableContent(a: DataTable, b: DataTable): boolean {
  if (!sameStringArray(a.headers, b.headers) || a.rows.length !== b.rows.length) return false;
  for (let i = 0; i < a.rows.length; i++) {
    const left = a.rows[i]!;
    const right = b.rows[i]!;
    if (left.sourceRow !== right.sourceRow || !sameStringArray(left.cells, right.cells)) return false;
    if (
      !sameOptionalArray(left.formulas, right.formulas, (x, y) => x === y) ||
      !sameOptionalArray(left.doubtful, right.doubtful, (x, y) => x === y)
    )
      return false;
  }
  return true;
}

/** Filters reconcile entries by match status and free-text query across keys, values, diffs, reasons, and row numbers. */
export function filterEntries(entries: ReconcileEntry[], filter: EntryFilter): ReconcileEntry[] {
  const status = filter.status && filter.status !== 'all' ? filter.status : null;
  const query = filter.query?.trim().toLowerCase() ?? '';

  return entries.filter((entry) => {
    if (status && entry.status !== status) return false;
    if (!query) return true;

    const has = (part: string | null | undefined) => Boolean(part) && part!.toLowerCase().includes(query);
    if (
      has(entry.id) ||
      has(entry.status) ||
      has(entry.reason) ||
      entry.keyValues.some(has) ||
      has(entry.currency) ||
      has(entry.leftAmount) ||
      has(entry.rightAmount) ||
      has(entry.decision?.note)
    )
      return true;

    for (const loc of entry.leftRows) {
      if (has(`left row ${loc.sourceRow}`) || has(String(loc.sourceRow)) || has(loc.sheet)) return true;
    }
    for (const loc of entry.rightRows) {
      if (has(`right row ${loc.sourceRow}`) || has(String(loc.sourceRow)) || has(loc.sheet)) return true;
    }
    for (const row of entry.leftValues) {
      for (const [k, v] of Object.entries(row)) if (has(k) || has(v)) return true;
    }
    for (const row of entry.rightValues) {
      for (const [k, v] of Object.entries(row)) if (has(k) || has(v)) return true;
    }
    for (const diff of entry.diffs) {
      if (
        has(diff.leftColumn) ||
        has(diff.rightColumn) ||
        has(diff.leftValue) ||
        has(diff.rightValue) ||
        has(diff.reason) ||
        has(diff.delta)
      )
        return true;
    }
    return false;
  });
}

/** Verifies that every left and right input row is accounted for exactly once in the summary. */
export function reconcileSummaryInvariant(summary: ReconcileSummary): boolean {
  const leftSum = summary.matched + summary.changed + summary.leftOnly + summary.ambiguousLeftRows + summary.invalidLeftRows;
  const rightSum = summary.matched + summary.changed + summary.rightOnly + summary.ambiguousRightRows + summary.invalidRightRows;

  return (
    summary.leftAccountedRows === summary.leftTotalRows &&
    summary.rightAccountedRows === summary.rightTotalRows &&
    leftSum === summary.leftTotalRows &&
    rightSum === summary.rightTotalRows
  );
}

/** What differs between two rows, as text. Used only when the engine gave no pairs. */
function differences(entry: ReconcileEntry, left: number, right: number, mappings: ColumnMapping[]): FieldDiff[] {
  return mappings
    .filter((m) => !m.isKey)
    .flatMap((m) => {
      const leftValue = entry.leftValues[left]?.[m.left] ?? '';
      const rightValue = entry.rightValues[right]?.[m.right] ?? '';
      if (leftValue === rightValue) return [];
      return [{ leftColumn: m.left, rightColumn: m.right, leftValue, rightValue, reason: 'Value differs', delta: null }];
    });
}

/** One entry for each pair and each left-over row, so that deciding on a repeated key hides no row. */
function splitGroup(entry: ReconcileEntry, decision: ManualDecision, mappings: ColumnMapping[]): ReconcileEntry[] {
  let pairs: RowPair[];
  if (typeof decision.action === 'object') {
    const chosen = decision.action['pair-rows'];
    const left = entry.leftRows.findIndex((r) => r.sourceRow === chosen.left_source_row);
    const right = entry.rightRows.findIndex((r) => r.sourceRow === chosen.right_source_row);
    if (left < 0 || right < 0) return [{ ...entry, decision }];
    const known = entry.pairs?.find((p) => p.left === left && p.right === right);
    pairs = [known ?? { left, right, diffs: differences(entry, left, right, mappings) }];
  } else {
    pairs =
      entry.pairs ??
      entry.leftRows
        .slice(0, entry.rightRows.length)
        .map((_, i) => ({ left: i, right: i, diffs: differences(entry, i, i, mappings) }));
  }

  const part = (
    left: number | null,
    right: number | null,
    status: MatchStatus,
    reason: string,
    diffs: FieldDiff[] = [],
  ): ReconcileEntry => ({
    ...entry,
    status,
    reason,
    diffs,
    pairs: undefined,
    split: true,
    leftRows: left === null ? [] : [entry.leftRows[left]!],
    leftValues: left === null ? [] : [entry.leftValues[left]!],
    rightRows: right === null ? [] : [entry.rightRows[right]!],
    rightValues: right === null ? [] : [entry.rightValues[right]!],
    // The amounts are worked out again from the rows when the report is saved.
    leftAmount: null,
    rightAmount: null,
  });
  const usedLeft = new Set(pairs.map((p) => p.left));
  const usedRight = new Set(pairs.map((p) => p.right));
  const parts = [
    ...pairs.map((p) =>
      p.diffs.length
        ? part(p.left, p.right, 'changed', `Paired from a repeated key; ${p.diffs.length} field(s) differ`, p.diffs)
        : part(p.left, p.right, 'matched', 'Paired from a repeated key'),
    ),
    ...entry.leftRows.flatMap((_, i) =>
      usedLeft.has(i) ? [] : [part(i, null, 'left-only', 'Repeated key with no partner on the right')],
    ),
    ...entry.rightRows.flatMap((_, i) =>
      usedRight.has(i) ? [] : [part(null, i, 'right-only', 'Repeated key with no partner on the left')],
    ),
  ];
  // The first keeps the group's name; the others are numbered after it.
  return parts.map((p, i) => {
    const id = i ? `${entry.id}-${i + 1}` : entry.id;
    return { ...p, id, decision: { ...decision, entryId: id } };
  });
}

/** Applies the decisions in the order they were made, then counts what there is. */
function recalculateReport(base: ReconcileReport, decisions: ManualDecision[]): ReconcileReport {
  if (!decisions.length) {
    return {
      ...base,
      summary: {
        ...base.summary,
        currencyTotals: base.summary.currencyTotals.map((t) => ({ ...t })),
      },
      entries: base.entries.map((entry) => ({ ...entry, decision: entry.decision ? { ...entry.decision } : null })),
    };
  }

  const originals = new Map(base.entries.map((entry) => [entry.id, entry]));
  const became = new Map<string, ReconcileEntry[]>();
  const origin = new Map<string, string>();
  for (const decision of decisions) {
    const home = origin.get(decision.entryId) ?? decision.entryId;
    const original = originals.get(home);
    if (!original) continue;
    let list = became.get(home) ?? [{ ...original, decision: null }];
    const at = list.findIndex((e) => e.id === decision.entryId);
    const entry = list[at];
    if (!entry) continue;
    // Ignoring sets nothing right, so it leaves a row or a group where it was.
    const resolves = decision.action !== 'ignore';
    if (entry.status === 'ambiguous' && resolves) {
      const parts = splitGroup(entry, decision, base.options.mappings);
      for (const p of parts) origin.set(p.id, home);
      list = [...list.slice(0, at), ...parts, ...list.slice(at + 1)];
    } else {
      list[at] = { ...entry, decision, status: entry.status === 'changed' && resolves ? 'matched' : entry.status };
    }
    became.set(home, list);
  }

  const summary = {
    ...base.summary,
    matched: 0,
    changed: 0,
    leftOnly: 0,
    rightOnly: 0,
    ambiguousGroups: 0,
    ambiguousLeftRows: 0,
    ambiguousRightRows: 0,
    invalidLeftRows: 0,
    invalidRightRows: 0,
  };
  const entries = base.entries.flatMap((entry) => became.get(entry.id) ?? [{ ...entry, decision: null }]);
  for (const entry of entries) {
    const left = entry.leftRows.length;
    const right = entry.rightRows.length;
    switch (entry.status) {
      case 'matched':
        summary.matched += Math.max(1, Math.min(left || 1, right || 1));
        break;
      case 'changed':
        summary.changed += Math.max(1, Math.min(left || 1, right || 1));
        break;
      case 'left-only':
        summary.leftOnly += Math.max(1, left);
        break;
      case 'right-only':
        summary.rightOnly += Math.max(1, right);
        break;
      case 'ambiguous':
        summary.ambiguousGroups += 1;
        summary.ambiguousLeftRows += left;
        summary.ambiguousRightRows += right;
        break;
      case 'invalid':
        summary.invalidLeftRows += left;
        summary.invalidRightRows += right;
        break;
    }
  }
  const paired = summary.matched + summary.changed;
  summary.leftAccountedRows = paired + summary.leftOnly + summary.ambiguousLeftRows + summary.invalidLeftRows;
  summary.rightAccountedRows = paired + summary.rightOnly + summary.ambiguousRightRows + summary.invalidRightRows;

  summary.currencyTotals = reviewedTotals(base, entries);

  return { ...base, summary, entries };
}

/** Creates an immutable decision history rooted at the base reconcile report. */
export function createDecisionStack(base: ReconcileReport, kept?: ManualDecision[]): DecisionStack {
  const initialDecisions = kept ?? base.entries.map((entry) => entry.decision).filter((d): d is ManualDecision => d !== null);
  return {
    base,
    past: [],
    decisions: initialDecisions,
    future: [],
    report: recalculateReport(base, initialDecisions),
  };
}

/** Applies a manual review decision and clears redo history. */
export function pushDecision(stack: DecisionStack, decision: ManualDecision): DecisionStack {
  // A later decision replaces the earlier one, except the one that split a repeated key.
  const repeated = stack.base.entries.some((e) => e.id === decision.entryId && e.status === 'ambiguous');
  const split = repeated ? stack.decisions.findIndex((d) => d.entryId === decision.entryId && d.action !== 'ignore') : -1;
  const nextDecisions = [...stack.decisions.filter((d, i) => d.entryId !== decision.entryId || i === split), { ...decision }];
  return {
    base: stack.base,
    past: [...stack.past, stack.decisions],
    decisions: nextDecisions,
    future: [],
    report: recalculateReport(stack.base, nextDecisions),
  };
}

/** Reverts the most recent manual decision, restoring the exact previous counts and entries. */
export function undoDecision(stack: DecisionStack): DecisionStack {
  if (!stack.past.length) return stack;
  const prevDecisions = stack.past[stack.past.length - 1]!;
  return {
    base: stack.base,
    past: stack.past.slice(0, -1),
    decisions: prevDecisions,
    future: [stack.decisions, ...stack.future],
    report: recalculateReport(stack.base, prevDecisions),
  };
}

/** Re-applies the most recently undone manual decision. */
export function redoDecision(stack: DecisionStack): DecisionStack {
  if (!stack.future.length) return stack;
  const nextDecisions = stack.future[0]!;
  return {
    base: stack.base,
    past: [...stack.past, stack.decisions],
    decisions: nextDecisions,
    future: stack.future.slice(1),
    report: recalculateReport(stack.base, nextDecisions),
  };
}

export function canUndoDecision(stack: DecisionStack): boolean {
  return stack.past.length > 0;
}

export function canRedoDecision(stack: DecisionStack): boolean {
  return stack.future.length > 0;
}

/** Creates an immutable transform pipeline with undo/redo history. */
export function createTransformStack(initial: TransformStep[] = []): TransformStack {
  return {
    past: [],
    steps: [...initial],
    future: [],
  };
}

export function addStep(stack: TransformStack, step: TransformStep): TransformStack {
  return {
    past: [...stack.past, stack.steps],
    steps: [...stack.steps, step],
    future: [],
  };
}

export function removeStep(stack: TransformStack, index: number): TransformStack {
  if (index < 0 || index >= stack.steps.length) return stack;
  return {
    past: [...stack.past, stack.steps],
    steps: stack.steps.filter((_, i) => i !== index),
    future: [],
  };
}

export function undoStep(stack: TransformStack): TransformStack {
  if (!stack.past.length) return stack;
  const previous = stack.past[stack.past.length - 1]!;
  return {
    past: stack.past.slice(0, -1),
    steps: previous,
    future: [stack.steps, ...stack.future],
  };
}

export function redoStep(stack: TransformStack): TransformStack {
  if (!stack.future.length) return stack;
  const next = stack.future[0]!;
  return {
    past: [...stack.past, stack.steps],
    steps: next,
    future: stack.future.slice(1),
  };
}

export function canUndoStep(stack: TransformStack): boolean {
  return stack.past.length > 0;
}

export function canRedoStep(stack: TransformStack): boolean {
  return stack.future.length > 0;
}

export function describeTransformStep(step: TransformStep): string {
  switch (step.op) {
    case 'sort':
      return `Sort by ${step.column} (${step.descending ? 'descending' : 'ascending'}${step.numeric ? ', numeric' : ''})`;
    case 'filter':
      return `Filter (${step.conditions.length} ${step.conditions.length === 1 ? 'rule' : 'rules'}, ${step.matchAll ? 'all' : 'any'})`;
    case 'remove-duplicates':
      return `Remove duplicates on ${step.columns.join(', ')} (${step.keepLast ? 'keep last' : 'keep first'})`;
    case 'split-column':
      return `Split ${step.column} by "${step.delimiter}" into ${step.into.join(', ')}`;
    case 'merge-columns':
      return `Merge ${step.columns.join(', ')} into ${step.into}`;
    case 'find-replace':
      return `Replace "${step.find}" with "${step.replace}"${step.column ? ` in ${step.column}` : ''}`;
    case 'normalize-date':
      return `Normalize dates in ${step.column} (${step.inputConvention})`;
    case 'normalize-phone':
      return `Normalize phones in ${step.column} (${step.defaultCountryCode})`;
    case 'join':
      return `${step.kind.toUpperCase()} join on ${step.leftKey} = ${step.rightKey}`;
    case 'append':
      return 'Append rows from right table';
  }
}

export function formatDecisionAction(action: DecisionAction): string {
  if (typeof action === 'object' && 'pair-rows' in action) {
    const pair = action['pair-rows'];
    return `Paired left row ${pair.left_source_row} with right row ${pair.right_source_row}`;
  }
  switch (action) {
    case 'accept-left':
      return 'Accepted left';
    case 'accept-right':
      return 'Accepted right';
    case 'mark-matched':
      return 'Marked matched';
    case 'ignore':
      return 'Ignored';
  }
}

export function formatRowLocations(leftRows: RowLocation[], rightRows: RowLocation[]): string {
  const fmt = (side: string, rows: RowLocation[]) =>
    rows.map((r) => `${side} row ${r.sourceRow}${r.sheet ? ` (${r.sheet})` : ''}`).join(', ');
  const parts: string[] = [];
  if (leftRows.length) parts.push(fmt('Left', leftRows));
  if (rightRows.length) parts.push(fmt('Right', rightRows));
  return parts.join(' / ') || 'No source row';
}

/** One side of a comparison: the file its rows were read from, if they still are what that file held. */
export interface ComparedSide {
  handle: string | null;
  import: DataImportOptions;
  table: DataTable | null;
}

type TransformDraft = { steps: TransformStep[]; applied: TransformStep[]; saved: boolean };
type Transforms = Record<'left' | 'right', TransformDraft>;
type RecoveredSide = { file: OpenedFile; options: DataImportOptions } | { table: DataTable } | { empty: true };

export interface ComparedFrom {
  left: ComparedSide;
  right: ComparedSide;
  /** Files the tables were taken from. */
  origins: string[];
  /** A recipe can be edited before a comparison exists. */
  base: ReconcileReport | null;
  transforms?: Transforms;
}

/** What was compared and decided when the application last ended unexpectedly. */
export interface RecoveredReview {
  id: string;
  left: RecoveredSide;
  right: RecoveredSide;
  transforms?: Transforms | null;
  options: ReconcileOptions;
  decisions: ManualDecision[];
  check: string;
}

/** A short mark of a result. Decisions name its entries, so they are only applied to the same ones again. */
export function reviewCheck(base: ReconcileReport): string {
  let hash = 0x811c9dc5;
  const write = (text: string) => {
    for (let i = 0; i < text.length; i++) hash = Math.imul(hash ^ text.charCodeAt(i), 0x01000193);
  };
  // Hashing entry by entry hashes the same text as JSON.stringify(base.entries) without one huge copy.
  write('[');
  for (let i = 0; i < base.entries.length; i++) {
    if (i) write(',');
    write(JSON.stringify(base.entries[i]));
  }
  write(']');
  return `${base.entries.length}:${(hash >>> 0).toString(16)}`;
}

/**
 * Has the unsaved decisions of one studio written down, so they survive if the application ends
 * unexpectedly. One request follows another, so that an older state never lands after a newer one.
 */
export function reviewKeeper(review: string): (decisions: ManualDecision[], from: ComparedFrom | null) => Promise<void> {
  /** The comparison that was described already. */
  let described: ComparedFrom | null = null;
  // A failed reply can follow an actual write. Opt-out must also clear that checkpoint.
  let attempted = false;
  let queue: Promise<void> = Promise.resolve();
  async function send(decisions: ManualDecision[], from: ComparedFrom | null): Promise<void> {
    if (!from) {
      if (attempted && !(await call('keepReview', { review, decisions: [] })))
        throw new Error('Recovery could not clear the local copy.');
      attempted = false;
      described = null;
      return;
    }
    attempted = true;
    // With no decisions, omitting the comparison would delete the checkpoint.
    if (decisions.length && described === from && (await call('keepReview', { review, decisions }))) return;
    // A file is named, not copied. Its rows go along only if it no longer reads as it did.
    const say = (rows: boolean) => {
      const side = (s: ComparedSide) => ({ ...s, table: s.handle && !rows ? null : s.table });
      return {
        left: side(from.left),
        right: side(from.right),
        options: from.base?.options ?? defaultReconcileOptions(),
        check: from.base ? reviewCheck(from.base) : '',
        transforms: from.transforms,
        origins: from.origins,
      };
    };
    if (
      !(await call('keepReview', { review, decisions, from: say(false) })) &&
      !(await call('keepReview', { review, decisions, from: say(true) }))
    )
      throw new Error('Recovery could not keep the original rows. Save your work separately.');
    described = from;
  }
  return (decisions, from) => {
    const done = queue.then(() => send(decisions, from));
    queue = done.catch(() => {});
    return done;
  };
}
