import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { readFileSync } from 'node:fs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { formatAmount, ISO_CODES, readAmount } from '@/lib/amounts';
import * as bridge from '@/lib/bridge';
import { createDecisionStack, pushDecision, undoDecision, type DataTable, type ReconcileReport } from '@/lib/data';
import { closeTab, closing, notices, openTool, tabs, unsaved } from '@/lib/store';
import DataStudio from '@/views/DataStudio.vue';

// The engine's tests read these files too, so the screen and the saved files are held to the same rows.
const fixture = (name: string): ReconcileReport => JSON.parse(readFileSync(`tests/fixtures/${name}.json`, 'utf8'));
const compared = () => fixture('data-review-compared');

function table(name: string, id = 'A1'): DataTable {
  const headers = ['id', 'amount', 'date', 'ref'];
  return {
    sourceName: name,
    sourceKind: 'csv',
    sheetName: null,
    availableSheets: [],
    delimiter: ',',
    encoding: 'utf-8',
    dateConvention: 'ymd',
    headers,
    columns: headers.map((column, index) => ({
      index,
      name: column,
      inferred: 'text',
      emptyCount: 0,
      hasLeadingZeros: false,
      hasLongDigits: false,
    })),
    rows: [{ sourceRow: 2, cells: [id, '1.00', '2025-01-01', 'x'] }],
    warnings: [],
  };
}

type Run = { kind: string; handles: string[]; params: Record<string, any> };
const runs: Run[] = [];
let chooseName: () => Promise<unknown> = () => Promise.resolve({ grant: 'out' });

/** Stands in for the application: comparisons come from the engine's recorded answer. */
function application(answers: Partial<Record<string, (run: Run) => unknown>> = {}) {
  runs.length = 0;
  chooseName = () => Promise.resolve({ grant: 'out' });
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args: any) => {
    if (name === 'pickSave') return chooseName();
    if (name === 'keepReview') return true;
    if (name === 'pickFiles') return [{ handle: 'picked', name: 'picked.csv' }];
    if (name !== 'runTool') return null;
    const run = JSON.parse(JSON.stringify(args)) as Run;
    runs.push(run);
    const answer = answers[run.kind];
    if (answer) return answer(run);
    if (run.kind === 'data.reconcile') return compared();
    if (run.kind === 'data.import') return table('picked.csv', 'P1');
    if (run.kind === 'data.paste') return { ...table('clipboard', 'C1'), sourceKind: 'clipboard' };
    return {};
  }) as typeof bridge.call);
}
afterEach(() => vi.restoreAllMocks());

const button = (w: VueWrapper<any>, text: string) => w.findAll('button').find((b) => b.text() === text)!;
async function click(w: VueWrapper<any>, text: string) {
  await button(w, text).trigger('click');
  await flushPromises();
}
const studio = (props: Record<string, unknown> = {}) =>
  mount(DataStudio, { props: { initialLeft: table('left.csv'), initialRight: table('right.csv'), ...props } });
async function comparedStudio(props: Record<string, unknown> = {}) {
  const w = studio(props);
  await click(w, '2. Match columns');
  await click(w, 'Compare tables');
  return w;
}
/** Acts on the one card that the search leaves on screen. */
async function decide(w: VueWrapper<any>, key: string, action: string) {
  await w.get('input[aria-label="Filter entries"]').setValue(key);
  await click(w, action);
  await w.get('input[aria-label="Filter entries"]').setValue('');
}
const stats = (w: VueWrapper<any>) => w.findAll('.stat').map((s) => s.text().replace(/\s+/g, ' '));
const tolerance = (w: VueWrapper<any>, value: string) => w.get('input[placeholder="0.00"]').setValue(value);
const disabled = (w: VueWrapper<any>, text: string) => button(w, text).attributes('disabled') !== undefined;

const sourceRows = (report: ReconcileReport, side: 'leftRows' | 'rightRows') =>
  report.entries.flatMap((e) => e[side].map((r) => r.sourceRow)).sort((a, b) => a - b);

describe('deciding on a repeated key', () => {
  const decided = (action: 'mark-matched' | 'accept-left' | 'accept-right', id: string) =>
    pushDecision(createDecisionStack(compared()), { entryId: id, action, note: 'checked' });

  it('keeps every row in one to many and many to many groups', () => {
    const original = compared();
    for (const action of ['mark-matched', 'accept-left', 'accept-right'] as const) {
      for (const group of original.entries.filter((e) => e.status === 'ambiguous')) {
        const { report } = decided(action, group.id);
        expect(sourceRows(report, 'leftRows')).toEqual(sourceRows(original, 'leftRows'));
        expect(sourceRows(report, 'rightRows')).toEqual(sourceRows(original, 'rightRows'));
        const s = report.summary;
        expect(s.matched + s.changed + s.leftOnly + s.ambiguousLeftRows).toBe(s.leftTotalRows);
        expect(s.matched + s.changed + s.rightOnly + s.ambiguousRightRows).toBe(s.rightTotalRows);
      }
    }
    const one = decided('mark-matched', 'entry-000004').report;
    expect(one.entries.filter((e) => e.keyValues[0] === 'DUP').map((e) => e.status)).toEqual(['matched', 'left-only']);
  });

  it('does not call rows that differ matched until that pair is decided', () => {
    const group = decided('mark-matched', 'entry-000005');
    const pairs = () => group.report.entries.filter((e) => e.keyValues[0] === 'TWO');
    expect(pairs().map((e) => e.status)).toEqual(['matched', 'changed']);
    expect(pairs()[1]!.diffs[0]).toMatchObject({ leftValue: '2.00', rightValue: '3.00' });

    const second = pushDecision(group, { entryId: pairs()[1]!.id, action: 'accept-left', note: '' });
    expect(second.report.summary.changed).toBe(group.report.summary.changed - 1);
    // A decision on the first pair must not undo the split.
    const first = pushDecision(second, { entryId: 'entry-000005', action: 'ignore', note: '' });
    expect(first.report.summary).toEqual(second.report.summary);
    expect(undoDecision(undoDecision(first)).report.summary).toEqual(group.report.summary);
    expect(undoDecision(group).report.summary).toEqual(compared().summary);

    let ignoredFirst = pushDecision(createDecisionStack(compared()), { entryId: 'entry-000005', action: 'ignore', note: '' });
    for (const action of ['mark-matched', 'ignore'] as const) {
      ignoredFirst = pushDecision(ignoredFirst, { entryId: 'entry-000005', action, note: '' });
    }
    expect(ignoredFirst.report.summary).toEqual(group.report.summary);
  });

  it('pairs the rows that were chosen, and undo recovers the same report', () => {
    const before = createDecisionStack(compared());
    const [, second] = before.report.entries.find((e) => e.id === 'entry-000004')!.leftRows;
    const action = { 'pair-rows': { left_source_row: second!.sourceRow, right_source_row: 5 } };
    const { report } = pushDecision(before, { entryId: 'entry-000004', action, note: '' });
    expect(
      report.entries.filter((e) => e.keyValues[0] === 'DUP').map((e) => [e.status, e.leftRows.map((r) => r.sourceRow)]),
    ).toEqual([
      ['matched', [second!.sourceRow]],
      ['left-only', [5]],
    ]);
    const s = report.summary;
    expect([s.ambiguousGroups, s.matched, s.leftOnly, s.leftAccountedRows, s.rightAccountedRows]).toEqual([2, 3, 2, 10, 9]);
    const undone = undoDecision(pushDecision(before, { entryId: 'entry-000004', action, note: '' }));
    expect(undone.report.summary).toEqual(before.report.summary);
    expect(undone.report.entries).toEqual(before.report.entries);
  });

  it('leaves an ignored group and an ignored difference where they were', () => {
    let stack = createDecisionStack(compared());
    for (const entryId of ['entry-000003', 'entry-000006']) {
      stack = pushDecision(stack, { entryId, action: 'ignore', note: '' });
    }
    expect(stack.report.summary).toEqual(compared().summary);
    expect(stack.report.entries.filter((e) => e.decision?.action === 'ignore').map((e) => e.status)).toEqual([
      'changed',
      'ambiguous',
    ]);
  });

  it('recalculates currency totals on accept, split, ignore, and undo without float drift', () => {
    const base = compared();
    const initial = createDecisionStack(base);

    // Accepting a changed entry moves its amount out of changed totals and into matchedTotal.
    const accepted = pushDecision(initial, { entryId: 'entry-000003', action: 'accept-left', note: 'approved' });
    expect(accepted.report.summary.currencyTotals).toEqual([
      {
        currency: 'UNSPECIFIED',
        leftTotal: '2298.000001',
        rightTotal: '2585.000002',
        difference: '287.000001',
        matchedTotal: '2310.000001',
        changedLeftTotal: '0.00',
        changedRightTotal: '0.00',
      },
    ]);
    expect(undoDecision(accepted).report.summary.currencyTotals).toEqual(base.summary.currencyTotals);

    // Ignoring leaves currency totals completely unchanged.
    const ignored = pushDecision(initial, { entryId: 'entry-000003', action: 'ignore', note: '' });
    expect(ignored.report.summary.currencyTotals).toEqual(base.summary.currencyTotals);

    // Splitting ambiguous groups updates matchedTotal and changed totals, and undo recovers each step.
    const splitDup = pushDecision(initial, { entryId: 'entry-000004', action: 'mark-matched', note: '' });
    expect(splitDup.report.summary.currencyTotals[0]).toMatchObject({
      leftTotal: '2298.000001',
      rightTotal: '2585.000002',
      difference: '287.000001',
      matchedTotal: '2315.00',
      changedLeftTotal: '0.000001',
      changedRightTotal: '0.000002',
    });

    const splitTwo = pushDecision(splitDup, { entryId: 'entry-000005', action: 'accept-left', note: '' });
    expect(splitTwo.report.summary.currencyTotals[0]).toMatchObject({
      matchedTotal: '2316.00',
      changedLeftTotal: '2.000001',
      changedRightTotal: '3.000002',
    });

    const acceptSecondTwo = pushDecision(splitTwo, { entryId: 'entry-000005-2', action: 'accept-right', note: '' });
    expect(acceptSecondTwo.report.summary.currencyTotals[0]).toMatchObject({
      matchedTotal: '2318.00',
      changedLeftTotal: '0.000001',
      changedRightTotal: '0.000002',
    });
    expect(undoDecision(acceptSecondTwo).report.summary.currencyTotals).toEqual(splitTwo.report.summary.currencyTotals);
    expect(undoDecision(splitTwo).report.summary.currencyTotals).toEqual(splitDup.report.summary.currencyTotals);
    expect(undoDecision(splitDup).report.summary.currencyTotals).toEqual(base.summary.currencyTotals);

    // Exact decimal arithmetic (0.10 + 0.20 = 0.30, never float drift) and differing-currency accept.
    const mixedReport: ReconcileReport = {
      version: 1,
      leftSource: 'l.csv',
      rightSource: 'r.csv',
      options: {
        version: 1,
        mappings: [
          { left: 'id', right: 'id', isKey: true, isAmount: false, isDate: false, isCurrency: false, isPhone: false },
          { left: 'amount', right: 'amount', isKey: false, isAmount: true, isDate: false, isCurrency: false, isPhone: false },
        ],
        trim: false,
        ignoreCase: false,
        normalizePhone: false,
        defaultCountryCode: null,
        dateWindowDays: null,
        amountTolerance: null,
        defaultCurrency: 'usd',
        requireMatchingCurrency: false,
      },
      summary: {
        leftTotalRows: 3,
        rightTotalRows: 3,
        leftAccountedRows: 3,
        rightAccountedRows: 3,
        matched: 0,
        changed: 3,
        leftOnly: 0,
        rightOnly: 0,
        ambiguousGroups: 0,
        ambiguousLeftRows: 0,
        ambiguousRightRows: 0,
        invalidLeftRows: 0,
        invalidRightRows: 0,
        currencyTotals: [
          {
            currency: 'EUR',
            leftTotal: '0.00',
            rightTotal: '10.00',
            difference: '10.00',
            matchedTotal: '0.00',
            changedLeftTotal: '0.00',
            changedRightTotal: '10.00',
          },
          {
            currency: 'USD',
            leftTotal: '10.30',
            rightTotal: '0.40',
            difference: '-9.90',
            matchedTotal: '0.00',
            changedLeftTotal: '10.30',
            changedRightTotal: '0.40',
          },
        ],
      },
      entries: [
        {
          id: 'e-1',
          status: 'changed',
          keyValues: ['1'],
          leftRows: [{ side: 'left', rowIndex: 0, sourceRow: 2, sheet: null }],
          rightRows: [{ side: 'right', rowIndex: 0, sourceRow: 2, sheet: null }],
          leftValues: [{ id: '1', amount: '0.10' }],
          rightValues: [{ id: '1', amount: '0.15' }],
          diffs: [
            {
              leftColumn: 'amount',
              rightColumn: 'amount',
              leftValue: '0.10',
              rightValue: '0.15',
              reason: 'Amount differs',
              delta: '0.05',
            },
          ],
          reason: '1 field(s) differ',
          currency: 'USD',
          leftAmount: '0.10',
          rightAmount: '0.15',
          decision: null,
        },
        {
          id: 'e-2',
          status: 'changed',
          keyValues: ['2'],
          leftRows: [{ side: 'left', rowIndex: 1, sourceRow: 3, sheet: null }],
          rightRows: [{ side: 'right', rowIndex: 1, sourceRow: 3, sheet: null }],
          leftValues: [{ id: '2', amount: '0.20' }],
          rightValues: [{ id: '2', amount: '0.25' }],
          diffs: [
            {
              leftColumn: 'amount',
              rightColumn: 'amount',
              leftValue: '0.20',
              rightValue: '0.25',
              reason: 'Amount differs',
              delta: '0.05',
            },
          ],
          reason: '1 field(s) differ',
          currency: 'USD',
          leftAmount: '0.20',
          rightAmount: '0.25',
          decision: null,
        },
        {
          id: 'e-3',
          status: 'changed',
          keyValues: ['3'],
          leftRows: [{ side: 'left', rowIndex: 2, sourceRow: 4, sheet: null }],
          rightRows: [{ side: 'right', rowIndex: 2, sourceRow: 4, sheet: null }],
          leftValues: [{ id: '3', amount: 'USD 10.00' }],
          rightValues: [{ id: '3', amount: 'EUR 10.00' }],
          diffs: [
            {
              leftColumn: 'amount',
              rightColumn: 'amount',
              leftValue: 'USD 10.00',
              rightValue: 'EUR 10.00',
              reason: 'Currencies differ',
              delta: null,
            },
          ],
          reason: '1 field(s) differ',
          currency: 'USD',
          leftAmount: '10.00',
          rightAmount: '10.00',
          decision: null,
        },
      ],
      warnings: [],
    };
    let s = createDecisionStack(mixedReport);
    s = pushDecision(s, { entryId: 'e-1', action: 'accept-left', note: '' });
    s = pushDecision(s, { entryId: 'e-2', action: 'accept-left', note: '' });
    expect(s.report.summary.currencyTotals).toEqual([
      {
        currency: 'EUR',
        leftTotal: '0.00',
        rightTotal: '10.00',
        difference: '10.00',
        matchedTotal: '0.00',
        changedLeftTotal: '0.00',
        changedRightTotal: '10.00',
      },
      {
        currency: 'USD',
        leftTotal: '10.30',
        rightTotal: '0.40',
        difference: '-9.90',
        matchedTotal: '0.30',
        changedLeftTotal: '10.00',
        changedRightTotal: '0.00',
      },
    ]);
    // Accepting a differing-currency row clears both buckets' changed totals without mixing currencies.
    const sAll = pushDecision(s, { entryId: 'e-3', action: 'mark-matched', note: '' });
    expect(sAll.report.summary.currencyTotals).toEqual([
      {
        currency: 'EUR',
        leftTotal: '0.00',
        rightTotal: '10.00',
        difference: '10.00',
        matchedTotal: '0.00',
        changedLeftTotal: '0.00',
        changedRightTotal: '0.00',
      },
      {
        currency: 'USD',
        leftTotal: '10.30',
        rightTotal: '0.40',
        difference: '-9.90',
        matchedTotal: '10.30',
        changedLeftTotal: '0.00',
        changedRightTotal: '0.00',
      },
    ]);
    expect(undoDecision(sAll).report.summary.currencyTotals).toEqual(s.report.summary.currencyTotals);
  });
});

describe('totals that follow a review', () => {
  it('reads amounts and currency codes as the engine does', () => {
    const shared = JSON.parse(readFileSync('tests/fixtures/data-amounts.json', 'utf8'));
    expect([...ISO_CODES]).toEqual(shared.codes);
    for (const { text, value, currency } of shared.amounts) {
      const read = readAmount(text);
      expect([text, read && formatAmount(read.value), read?.currency ?? null]).toEqual([text, value, currency]);
    }
  });

  it('agrees with the engine before and after a decision', () => {
    // A decision that settles nothing makes the page count again what the engine counted.
    const stack = pushDecision(createDecisionStack(compared()), { entryId: 'entry-000001', action: 'mark-matched', note: '' });
    expect(stack.report.summary.currencyTotals).toEqual(compared().summary.currencyTotals);
  });
});

describe('what Data Studio shows and saves', () => {
  it('saves exactly the rows and counts that were reviewed', async () => {
    application();
    const w = await comparedStudio();
    expect(w.text()).toContain('were read with a dot for decimals');
    await decide(w, 'DUP', 'Mark matched');
    await decide(w, 'TWO', 'Accept left');
    await decide(w, 'IGN', 'Ignore');
    await decide(w, '12345678901234567890', 'Ignore');
    expect(stats(w)).toEqual([
      'Matched4',
      'Changed2',
      'Left only2',
      'Right only1',
      'Ambiguous1',
      'Invalid0',
      'Accounted10/10 · 9/9',
    ]);
    expect(w.text()).toContain('Left 2298.000001');
    await click(w, 'Save results');
    await click(w, 'Save JSON report');
    expect(runs.at(-1)!.params.report).toEqual(fixture('data-review-decided'));
    w.unmount();
  });

  it('compares a table without a file using the date convention chosen for it', async () => {
    application();
    const w = studio();
    await w.get('select[aria-label="Date convention"]').setValue('dmy');
    await flushPromises();
    await click(w, '2. Match columns');
    await click(w, 'Compare tables');
    const sent = runs.find((r) => r.kind === 'data.reconcile')!;
    expect(sent.params.leftTable.dateConvention).toBe('dmy');
    expect(sent.params.rightTable.dateConvention).toBe('ymd');
    w.unmount();
  });

  it('keeps a different date convention on each side of the comparison', async () => {
    application();
    const w = studio();
    await click(w, 'Right');
    await w.get('select[aria-label="Date convention"]').setValue('dmy');
    await flushPromises();
    await click(w, '2. Match columns');
    await click(w, 'Compare tables');
    const sent = runs.find((r) => r.kind === 'data.reconcile')!;
    expect(sent.params.leftTable.dateConvention).toBe('ymd');
    expect(sent.params.rightTable.dateConvention).toBe('dmy');
    w.unmount();
  });

  it('cannot save a comparison once its rules or tables have changed', async () => {
    application();
    const w = await comparedStudio();
    await click(w, '2. Match columns');
    await tolerance(w, '5');
    expect(disabled(w, '3. Review')).toBe(true);
    expect(disabled(w, '4. Save')).toBe(true);
    expect(w.text()).toContain('Compare again');
    await tolerance(w, '');
    expect(disabled(w, '4. Save')).toBe(false);

    await click(w, '1. Open');
    await w.get('button[aria-label="Paste cells into left table"]').trigger('click');
    await w.get('#pasted-cells').setValue('id\tamount\nC1\t1\n');
    await click(w, 'Use as left table');
    expect(disabled(w, '4. Save')).toBe(true);
    w.unmount();
  });

  it('does not save when the rules change while the file name is chosen', async () => {
    application();
    const w = await comparedStudio();
    let named = (_: unknown) => {};
    chooseName = () => new Promise((resolve) => (named = resolve));
    await click(w, 'Save results');
    await click(w, 'Save CSV exceptions');
    await click(w, '2. Match columns');
    await tolerance(w, '5');
    named({ grant: 'out' });
    await flushPromises();
    expect(runs.filter((r) => r.kind === 'data.export')).toEqual([]);
    w.unmount();
  });

  it('asks before review decisions are lost, and marks the tab unsaved until they are saved', async () => {
    application();
    openTool('data-studio', []);
    const tab = tabs.at(-1)!;
    const w = await comparedStudio({ id: tab.id });
    expect(unsaved.get(tab.id)?.()).toBe(false);
    await decide(w, 'DUP', 'Mark matched');
    closeTab(tab.id);
    expect(closing.value?.id).toBe(tab.id);
    closing.value = null;

    await click(w, '2. Match columns');
    await click(w, 'Compare tables');
    expect(w.text()).toContain('Discard your review decisions?');
    await click(w, 'Keep reviewing');
    expect(runs.filter((r) => r.kind === 'data.reconcile')).toHaveLength(1);
    await click(w, '1. Open');
    await click(w, 'Change file');
    await click(w, 'Keep reviewing');
    expect(runs.filter((r) => r.kind === 'data.import')).toEqual([]);

    const paste = w.get<HTMLButtonElement>('button[aria-label="Paste cells into left table"]');
    document.body.append(w.element);
    paste.element.focus();
    await paste.trigger('click');
    await click(w, 'Discard and continue');
    await click(w, 'Cancel');
    expect(document.activeElement).toBe(paste.element);
    w.element.remove();

    await click(w, '4. Save');
    await click(w, 'Save CSV exceptions');
    expect(unsaved.get(tab.id)?.()).toBe(true);
    await click(w, 'Save Excel workbook');
    expect(unsaved.get(tab.id)?.()).toBe(false);
    closeTab(tab.id);
    expect(tabs.some((t) => t.id === tab.id)).toBe(false);
    w.unmount();
  });

  it('applies the steps to the table as it was opened, separately for each side', async () => {
    let changed = 0;
    application({ 'data.transform': () => table('clipboard', `T${++changed}`) });
    const w = studio({ initialLeft: null });
    await w.get('button[aria-label="Paste cells into left table"]').trigger('click');
    await w.get('#pasted-cells').setValue('id\tamount\nC1\t1\n');
    await click(w, 'Use as left table');
    await click(w, 'Transform (0)');
    await w.get('[aria-label="Transform operation"]').setValue('append');
    await click(w, 'Add step');
    await click(w, 'Apply preview');
    await click(w, 'Add step');
    await click(w, 'Apply preview');
    const sent = runs.filter((r) => r.kind === 'data.transform').map((r) => r.params.table.rows[0].cells[0]);
    expect(sent).toEqual(['C1', 'C1']);
    await click(w, 'Right');
    expect(button(w, 'Transform (0)')).toBeDefined();
    w.unmount();
  });

  it('compares the reviewed cells, not the file they came from', async () => {
    application();
    const w = mount(DataStudio, {
      props: { initialLeft: table('scan.pdf', 'R1'), files: [{ handle: 'scan', name: 'scan.pdf' } as never] },
    });
    await click(w, 'Choose right file');
    await click(w, '2. Match columns');
    await click(w, 'Compare tables');
    const sent = runs.find((r) => r.kind === 'data.reconcile')!;
    expect(sent.handles).toEqual([]);
    expect(sent.params.leftTable.rows[0].cells[0]).toBe('R1');
    expect(sent.params.rightTable.rows[0].cells[0]).toBe('P1');
    w.unmount();
  });

  const twoFiles = [
    { handle: 'L', name: 'left.csv' },
    { handle: 'R', name: 'right.csv' },
  ];

  it('compares the rows that are shown, and offers to reload a file that has changed since', async () => {
    let onDisk = 'OPENED';
    application({
      'data.import': (run) => (run.handles[0] === 'L' ? table('left.csv', onDisk) : table('right.csv', 'R1')),
    });
    const w = mount(DataStudio, { props: { files: twoFiles as never } });
    await flushPromises();
    await click(w, '2. Match columns');
    await click(w, 'Compare tables');
    expect(w.text()).not.toContain('has changed');

    onDisk = 'REWRITTEN';
    await click(w, '2. Match columns');
    await click(w, 'Compare tables');
    const sent = runs.filter((r) => r.kind === 'data.reconcile').at(-1)!;
    expect(sent.handles).toEqual([]);
    expect(sent.params.leftTable.rows[0].cells[0]).toBe('OPENED');
    expect(w.get('[role="alert"]').text()).toContain('left.csv has changed');

    await click(w, 'Reload left table');
    expect(w.find('[role="alert"]').exists()).toBe(false);
    await click(w, '1. Open');
    expect(w.text()).toContain('REWRITTEN');
    await click(w, '2. Match columns');
    await click(w, 'Compare tables');
    expect(runs.filter((r) => r.kind === 'data.reconcile').at(-1)!.params.leftTable.rows[0].cells[0]).toBe('REWRITTEN');
    w.unmount();
  });

  it('joins two files that were each read with their own delimiter', async () => {
    application({
      'data.import': (run) =>
        run.handles[0] === 'L' ? table('left.csv', 'A1') : { ...table('right.csv', 'B1'), delimiter: ';' },
      'data.transform': () => table('left.csv', 'joined'),
    });
    const w = mount(DataStudio, { props: { files: twoFiles as never } });
    await flushPromises();
    await click(w, 'Left');
    await click(w, 'Transform (0)');
    await w.get('[aria-label="Transform operation"]').setValue('join');
    await click(w, 'Add step');
    await click(w, 'Apply preview');
    // Had the right file been read again with the left one's delimiter, its columns would be lost.
    const sent = runs.find((r) => r.kind === 'data.transform')!;
    expect(sent.handles).toEqual([]);
    expect(sent.params.table.headers).toEqual(['id', 'amount', 'date', 'ref']);
    expect(sent.params.rightTable).toEqual({ ...table('right.csv', 'B1'), delimiter: ';' });
    w.unmount();
  });

  it('moves the focus with the arrow keys and passes over closed steps', async () => {
    application();
    const w = mount(DataStudio, {
      attachTo: document.body,
      props: { initialLeft: table('left.csv'), initialRight: table('right.csv') },
    });
    const press = async (key: string) => {
      document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));
      await flushPromises();
      return document.activeElement!.textContent!.trim();
    };
    button(w, '1. Open').element.focus();
    expect(await press('ArrowRight')).toBe('2. Match columns');
    expect(await press('ArrowRight')).toBe('1. Open');
    expect(await press('ArrowLeft')).toBe('2. Match columns');
    w.unmount();
  });
});

it('requires the queued recipe to be applied and keeps it unsaved after exporting the report', async () => {
  application({ 'data.transform': () => table('changed', 'T') });
  const w = await comparedStudio({ id: 'steps' });
  await click(w, '1. Open');
  await click(w, 'Transform (0)');
  await click(w, 'Add step');
  expect(disabled(w, '4. Save')).toBe(true);
  expect(disabled(w, '2. Match columns')).toBe(true);
  await click(w, 'Apply preview');
  await click(w, '2. Match columns');
  await click(w, 'Compare tables');
  expect(runs.findLast((r) => r.kind === 'data.reconcile')!.params.leftTable.rows[0].cells[0]).toBe('T');
  await click(w, '4. Save');
  await click(w, 'Save JSON report');
  expect(unsaved.get('steps')?.()).toBe(true);
  expect(w.text()).toContain('Transform steps are unsaved');
  await click(w, '1. Open');
  await click(w, 'Change file');
  expect(w.text()).toContain('Discard your transform steps?');
  await click(w, 'Keep reviewing');
  expect(button(w, 'Transform (1)')).toBeDefined();
  await w.get('button[aria-label="Paste cells into left table"]').trigger('click');
  expect(w.text()).toContain('Discard your transform steps?');
  await click(w, 'Keep reviewing');
  await w.get('button[aria-label="Remove step 1"]').trigger('click');
  expect(disabled(w, '2. Match columns')).toBe(true);
  expect(unsaved.get('steps')?.()).toBe(true);
  w.unmount();
});

it('saves only the selected steps, reloads for review, and lets undo return to the saved recipe', async () => {
  const steps = [{ op: 'sort', column: 'id', descending: false, numeric: false }];
  application({ 'data.loadProfile': () => ({ version: 1, steps }) });
  const w = studio({ id: 'recipe' });
  await click(w, 'Transform (0)');
  await click(w, 'Add step');
  await click(w, 'Save steps');
  expect(runs.at(-1)?.params).toEqual({ profile: { version: 1, steps } });
  expect(unsaved.get('recipe')?.()).toBe(false);
  await click(w, 'Add step');
  expect(unsaved.get('recipe')?.()).toBe(true);
  await click(w, 'Undo');
  expect(unsaved.get('recipe')?.()).toBe(false);
  await click(w, 'Right');
  await click(w, 'Load steps');
  expect(w.text()).toContain('Sort by id');
  expect(disabled(w, '2. Match columns')).toBe(true);
  expect(runs.some((r) => r.kind === 'data.transform')).toBe(false);
  w.unmount();
});

it('requires applying a join again when its right input changes', async () => {
  application({ 'data.transform': () => table('joined') });
  const w = studio();
  await click(w, 'Transform (0)');
  await w.get('[aria-label="Transform operation"]').setValue('join');
  await click(w, 'Add step');
  await click(w, 'Apply preview');
  expect(disabled(w, '2. Match columns')).toBe(false);
  await w.get('button[aria-label="Paste cells into right table"]').trigger('click');
  await w.get('#pasted-cells').setValue('id\nabc');
  await click(w, 'Use as right table');
  expect(disabled(w, '2. Match columns')).toBe(true);
  await click(w, 'Left');
  await click(w, 'Apply preview');
  expect(disabled(w, '2. Match columns')).toBe(false);
  expect(runs.filter((r) => r.kind === 'data.transform').at(-1)?.params.rightTable.rows[0].cells[0]).toBe('C1');
  w.unmount();
});

it('protects the open source files when saving reports or steps', async () => {
  application();
  const w = mount(DataStudio, {
    props: {
      files: [
        { handle: 'L', name: 'L.csv' },
        { handle: 'R', name: 'R.csv' },
      ] as never,
    },
  });
  await flushPromises();
  await click(w, '2. Match columns');
  await click(w, 'Compare tables');
  await click(w, '4. Save');
  await click(w, 'Save JSON report');
  expect(runs.at(-1)?.handles).toEqual(['L', 'R']);
  await click(w, '1. Open');
  await click(w, 'Transform (0)');
  await click(w, 'Add step');
  await click(w, 'Save steps');
  expect(runs.at(-1)?.handles).toEqual(['L', 'R']);
  w.unmount();
});

it('warns before loading over unsaved steps and accepts only one concurrent export', async () => {
  application();
  const w = await comparedStudio({ id: 'protected' });
  await click(w, '1. Open');
  await click(w, 'Transform (0)');
  await click(w, 'Add step');
  await click(w, 'Load steps');
  expect(w.text()).toContain('Discard your transform steps?');
  await click(w, 'Keep reviewing');
  expect(runs.filter((r) => r.kind === 'data.loadProfile')).toHaveLength(0);
  await click(w, 'Undo');
  await click(w, '4. Save');
  let done!: (r: unknown) => void;
  const choose = vi.fn(() => new Promise((resolve) => (done = resolve)));
  chooseName = choose;
  await click(w, 'Save JSON report');
  await click(w, 'Save JSON report');
  expect(choose).toHaveBeenCalledTimes(1);
  done(null);
  await flushPromises();
  expect(disabled(w, 'Save JSON report')).toBe(false);
  w.unmount();
});

it('protects both initial tables until the slower import finishes', async () => {
  let finish!: (table: DataTable) => void;
  application({
    'data.import': (run) => (run.handles[0] === 'L' ? table('left.csv') : new Promise<DataTable>((ok) => (finish = ok))),
  });
  const w = studio({
    initialLeft: null,
    initialRight: null,
    files: [
      { handle: 'L', name: 'left.csv' },
      { handle: 'R', name: 'right.csv' },
    ],
  });
  try {
    await flushPromises();
    const paste = w.get<HTMLButtonElement>('button[aria-label="Paste cells into right table"]');
    expect(paste.element.disabled).toBe(true);
    expect(w.text()).toContain('Opening right.csv');
    finish(table('right.csv', 'RIGHT'));
    await flushPromises();
    expect(paste.element.disabled).toBe(false);
    expect(w.text()).toContain('RIGHT');
    expect(disabled(w, 'Match columns')).toBe(false);
  } finally {
    w.unmount();
  }
});

it('treats undoing the only saved decision as an unsaved review change', async () => {
  application();
  const id = 'undone';
  const w = await comparedStudio({ id });
  try {
    await decide(w, 'DUP', 'Mark matched');
    await click(w, 'Save results');
    await click(w, 'Save JSON report');
    expect(unsaved.get(id)?.()).toBe(false);
    await click(w, '3. Review');
    await click(w, 'Undo');
    expect(unsaved.get(id)?.()).toBe(true);
    await click(w, '2. Match columns');
    await click(w, 'Compare tables');
    expect(w.text()).toContain('Discard your review decisions?');
    await click(w, 'Keep reviewing');
    await click(w, '3. Review');
    await click(w, 'Redo');
    expect(unsaved.get(id)?.()).toBe(false);
    await click(w, 'Undo');
    await click(w, 'Save results');
    await click(w, 'Save Excel workbook');
    expect(unsaved.get(id)?.()).toBe(false);
    await click(w, '3. Review');
    await click(w, 'Redo');
    expect(unsaved.get(id)?.()).toBe(true);
    await click(w, 'Undo');
    expect(unsaved.get(id)?.()).toBe(false);
  } finally {
    w.unmount();
    unsaved.delete(id);
  }
});

it('keeps the chosen date order on the original pasted rows when reapplying a transform', async () => {
  application({ 'data.transform': (run) => ({ ...run.params.table, sourceName: 'preview' }) });
  const w = studio({ id: 'day-order' });
  await click(w, 'Transform (0)');
  await click(w, 'Add step');
  await click(w, 'Apply preview');
  await w.get('select[aria-label="Date convention"]').setValue('dmy');
  await click(w, 'Apply preview');
  const sent = runs.findLast((r) => r.kind === 'data.transform')!.params.table;
  expect(sent.sourceName).toBe('left.csv');
  expect(sent.dateConvention).toBe('dmy');
  await click(w, '2. Match columns');
  await click(w, 'Compare tables');
  expect(runs.findLast((r) => r.kind === 'data.reconcile')!.params.leftTable.dateConvention).toBe('dmy');
  w.unmount();
});

it('names the chosen export and distinguishes saved exceptions from a full review', async () => {
  application();
  const w = await comparedStudio({ id: 'named' });
  await decide(w, 'DUP', 'Mark matched');
  await click(w, '4. Save');
  chooseName = async () => ({ grant: 'out', name: 'issues.csv' });
  await click(w, 'Save CSV exceptions');
  expect(notices.at(-1)?.text).toBe('issues.csv was written.');
  expect(w.text()).toContain('Exceptions only. Save Excel or JSON to keep all review decisions.');
  expect(w.text()).toContain('Review decisions are unsaved');
  const notice = notices.at(-1);
  chooseName = async () => null;
  await click(w, 'Save JSON report');
  expect(notices.at(-1)).toBe(notice);
  expect(w.text()).toContain('Review decisions are unsaved');
  chooseName = async () => ({ grant: 'out', name: 'audit.json' });
  await click(w, 'Save JSON report');
  expect(notices.at(-1)?.text).toBe('audit.json was written.');
  expect(w.text()).not.toContain('Review decisions are unsaved');
  w.unmount();
});
