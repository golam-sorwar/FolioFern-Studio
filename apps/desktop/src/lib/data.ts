/** Pure data types, column mapping, virtual windowing, and reversible stacks for Data Studio. */
import type { Warning } from '@/bindings/Warning';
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
  },
  sourceName: string,
): DataTable {
  const columns = Math.max(0, found.columns, ...found.cells.map((c) => c.column + 1));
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
      handles: [a.leftHandle, a.rightHandle].filter(Boolean).map(String),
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
      handles: [a.handle, a.rightHandle].filter(Boolean).map(String),
      params: { steps: a.steps ?? [], options: a.options ?? {}, table: a.table ?? null, rightTable: a.rightTable ?? null },
    },
    dataLoadProfile: {
      kind: 'data.loadProfile',
      handles: a.handle ? [String(a.handle)] : [],
      params: {},
    },
    dataSaveProfile: {
      kind: 'data.saveProfile',
      handles: [],
      saveGrant: a.grant ? String(a.grant) : undefined,
      params: { profile: a.profile ?? {} },
    },
    dataExport: {
      kind: 'data.export',
      handles: [],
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

/** Filters reconcile entries by match status and free-text query across keys, values, diffs, reasons, and row numbers. */
export function filterEntries(entries: ReconcileEntry[], filter: EntryFilter): ReconcileEntry[] {
  const status = filter.status && filter.status !== 'all' ? filter.status : null;
  const query = filter.query?.trim().toLowerCase() ?? '';

  return entries.filter((entry) => {
    if (status && entry.status !== status) return false;
    if (!query) return true;

    const haystacks: string[] = [
      entry.id,
      entry.status,
      entry.reason,
      ...entry.keyValues,
      entry.currency ?? '',
      entry.leftAmount ?? '',
      entry.rightAmount ?? '',
      entry.decision?.note ?? '',
    ];

    for (const loc of entry.leftRows) {
      haystacks.push(`left row ${loc.sourceRow}`, String(loc.sourceRow), loc.sheet ?? '');
    }
    for (const loc of entry.rightRows) {
      haystacks.push(`right row ${loc.sourceRow}`, String(loc.sourceRow), loc.sheet ?? '');
    }
    for (const row of entry.leftValues) {
      for (const [k, v] of Object.entries(row)) haystacks.push(k, v);
    }
    for (const row of entry.rightValues) {
      for (const [k, v] of Object.entries(row)) haystacks.push(k, v);
    }
    for (const diff of entry.diffs) {
      haystacks.push(diff.leftColumn, diff.rightColumn, diff.leftValue, diff.rightValue, diff.reason, diff.delta ?? '');
    }

    return haystacks.some((part) => part.toLowerCase().includes(query));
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

function applyDecisionToEntry(entry: ReconcileEntry, decision: ManualDecision | undefined): ReconcileEntry {
  if (!decision) {
    return { ...entry, decision: null };
  }

  const next: ReconcileEntry = { ...entry, decision };
  const hasLeft = entry.leftRows.length > 0;
  const hasRight = entry.rightRows.length > 0;

  if (entry.status === 'changed') {
    next.status = 'matched';
  } else if (entry.status === 'ambiguous') {
    if (hasLeft && hasRight) {
      next.status = 'matched';
    } else if (hasLeft) {
      next.status = 'left-only';
    } else if (hasRight) {
      next.status = 'right-only';
    }
  }

  return next;
}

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

  const decisionByEntry = new Map<string, ManualDecision>();
  for (const decision of decisions) {
    decisionByEntry.set(decision.entryId, decision);
  }

  let matched = 0;
  let changed = 0;
  let leftOnly = 0;
  let rightOnly = 0;
  let ambiguousGroups = 0;
  let ambiguousLeftRows = 0;
  let ambiguousRightRows = 0;
  let invalidLeftRows = 0;
  let invalidRightRows = 0;

  const nextEntries = base.entries.map((baseEntry) => {
    const decision = decisionByEntry.get(baseEntry.id);
    const updated = applyDecisionToEntry(baseEntry, decision);
    const leftCount = baseEntry.leftRows.length;
    const rightCount = baseEntry.rightRows.length;

    if (baseEntry.status === 'ambiguous' && decision) {
      if (typeof decision.action === 'object' && 'pair-rows' in decision.action) {
        const paired = leftCount > 0 && rightCount > 0 ? 1 : 0;
        matched += paired;
        leftOnly += Math.max(0, leftCount - paired);
        rightOnly += Math.max(0, rightCount - paired);
      } else {
        const paired = Math.min(leftCount, rightCount);
        matched += paired;
        leftOnly += leftCount - paired;
        rightOnly += rightCount - paired;
      }
      return updated;
    }

    switch (updated.status) {
      case 'matched':
        matched += Math.max(1, Math.min(leftCount || 1, rightCount || 1));
        break;
      case 'changed':
        changed += Math.max(1, Math.min(leftCount || 1, rightCount || 1));
        break;
      case 'left-only':
        leftOnly += Math.max(1, leftCount);
        break;
      case 'right-only':
        rightOnly += Math.max(1, rightCount);
        break;
      case 'ambiguous':
        ambiguousGroups += 1;
        ambiguousLeftRows += leftCount;
        ambiguousRightRows += rightCount;
        break;
      case 'invalid':
        invalidLeftRows += leftCount;
        invalidRightRows += rightCount;
        break;
    }

    return updated;
  });

  const leftAccountedRows = matched + changed + leftOnly + ambiguousLeftRows + invalidLeftRows;
  const rightAccountedRows = matched + changed + rightOnly + ambiguousRightRows + invalidRightRows;

  return {
    ...base,
    summary: {
      leftTotalRows: base.summary.leftTotalRows,
      rightTotalRows: base.summary.rightTotalRows,
      leftAccountedRows,
      rightAccountedRows,
      matched,
      changed,
      leftOnly,
      rightOnly,
      ambiguousGroups,
      ambiguousLeftRows,
      ambiguousRightRows,
      invalidLeftRows,
      invalidRightRows,
      currencyTotals: base.summary.currencyTotals.map((t) => ({ ...t })),
    },
    entries: nextEntries,
  };
}

/** Creates an immutable decision history rooted at the base reconcile report. */
export function createDecisionStack(base: ReconcileReport): DecisionStack {
  const initialDecisions = base.entries.map((entry) => entry.decision).filter((d): d is ManualDecision => d !== null);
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
  const nextDecisions = [...stack.decisions.filter((d) => d.entryId !== decision.entryId), { ...decision }];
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
