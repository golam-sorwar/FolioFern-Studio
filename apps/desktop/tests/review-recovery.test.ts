import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { readFileSync } from 'node:fs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import * as bridge from '@/lib/bridge';
import { reviewCheck, type DataTable, type ReconcileReport, type RecoveredReview } from '@/lib/data';
import { openReview, recoveredReviews, tabs, unsaved } from '@/lib/store';
import DataStudio from '@/views/DataStudio.vue';

const compared = (): ReconcileReport => JSON.parse(readFileSync('tests/fixtures/data-review-compared.json', 'utf8'));

function table(name: string): DataTable {
  return {
    sourceName: name,
    sourceKind: 'csv',
    sheetName: null,
    availableSheets: [],
    delimiter: ',',
    encoding: 'utf-8',
    dateConvention: 'ymd',
    headers: ['id', 'amount', 'date', 'ref'],
    columns: [],
    rows: [{ sourceRow: 2, cells: ['A1', '1.00', '2025-01-01', 'x'] }],
    warnings: [],
  };
}

type Kept = { do: 'keepReview' | 'forgetUnsaved'; decisions?: any[]; from?: any; review?: string; id?: string };
const kept: Kept[] = [];

/** Stands in for the application, and notes what it is asked to write down. */
function application(report = compared()) {
  kept.length = 0;
  let has = false;
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args: any) => {
    if (name === 'keepReview' || name === 'forgetUnsaved') {
      kept.push({ do: name, ...JSON.parse(JSON.stringify(args)) });
      if (name === 'forgetUnsaved') return null;
      has ||= Boolean(args.from);
      return has || !args.decisions.length;
    }
    if (name === 'pickSave') return { grant: 'out' };
    if (name !== 'runTool') return null;
    if (args.kind === 'data.reconcile') return report;
    if (args.kind === 'data.import') return table('left.csv');
    return {};
  }) as typeof bridge.call);
}
afterEach(() => vi.restoreAllMocks());

async function click(w: VueWrapper<any>, text: string) {
  await w
    .findAll('button')
    .find((b) => b.text() === text)!
    .trigger('click');
  await flushPromises();
}
async function decide(w: VueWrapper<any>, key: string, action: string) {
  await w.get('input[aria-label="Filter entries"]').setValue(key);
  await click(w, action);
  await w.get('input[aria-label="Filter entries"]').setValue('');
}
const stats = (w: VueWrapper<any>) => w.findAll('.stat').map((s) => s.text().replace(/\s+/g, ' '));

describe('review decisions and a crash', () => {
  it('are written down while they are unsaved, and taken away once saved', async () => {
    application();
    const w = mount(DataStudio, {
      props: { id: 't1', files: [], initialLeft: table('left.csv'), initialRight: table('right.csv') },
    });
    await click(w, '2. Match columns');
    await click(w, 'Compare tables');
    expect(kept).toEqual([]);

    await decide(w, 'IGN', 'Ignore');
    // Pasted or changed rows have no file that says the same, so they go along, once.
    const told = kept.filter((k) => k.from);
    expect(told).toHaveLength(1);
    expect(told[0]!.from.left).toMatchObject({ handle: null, table: { sourceName: 'left.csv' } });
    expect(told[0]!.from.check).toBe(reviewCheck(compared()));
    await decide(w, 'DUP', 'Mark matched');
    expect(kept.at(-1)!.decisions).toHaveLength(2);
    expect(kept.at(-1)!.from).toBeUndefined();

    await click(w, '4. Save');
    await click(w, 'Save Excel workbook');
    expect(kept.at(-1)!.decisions).toEqual([]);
    w.unmount();
  });

  it('are taken away when the studio is closed', async () => {
    application();
    const w = mount(DataStudio, { props: { id: 't2', initialLeft: table('left.csv'), initialRight: table('right.csv') } });
    await click(w, '2. Match columns');
    await click(w, 'Compare tables');
    await decide(w, 'IGN', 'Ignore');
    w.unmount();
    await flushPromises();
    expect(kept.at(-1)!.decisions).toEqual([]);
  });

  const review = (check: string): RecoveredReview => ({
    id: 'old/r1',
    left: {
      file: { handle: 'h1', name: 'left.csv' } as never,
      options: { delimiter: ',', hasHeader: true } as never,
    },
    right: { table: table('right.csv') },
    options: compared().options,
    decisions: [{ entryId: 'entry-000006', action: 'ignore', note: 'mine' }],
    check,
  });
  async function reopened(check: string) {
    application();
    openReview(review(check));
    const id = tabs.at(-1)!.id;
    expect(recoveredReviews.has(id)).toBe(true);
    const w = mount(DataStudio, { props: { id, files: [] } });
    for (let i = 0; i < 6; i++) await flushPromises();
    return w;
  }

  it('come back on the same comparison, and the old notes go after the new ones are written', async () => {
    const w = await reopened(reviewCheck(compared()));
    expect(stats(w).join()).toContain('Matched');
    const written = kept.findIndex((k) => k.from);
    const forgotten = kept.findIndex((k) => k.do === 'forgetUnsaved');
    expect(written).toBeGreaterThanOrEqual(0);
    expect(forgotten).toBeGreaterThan(written);
    expect(kept[forgotten]!.id).toBe('old/r1');
    expect(kept[written]!.decisions).toEqual(review('').decisions);
    // The file still reads as it did, so it is named and its rows stay where they are.
    expect(kept[written]!.from.left).toMatchObject({ handle: 'h1', table: null });
    w.unmount();
  });

  it('keeps the reversal of a saved decision until saved, including across restart', async () => {
    application();
    const w = mount(DataStudio, { props: { id: 'original', initialLeft: table('left.csv'), initialRight: table('right.csv') } });
    await click(w, '2. Match columns');
    await click(w, 'Compare tables');
    await decide(w, 'IGN', 'Ignore');
    await click(w, '4. Save');
    await click(w, 'Save JSON report');
    expect(kept.at(-1)?.from).toBeUndefined();
    await click(w, '3. Review');
    await click(w, 'Undo');
    const checkpoint = kept.at(-1)!;
    expect(checkpoint.decisions).toEqual([]);
    expect(checkpoint.from?.check).toBe(reviewCheck(compared()));
    expect(checkpoint.from.left.table.sourceName).toBe('left.csv');
    w.unmount();
    await flushPromises();

    application();
    openReview({ ...review(checkpoint.from.check), decisions: [] });
    const id = tabs.at(-1)!.id;
    const restored = mount(DataStudio, { props: { id, files: [] } });
    await flushPromises();
    expect(unsaved.get(id)?.()).toBe(true);
    const written = kept.findIndex((k) => !!k.from && k.decisions?.length === 0);
    expect(written).toBeGreaterThanOrEqual(0);
    expect(kept.findIndex((k) => k.do === 'forgetUnsaved')).toBeGreaterThan(written);
    await click(restored, '4. Save');
    await click(restored, 'Save Excel workbook');
    expect(unsaved.get(id)?.()).toBe(false);
    expect(kept.at(-1)?.decisions).toEqual([]);
    expect(kept.at(-1)?.from).toBeUndefined();
    restored.unmount();
  });

  it('are not applied to a comparison that comes out differently', async () => {
    const w = await reopened('1:0');
    expect(kept).toEqual([]);
    w.unmount();
  });
});
