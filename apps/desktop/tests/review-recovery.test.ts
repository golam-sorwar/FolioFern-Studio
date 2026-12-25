import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { readFileSync } from 'node:fs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import * as bridge from '@/lib/bridge';
import { reviewCheck, type DataTable, type ReconcileReport, type RecoveredReview } from '@/lib/data';
import { openReview, recoveredReviews, settings, tabs, unsaved } from '@/lib/store';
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
const transformed: any[] = [];

/** Stands in for the application, and notes what it is asked to write down. */
function application(report = compared()) {
  kept.length = 0;
  transformed.length = 0;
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
    if (args.kind === 'data.transform') {
      transformed.push(args.params);
      return { ...args.params.table, sourceName: 'preview' };
    }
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

describe('unsaved steps after a crash', () => {
  it('restores a one-sided recipe and applies only the earlier preview to the original rows', async () => {
    application();
    const w = mount(DataStudio, { props: { id: 'steps', initialLeft: table('pasted') } });
    await click(w, 'Transform (0)');
    await click(w, 'Add step');
    expect(kept.at(-1)?.from?.transforms.left.steps).toHaveLength(1);
    expect(kept.at(-1)?.from.right.table).toBeNull();
    await click(w, 'Apply preview');
    await click(w, 'Add step');
    const from = kept.at(-1)!.from;
    expect(from.check).toBe('');
    expect(from.transforms.left.applied).toHaveLength(1);
    expect(from.transforms.left.steps).toHaveLength(2);
    expect(from.left.table.sourceName).toBe('pasted');
    w.unmount();
    await flushPromises();

    application();
    openReview({ ...from, id: 'old/r', right: { empty: true }, decisions: [] });
    const id = tabs.at(-1)!.id;
    const restored = mount(DataStudio, { props: { id } });
    await flushPromises();
    expect(transformed).toHaveLength(1);
    expect(transformed[0].steps).toHaveLength(1);
    expect(restored.text()).toContain('Changes queued');
    expect(unsaved.get(id)?.()).toBe(true);
    expect(kept[0]?.from?.transforms.left.steps).toHaveLength(2);
    expect(kept.at(-1)?.do).toBe('forgetUnsaved');
    await click(restored, 'Apply preview');
    expect(transformed.at(-1).steps).toHaveLength(2);
    expect(transformed.at(-1).table.sourceName).toBe('pasted');
    await click(restored, 'Save steps');
    expect(unsaved.get(id)?.()).toBe(false);
    expect(kept.at(-1)?.from).toBeUndefined();
    restored.unmount();
  });

  it('clears a recipe checkpoint on opt-out and honours the global recovery setting', async () => {
    application();
    const w = mount(DataStudio, { props: { id: 'off', initialLeft: table('pasted') } });
    try {
      await click(w, 'Transform (0)');
      await click(w, 'Add step');
      expect(kept.at(-1)?.from).toBeDefined();
      const choice = w.get('input[aria-label="Keep recovery copies for this tab"]');
      await choice.setValue(false);
      await flushPromises();
      expect(kept.at(-1)?.from).toBeUndefined();
      expect(kept.at(-1)?.decisions).toEqual([]);
      await choice.setValue(true);
      await flushPromises();
      expect(kept.at(-1)?.from?.transforms.left.steps).toHaveLength(1);
      settings.keepUnsaved = false;
      await flushPromises();
      expect(kept.at(-1)?.from).toBeUndefined();
      expect(w.text()).toContain('Recovery is off in Settings');
      kept.length = 0;
      await click(w, 'Add step');
      expect(kept).toEqual([]);
      expect(unsaved.get('off')?.()).toBe(true);
    } finally {
      w.unmount();
      settings.keepUnsaved = true;
    }
  });
});

it('targets every column only for an explicit All columns replacement', async () => {
  application();
  const w = mount(DataStudio, {
    props: {
      id: 'replace',
      initialLeft: table('left.csv'),
      initialRight: { ...table('right.csv'), headers: ['ref', 'amount', 'date', 'other'] },
    },
  });
  await click(w, 'Transform (0)');
  const op = w.get('[aria-label="Transform operation"]');
  const column = w.get('[aria-label="Target column"]');
  await op.setValue('find-replace');
  await column.setValue('');
  await w.findAll('input[type="text"]')[0]!.setValue('needle');
  await click(w, 'Add step');
  expect(kept.at(-1)?.from?.transforms.left.steps[0]).toMatchObject({ op: 'find-replace', column: null, find: 'needle' });
  await op.setValue('sort');
  expect((column.element as HTMLSelectElement).value).toBe('id');
  await click(w, 'Right');
  await click(w, 'Add step');
  expect(kept.at(-1)?.from?.transforms.right.steps[0]).toMatchObject({ op: 'sort', column: 'ref' });
  w.unmount();
});

it('excludes credential headers and sensitive filter values from checkpoints', async () => {
  application();
  const credential = mount(DataStudio, {
    props: { id: 'sensitive', initialLeft: { ...table('pasted'), headers: ['password', 'amount', 'date', 'ref'] } },
  });
  await click(credential, 'Transform (0)');
  await click(credential, 'Add step');
  expect(credential.text()).toContain('Recovery is off');
  expect(kept).toEqual([]);
  credential.unmount();
  const w = mount(DataStudio, { props: { id: 'filter', initialLeft: table('pasted') } });
  await click(w, 'Transform (0)');
  await click(w, 'Add step');
  await w.get('[aria-label="Transform operation"]').setValue('filter');
  await w.get('input[placeholder="Match value"]').setValue('Bearer synthetic-marker');
  await click(w, 'Add step');
  expect(kept.at(-1)?.from).toBeUndefined();
  expect(JSON.stringify(kept)).not.toContain('synthetic-marker');
  expect(w.text()).toContain('Recovery is off');
  expect(unsaved.get('filter')?.()).toBe(true);
  w.unmount();
});

it('does not forget the original after a replacement checkpoint is refused twice', async () => {
  application();
  vi.mocked(bridge.call).mockImplementation((async (name: string, args: any) => {
    if (name === 'keepReview' || name === 'forgetUnsaved') kept.push({ do: name, ...args });
    return false;
  }) as typeof bridge.call);
  const sort = { op: 'sort' as const, column: 'id', numeric: false, descending: false };
  openReview({
    id: 'recover-me',
    left: { table: table('pasted') },
    right: { empty: true },
    options: compared().options,
    decisions: [],
    check: '',
    transforms: { left: { steps: [sort], applied: [], saved: false }, right: { steps: [], applied: [], saved: true } },
  });
  const w = mount(DataStudio, { props: { id: tabs.at(-1)!.id } });
  await flushPromises();
  expect(kept.map((k) => k.do)).toEqual(['keepReview', 'keepReview']);
  w.unmount();
});

it('recovers the right preview before a left join, then restores decisions and the queued revision separately', async () => {
  application();
  const sort = { op: 'sort' as const, column: 'id', numeric: false, descending: false };
  const join = { op: 'join' as const, leftKey: 'id', rightKey: 'id', kind: 'left' as const, prefix: 'other.' };
  const decisions = [{ entryId: 'entry-000006', action: 'ignore' as const, note: 'checked' }];
  openReview({
    id: 'old/join',
    left: { table: table('left.csv') },
    right: { table: table('right.csv') },
    decisions,
    options: compared().options,
    check: reviewCheck(compared()),
    transforms: {
      left: { steps: [join, sort], applied: [join], saved: false },
      right: { steps: [sort], applied: [sort], saved: true },
    },
  });
  const w = mount(DataStudio, { props: { id: tabs.at(-1)!.id } });
  await flushPromises();
  expect(transformed.map((t) => t.table.sourceName)).toEqual(['right.csv', 'left.csv']);
  expect(transformed[1].rightTable.sourceName).toBe('preview');
  expect(transformed[1].steps).toEqual([join]);
  expect(kept[0]?.decisions).toEqual(decisions);
  expect(kept[0]?.from?.transforms.left.steps).toEqual([join, sort]);
  expect(kept[0]?.from?.transforms.right.saved).toBe(true);
  expect(w.text()).toContain('Changes queued');
  await click(w, 'Undo');
  expect(w.text()).toContain('Steps applied to the preview');
  await click(w, '3. Review');
  expect(stats(w).join()).toContain('Matched');
  w.unmount();
});

it.each(['Bearer PRIVATE_MARKER', 'url?access_token=PRIVATE_MARKER', '{"password":"PRIVATE_MARKER"}'])(
  'keeps obvious credentials out of pasted rows under ordinary headers (%s)',
  async (value) => {
    application();
    const original = table('pasted');
    original.rows.push({ sourceRow: 3, cells: ['A2', '1.00', '2025-01-02', value] });
    const w = mount(DataStudio, { props: { id: 'private', initialLeft: original } });
    await click(w, 'Transform (0)');
    await click(w, 'Add step');
    expect(JSON.stringify(kept)).not.toContain('PRIVATE_MARKER');
    expect(w.text()).toContain('Recovery is off');
    expect(unsaved.get('private')?.()).toBe(true);
    w.unmount();
  },
);

it('clears a possibly committed write after a lost reply when recovery is disabled', async () => {
  application();
  vi.mocked(bridge.call).mockImplementation((async (name: string, args: any) => {
    if (name === 'keepReview') {
      kept.push({ do: name, ...args });
      if (args.from) throw new Error('lost acknowledgement');
    }
    return true;
  }) as typeof bridge.call);
  const w = mount(DataStudio, { props: { id: 'lost', initialLeft: table('pasted') } });
  await click(w, 'Transform (0)');
  await click(w, 'Add step');
  await w.get('input[aria-label="Keep recovery copies for this tab"]').setValue(false);
  await flushPromises();
  expect(kept).toHaveLength(2);
  expect(kept[1]).toEqual({ do: 'keepReview', review: kept[0]?.review, decisions: [] });
  w.unmount();
});

it('keeps credentials quoted in PDF table warnings out of recovery copies', async () => {
  application();
  const original = table('ledger.pdf');
  original.sourceKind = 'pdf-table';
  original.warnings.push({ code: 'table-note', detail: 'Page 2 omitted password=PRIVATE_MARKER' });
  const w = mount(DataStudio, { props: { id: 'pdf-notes', initialLeft: original } });
  await click(w, 'Transform (0)');
  await click(w, 'Add step');
  expect(JSON.stringify(kept)).not.toContain('PRIVATE_MARKER');
  expect(w.text()).toContain('Recovery is off');
  w.unmount();
});
