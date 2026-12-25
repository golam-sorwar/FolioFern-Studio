import { flushPromises, mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import {
  addStep,
  canRedoDecision,
  canRedoStep,
  canUndoDecision,
  canUndoStep,
  createDecisionStack,
  createTransformStack,
  defaultReconcileOptions,
  filterEntries,
  pushDecision,
  reconcileSummaryInvariant,
  redoDecision,
  redoStep,
  removeStep,
  reviewCheck,
  sameTableContent,
  sliceWindow,
  suggestMappings,
  tableFromPdf,
  undoDecision,
  undoStep,
  validateRequiredHeaders,
  type DataTable,
  type ReconcileEntry,
  type ReconcileReport,
  type TransformStep,
} from '@/lib/data';
import { call } from '@/lib/bridge';
import DataStudio from '@/views/DataStudio.vue';

function buildNineRowFixture(): ReconcileReport {
  // 9 left rows, 9 right rows:
  // - 3 matched (rows 1..3)
  // - 2 changed (rows 4..5)
  // - 1 left-only (left row 6)
  // - 1 right-only (right row 6)
  // - 1 ambiguous group (left rows 7,8 vs right rows 7,8)
  // - 1 invalid left row (left row 9) and 1 invalid right row (right row 9)
  const entries: ReconcileEntry[] = [
    {
      id: 'm-1',
      status: 'matched',
      keyValues: ['000101'],
      leftRows: [{ side: 'left', rowIndex: 0, sourceRow: 2, sheet: null }],
      rightRows: [{ side: 'right', rowIndex: 0, sourceRow: 2, sheet: null }],
      leftValues: [{ InvoiceNo: '000101', Amount: '120.00', Currency: 'EUR' }],
      rightValues: [{ Ref: '000101', Total: '120.00', Ccy: 'EUR' }],
      diffs: [],
      reason: 'Exact match',
      currency: 'EUR',
      leftAmount: '120.00',
      rightAmount: '120.00',
      decision: null,
    },
    {
      id: 'm-2',
      status: 'matched',
      keyValues: ['000102'],
      leftRows: [{ side: 'left', rowIndex: 1, sourceRow: 3, sheet: null }],
      rightRows: [{ side: 'right', rowIndex: 1, sourceRow: 3, sheet: null }],
      leftValues: [{ InvoiceNo: '000102', Amount: '80.00', Currency: 'EUR' }],
      rightValues: [{ Ref: '000102', Total: '80.00', Ccy: 'EUR' }],
      diffs: [],
      reason: 'Exact match',
      currency: 'EUR',
      leftAmount: '80.00',
      rightAmount: '80.00',
      decision: null,
    },
    {
      id: 'm-3',
      status: 'matched',
      keyValues: ['000103'],
      leftRows: [{ side: 'left', rowIndex: 2, sourceRow: 4, sheet: null }],
      rightRows: [{ side: 'right', rowIndex: 2, sourceRow: 4, sheet: null }],
      leftValues: [{ InvoiceNo: '000103', Amount: '50.00', Currency: 'USD' }],
      rightValues: [{ Ref: '000103', Total: '50.00', Ccy: 'USD' }],
      diffs: [],
      reason: 'Exact match',
      currency: 'USD',
      leftAmount: '50.00',
      rightAmount: '50.00',
      decision: null,
    },
    {
      id: 'c-1',
      status: 'changed',
      keyValues: ['000104'],
      leftRows: [{ side: 'left', rowIndex: 3, sourceRow: 5, sheet: null }],
      rightRows: [{ side: 'right', rowIndex: 3, sourceRow: 5, sheet: null }],
      leftValues: [{ InvoiceNo: '000104', Amount: '200.00', Currency: 'EUR' }],
      rightValues: [{ Ref: '000104', Total: '199.50', Ccy: 'EUR' }],
      diffs: [
        {
          leftColumn: 'Amount',
          rightColumn: 'Total',
          leftValue: '200.00',
          rightValue: '199.50',
          reason: 'Amount differs',
          delta: '-0.50',
        },
      ],
      reason: 'Amount differs by -0.50',
      currency: 'EUR',
      leftAmount: '200.00',
      rightAmount: '199.50',
      decision: null,
    },
    {
      id: 'c-2',
      status: 'changed',
      keyValues: ['000105'],
      leftRows: [{ side: 'left', rowIndex: 4, sourceRow: 6, sheet: null }],
      rightRows: [{ side: 'right', rowIndex: 4, sourceRow: 6, sheet: null }],
      leftValues: [{ InvoiceNo: '000105', Amount: '45.00', Currency: 'USD' }],
      rightValues: [{ Ref: '000105', Total: '47.00', Ccy: 'USD' }],
      diffs: [
        {
          leftColumn: 'Amount',
          rightColumn: 'Total',
          leftValue: '45.00',
          rightValue: '47.00',
          reason: 'Amount differs',
          delta: '+2.00',
        },
      ],
      reason: 'Amount differs by +2.00',
      currency: 'USD',
      leftAmount: '45.00',
      rightAmount: '47.00',
      decision: null,
    },
    {
      id: 'l-1',
      status: 'left-only',
      keyValues: ['000106'],
      leftRows: [{ side: 'left', rowIndex: 5, sourceRow: 7, sheet: null }],
      rightRows: [],
      leftValues: [{ InvoiceNo: '000106', Amount: '19.99', Currency: 'EUR' }],
      rightValues: [],
      diffs: [],
      reason: 'Present only in left table',
      currency: 'EUR',
      leftAmount: '19.99',
      rightAmount: null,
      decision: null,
    },
    {
      id: 'r-1',
      status: 'right-only',
      keyValues: ['000107'],
      leftRows: [],
      rightRows: [{ side: 'right', rowIndex: 5, sourceRow: 7, sheet: null }],
      leftValues: [],
      rightValues: [{ Ref: '000107', Total: '29.99', Ccy: 'EUR' }],
      diffs: [],
      reason: 'Present only in right table',
      currency: 'EUR',
      leftAmount: null,
      rightAmount: '29.99',
      decision: null,
    },
    {
      id: 'amb-1',
      status: 'ambiguous',
      keyValues: ['000108'],
      leftRows: [
        { side: 'left', rowIndex: 6, sourceRow: 8, sheet: null },
        { side: 'left', rowIndex: 7, sourceRow: 9, sheet: null },
      ],
      rightRows: [
        { side: 'right', rowIndex: 6, sourceRow: 8, sheet: null },
        { side: 'right', rowIndex: 7, sourceRow: 9, sheet: null },
      ],
      leftValues: [
        { InvoiceNo: '000108', Amount: '75.00', Currency: 'EUR' },
        { InvoiceNo: '000108', Amount: '75.00', Currency: 'EUR' },
      ],
      rightValues: [
        { Ref: '000108', Total: '75.00', Ccy: 'EUR' },
        { Ref: '000108', Total: '75.00', Ccy: 'EUR' },
      ],
      diffs: [],
      reason: 'Duplicate key 000108 on both sides',
      currency: 'EUR',
      leftAmount: '150.00',
      rightAmount: '150.00',
      decision: null,
    },
    {
      id: 'inv-1',
      status: 'invalid',
      keyValues: [''],
      leftRows: [{ side: 'left', rowIndex: 8, sourceRow: 10, sheet: null }],
      rightRows: [{ side: 'right', rowIndex: 8, sourceRow: 10, sheet: null }],
      leftValues: [{ InvoiceNo: '', Amount: 'bad', Currency: 'EUR' }],
      rightValues: [{ Ref: '', Total: 'bad', Ccy: 'EUR' }],
      diffs: [],
      reason: 'Empty key and malformed amount',
      currency: 'EUR',
      leftAmount: null,
      rightAmount: null,
      decision: null,
    },
  ];

  return {
    version: 1,
    leftSource: 'ledger-left.csv',
    rightSource: 'bank-right.csv',
    options: defaultReconcileOptions(),
    summary: {
      leftTotalRows: 9,
      rightTotalRows: 9,
      leftAccountedRows: 9,
      rightAccountedRows: 9,
      matched: 3,
      changed: 2,
      leftOnly: 1,
      rightOnly: 1,
      ambiguousGroups: 1,
      ambiguousLeftRows: 2,
      ambiguousRightRows: 2,
      invalidLeftRows: 1,
      invalidRightRows: 1,
      currencyTotals: [
        {
          currency: 'EUR',
          leftTotal: '569.99',
          rightTotal: '579.49',
          difference: '-9.50',
          matchedTotal: '200.00',
          changedLeftTotal: '200.00',
          changedRightTotal: '199.50',
        },
        {
          currency: 'USD',
          leftTotal: '95.00',
          rightTotal: '97.00',
          difference: '-2.00',
          matchedTotal: '50.00',
          changedLeftTotal: '45.00',
          changedRightTotal: '47.00',
        },
      ],
    },
    entries,
    warnings: [],
  };
}

describe('a reviewed PDF table', () => {
  it('keeps the last reviewed cell in a large PDF without spreading every cell as a call argument', () => {
    const cells = Array.from({ length: 160000 }, (_, i) => ({
      row: Math.floor(i / 16),
      column: i % 16,
      text: String(i),
      doubt: '',
    }));
    const table = tableFromPdf({ name: 'large', columns: 16, parts: [], cells }, 'large.pdf');
    expect(table.rows[9999]?.cells[15]).toBe('159999');
  });

  it('keeps every cell and names the pages it came from', () => {
    const table = tableFromPdf(
      {
        name: 'Prices',
        columns: 2,
        parts: [{ page: 0 }, { page: 2 }],
        cells: [
          { row: 0, column: 0, text: 'Paper', doubt: '' },
          { row: 0, column: 1, text: '4', doubt: '' },
          { row: 1, column: 0, text: 'Ink', doubt: 'unclear' },
          { row: 1, column: 1, text: '', doubt: '' },
        ],
      },
      'scan.pdf',
    );
    expect(table.sourceKind).toBe('pdf-table');
    expect(table.headers).toEqual(['Column 1', 'Column 2']);
    expect(table.rows.map((r) => r.cells)).toEqual([
      ['Paper', '4'],
      ['Ink', ''],
    ]);
    expect(table.rows[1]?.doubtful).toEqual([0]);
    expect(table.warnings[0]?.detail).toContain('pages 1, 3 of scan.pdf');
    expect(table.warnings[0]?.detail).toContain('1 cell still needs a look');
  });
});
describe('column mapping suggestions and validation', () => {
  it('maps reordered and differently named headers and guesses roles accurately', () => {
    const leftHeaders = ['Invoice Date', 'Invoice_No', 'Total', 'Ccy', 'Contact Phone', 'Customer'];
    const rightHeaders = ['Customer', 'Currency', 'Mobile', 'Amount', 'Posted Date', 'Ref'];

    const mappings = suggestMappings(leftHeaders, rightHeaders);

    expect(mappings).toEqual([
      {
        left: 'Invoice Date',
        right: 'Posted Date',
        isKey: false,
        isAmount: false,
        isDate: true,
        isCurrency: false,
        isPhone: false,
      },
      {
        left: 'Invoice_No',
        right: 'Ref',
        isKey: true,
        isAmount: false,
        isDate: false,
        isCurrency: false,
        isPhone: false,
      },
      {
        left: 'Total',
        right: 'Amount',
        isKey: false,
        isAmount: true,
        isDate: false,
        isCurrency: false,
        isPhone: false,
      },
      {
        left: 'Ccy',
        right: 'Currency',
        isKey: false,
        isAmount: false,
        isDate: false,
        isCurrency: true,
        isPhone: false,
      },
      {
        left: 'Contact Phone',
        right: 'Mobile',
        isKey: false,
        isAmount: false,
        isDate: false,
        isCurrency: false,
        isPhone: true,
      },
      {
        left: 'Customer',
        right: 'Customer',
        isKey: false,
        isAmount: false,
        isDate: false,
        isCurrency: false,
        isPhone: false,
      },
    ]);
  });

  it('catches missing left or right headers and missing key columns clearly', () => {
    const errors = validateRequiredHeaders(
      [
        {
          left: 'Invoice_No',
          right: 'MissingRef',
          isKey: false,
          isAmount: false,
          isDate: false,
          isCurrency: false,
          isPhone: false,
        },
        {
          left: 'GhostAmount',
          right: 'Total',
          isKey: false,
          isAmount: true,
          isDate: false,
          isCurrency: false,
          isPhone: false,
        },
      ],
      ['Invoice_No', 'Amount'],
      ['Ref', 'Total'],
    );

    expect(errors).toEqual([
      'Right column "MissingRef" is missing from the right table.',
      'Left column "GhostAmount" is missing from the left table.',
      'Mark at least one mapped column as a Key to match rows.',
    ]);
  });
});

describe('decision stack on the nine-row reconciliation fixture', () => {
  it('resolves an ambiguity and recovers identical counts on undo', () => {
    const base = buildNineRowFixture();
    expect(reconcileSummaryInvariant(base.summary)).toBe(true);

    const initial = createDecisionStack(base);
    expect(canUndoDecision(initial)).toBe(false);
    expect(canRedoDecision(initial)).toBe(false);

    // Pair specific rows inside the 2x2 ambiguous group: 1 matched pair + 1 left-only + 1 right-only.
    const resolved = pushDecision(initial, {
      entryId: 'amb-1',
      action: { 'pair-rows': { left_source_row: 8, right_source_row: 8 } },
      note: 'Confirmed against bank reference',
    });

    expect(canUndoDecision(resolved)).toBe(true);
    expect(resolved.report.summary.ambiguousGroups).toBe(0);
    expect(resolved.report.summary.ambiguousLeftRows).toBe(0);
    expect(resolved.report.summary.ambiguousRightRows).toBe(0);
    expect(resolved.report.summary.matched).toBe(4);
    expect(resolved.report.summary.leftOnly).toBe(2);
    expect(resolved.report.summary.rightOnly).toBe(2);
    expect(reconcileSummaryInvariant(resolved.report.summary)).toBe(true);

    const resolvedEntry = resolved.report.entries.find((e) => e.id === 'amb-1');
    expect(resolvedEntry?.decision?.note).toBe('Confirmed against bank reference');
    expect(resolvedEntry?.status).toBe('matched');

    // Undo restores identical counts and original unresolved state.
    const undone = undoDecision(resolved);
    expect(undone.report.summary).toEqual(base.summary);
    expect(undone.report.entries.find((e) => e.id === 'amb-1')?.status).toBe('ambiguous');
    expect(undone.report.entries.find((e) => e.id === 'amb-1')?.decision).toBeNull();
    expect(canRedoDecision(undone)).toBe(true);

    // Redo re-applies the resolution cleanly.
    const redone = redoDecision(undone);
    expect(redone.report.summary).toEqual(resolved.report.summary);
    expect(reconcileSummaryInvariant(redone.report.summary)).toBe(true);
  });
});

describe('virtualized row windowing', () => {
  it('bounds a 100,000-row table to at most 40 rendered rows with exact geometry', () => {
    const totalRows = 100_000;
    const rowHeight = 32;
    const viewportHeight = 400;
    const overscan = 5;

    const top = sliceWindow(totalRows, 0, viewportHeight, rowHeight, overscan);
    expect(top.totalHeight).toBe(3_200_000);
    expect(top.offsetY).toBe(0);
    expect(top.start).toBe(0);
    expect(top.end - top.start).toBeLessThanOrEqual(40);
    expect(top.end).toBe(18);

    const middleScroll = 50_000 * rowHeight;
    const mid = sliceWindow(totalRows, middleScroll, viewportHeight, rowHeight, overscan);
    expect(mid.totalHeight).toBe(3_200_000);
    expect(mid.start).toBe(49_995);
    expect(mid.end).toBe(50_018);
    expect(mid.end - mid.start).toBe(23);
    expect(mid.end - mid.start).toBeLessThanOrEqual(40);
    expect(mid.offsetY).toBe(49_995 * rowHeight);

    const end = sliceWindow(totalRows, totalRows * rowHeight, viewportHeight, rowHeight, overscan);
    expect(end.totalHeight).toBe(3_200_000);
    expect(end.end).toBe(totalRows);
    expect(end.end - end.start).toBeLessThanOrEqual(40);
    expect(end.offsetY).toBe(end.start * rowHeight);
  });
});

describe('reconcile entry filtering', () => {
  it('filters entries by status and free-text query across values, reasons, and row locations', () => {
    const report = buildNineRowFixture();

    const changedOnly = filterEntries(report.entries, { status: 'changed' });
    expect(changedOnly.map((e) => e.id)).toEqual(['c-1', 'c-2']);

    const usdChanged = filterEntries(report.entries, { status: 'changed', query: 'usd' });
    expect(usdChanged.map((e) => e.id)).toEqual(['c-2']);

    const byReason = filterEntries(report.entries, { status: 'all', query: 'duplicate key' });
    expect(byReason.map((e) => e.id)).toEqual(['amb-1']);

    const byLocation = filterEntries(report.entries, { query: 'left row 7' });
    expect(byLocation.map((e) => e.id)).toEqual(['l-1']);
  });
});

describe('reversible transform stack', () => {
  it('adds, removes, undoes, and redoes transform steps without mutating earlier states', () => {
    const sortStep: TransformStep = { op: 'sort', column: 'InvoiceNo', descending: false, numeric: false };
    const dedupeStep: TransformStep = { op: 'remove-duplicates', columns: ['InvoiceNo'], keepLast: false };
    const dateStep: TransformStep = { op: 'normalize-date', column: 'Date', inputConvention: 'dmy' };

    const s0 = createTransformStack();
    expect(canUndoStep(s0)).toBe(false);
    expect(canRedoStep(s0)).toBe(false);

    const s1 = addStep(s0, sortStep);
    const s2 = addStep(s1, dedupeStep);
    expect(s2.steps).toEqual([sortStep, dedupeStep]);
    expect(s0.steps).toEqual([]);

    const s3 = undoStep(s2);
    expect(s3.steps).toEqual([sortStep]);
    expect(canRedoStep(s3)).toBe(true);

    const s4 = redoStep(s3);
    expect(s4.steps).toEqual([sortStep, dedupeStep]);

    const s5 = removeStep(s4, 0);
    expect(s5.steps).toEqual([dedupeStep]);

    // Adding a step after undo drops stale redo history.
    const s6 = addStep(undoStep(s5), dateStep);
    expect(canRedoStep(s6)).toBe(false);
    expect(s6.steps).toEqual([sortStep, dedupeStep, dateStep]);
  });
});

describe('memory-friendly review and table checks', () => {
  it('keeps the review check equal to hashing the whole entries JSON', () => {
    const report = buildNineRowFixture();
    const text = JSON.stringify(report.entries);
    let hash = 0x811c9dc5;
    for (let i = 0; i < text.length; i++) hash = Math.imul(hash ^ text.charCodeAt(i), 0x01000193);
    expect(reviewCheck(report)).toBe(`${report.entries.length}:${(hash >>> 0).toString(16)}`);
  });

  it('compares 100,000-row tables exactly without stringifying them', () => {
    const rows = Array.from({ length: 100_000 }, (_, i) => ({
      sourceRow: i + 2,
      cells: [String(i + 1).padStart(6, '0'), '10.00'],
    }));
    const table: DataTable = {
      sourceName: 'large-ledger.csv',
      sourceKind: 'csv',
      sheetName: null,
      availableSheets: [],
      delimiter: ',',
      encoding: 'utf-8',
      dateConvention: 'ymd',
      headers: ['InvoiceNo', 'Amount'],
      columns: [],
      rows,
      warnings: [],
    };
    const copy = { ...table, rows: rows.map((row) => ({ ...row, cells: [...row.cells] })) };
    expect(sameTableContent(table, copy)).toBe(true);
    copy.rows[99_999] = { sourceRow: 100_001, cells: ['100000', '10.01'] };
    expect(sameTableContent(table, copy)).toBe(false);
  });

  it('compares table rows without stringifying them and notices changed cells', () => {
    const left: DataTable = {
      sourceName: 'a.csv',
      sourceKind: 'csv',
      sheetName: null,
      availableSheets: [],
      delimiter: ',',
      encoding: 'utf-8',
      dateConvention: 'ymd',
      headers: ['id', 'amount'],
      columns: [],
      rows: [{ sourceRow: 2, cells: ['1', '10.00'] }],
      warnings: [],
    };
    const right: DataTable = { ...left, sourceName: 'b.csv', warnings: [{ code: 'note', detail: 'x' }] };
    expect(sameTableContent(left, right)).toBe(true);
    expect(sameTableContent(left, { ...right, rows: [{ sourceRow: 2, cells: ['1', '10.01'] }] })).toBe(false);
    expect(sameTableContent(left, { ...right, rows: [{ sourceRow: 2, cells: ['1', '10.00'], formulas: ['A1'] as never }] })).toBe(
      false,
    );
  });
});

describe('DataStudio component', () => {
  it('virtualizes a 100,000-row table in the DOM and keeps advanced matching rules collapsed by default', async () => {
    const bigTable: DataTable = {
      sourceName: 'large-ledger.csv',
      sourceKind: 'csv',
      sheetName: null,
      availableSheets: [],
      delimiter: ',',
      encoding: 'utf-8',
      dateConvention: 'ymd',
      headers: ['InvoiceNo', 'Amount'],
      columns: [
        { index: 0, name: 'InvoiceNo', inferred: 'text', emptyCount: 0, hasLeadingZeros: true, hasLongDigits: false },
        { index: 1, name: 'Amount', inferred: 'decimal', emptyCount: 0, hasLeadingZeros: false, hasLongDigits: false },
      ],
      rows: Array.from({ length: 100_000 }, (_, i) => ({
        sourceRow: i + 2,
        cells: [String(i + 1).padStart(6, '0'), '10.00'],
      })),
      warnings: [],
    };
    const rightTable: DataTable = {
      ...bigTable,
      sourceName: 'large-bank.csv',
      rows: bigTable.rows.slice(0, 5),
    };

    const wrapper = mount(DataStudio, {
      props: {
        initialLeft: bigTable,
        initialRight: rightTable,
      },
    });

    const renderedDataRows = wrapper.findAll('tbody tr.data-row');
    expect(renderedDataRows.length).toBeGreaterThan(0);
    expect(renderedDataRows.length).toBeLessThanOrEqual(40);
    expect(wrapper.findAll('thead th.data-col').length).toBeLessThanOrEqual(12);

    // Move to Step 2 and confirm Advanced matching rules is collapsed by default.
    const matchTab = wrapper.findAll('button[role="tab"]').find((b) => b.text().includes('2. Match columns'));
    expect(matchTab).toBeDefined();
    await matchTab!.trigger('click');

    const details = wrapper.find('details.advanced');
    expect(details.exists()).toBe(true);
    expect(details.attributes('open')).toBeUndefined();
    wrapper.unmount();
  });

  it('reads pasted cells only after a side is chosen, and leaves the other side alone', async () => {
    const pasted: DataTable = {
      sourceName: 'clipboard',
      sourceKind: 'clipboard',
      sheetName: null,
      availableSheets: [],
      delimiter: '\t',
      encoding: 'utf-8',
      dateConvention: 'ymd',
      headers: ['Name'],
      columns: [{ index: 0, name: 'Name', inferred: 'text', emptyCount: 0, hasLeadingZeros: false, hasLongDigits: false }],
      rows: [{ sourceRow: 2, cells: ['Ada'] }],
      warnings: [],
    };
    const bridge = await import('@/lib/bridge');
    const run = vi.spyOn(bridge, 'call').mockImplementation(((name: string, args?: Record<string, unknown>) => {
      expect(name).toBe('runTool');
      expect(args).toMatchObject({ kind: 'data.paste', handles: [], params: { text: 'Name\nAda\n' } });
      return Promise.resolve(pasted);
    }) as typeof call);
    const wrapper = mount(DataStudio, { props: {} });
    expect(run).not.toHaveBeenCalled();
    expect(wrapper.find('#pasted-cells').exists()).toBe(false);
    await wrapper.get('button[aria-label="Paste cells into left table"]').trigger('click');
    const useLeft = () => wrapper.findAll('button').find((b) => b.text() === 'Use as left table');
    expect(useLeft()?.attributes('disabled')).toBeDefined();
    await wrapper.get('#pasted-cells').setValue('Name\nAda\n');
    expect(useLeft()?.attributes('disabled')).toBeUndefined();
    await useLeft()!.trigger('click');
    await flushPromises();
    expect(run).toHaveBeenCalledOnce();
    expect(wrapper.find('#pasted-cells').exists()).toBe(false);
    expect(wrapper.text()).toContain('clipboard');
    expect(wrapper.text()).toContain('JSON, XML, HTML or Markdown');
    run.mockRestore();
    wrapper.unmount();
  });

  it('virtualizes columns and mapping rows for a very wide table', async () => {
    const headers = Array.from({ length: 600 }, (_, i) => `Column_${i + 1}`);
    const wide: DataTable = {
      sourceName: 'wide.csv',
      sourceKind: 'csv',
      sheetName: null,
      availableSheets: [],
      delimiter: ',',
      encoding: 'utf-8',
      dateConvention: 'ymd',
      headers,
      columns: headers.map((name, index) => ({
        index,
        name,
        inferred: 'text',
        emptyCount: 0,
        hasLeadingZeros: false,
        hasLongDigits: false,
      })),
      rows: Array.from({ length: 5 }, (_, i) => ({ sourceRow: i + 2, cells: headers.map((_, c) => `${i}:${c}`) })),
      warnings: [],
    };
    const wrapper = mount(DataStudio, { props: { initialLeft: wide, initialRight: wide } });
    expect(wrapper.findAll('thead th.data-col').length).toBeLessThanOrEqual(12);
    const matchTab = wrapper.findAll('button[role="tab"]').find((b) => b.text().includes('2. Match columns'));
    await matchTab!.trigger('click');
    expect(wrapper.findAll('table.mapping-table tbody tr:not(.spacer-row)').length).toBeLessThanOrEqual(15);
    wrapper.unmount();
    // 600 columns take a few seconds to lay out, more while other suites run beside it.
  }, 20_000);
});
