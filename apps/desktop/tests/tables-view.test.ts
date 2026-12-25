import { flushPromises, shallowMount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import { running, unsaved } from '@/lib/store';
import TablesView from '@/views/TablesView.vue';

const app = vi.hoisted(() => ({ call: vi.fn(), handover: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: app.call }));
vi.mock('@/lib/store', async (real) => ({ ...(await real<typeof import('@/lib/store')>()), openReviewedTable: app.handover }));

const file = { handle: 'pdf', revision: '1', name: 'ledger.pdf', bytes: 20, info: null, error: null };
const result = (text: string) => [
  {
    name: 'Ledger',
    columns: 1,
    rows: 1,
    notes: ['Page 2 has text outside the table.'],
    parts: [{ page: 0, area: { x: 10, y: 20, w: 200, h: 100 }, rows: [], columns: [] }],
    cells: [{ row: 0, column: 0, text, doubt: '', down: 1, across: 1, value: null }],
  },
];

it('hands over only the latest reviewed cells and notes after overlapping edits and a failed refresh', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  const tables = vi.fn().mockResolvedValueOnce(result('old'));
  app.call.mockImplementation(async (command) => {
    if (command === 'open') return { session: 's', version: 0, info: { pages: [{ width: 600, height: 800 }] } };
    if (command === 'tables') return tables();
  });
  const w = shallowMount(TablesView, { props: { id: 'tables', files: [file] } });
  const button = (name: string) => w.findAll('button').find((b) => b.text() === name)!;
  const handover = () => button('Open in Data Studio');
  const edit = () => button('Add a column line').trigger('click');
  const wait = async () => {
    await vi.advanceTimersByTimeAsync(350);
    await flushPromises();
  };
  try {
    await w.get('form').trigger('submit');
    await flushPromises();
    expect(w.get('td').text()).toBe('old');
    let finish!: (v: unknown) => void;
    tables.mockImplementationOnce(() => new Promise((resolve) => (finish = resolve)));
    await edit();
    expect(handover().attributes('disabled')).toBeDefined();
    await wait();
    await edit();
    finish(result('superseded'));
    await flushPromises();
    expect(handover().attributes('disabled')).toBeDefined();
    expect(w.text()).not.toContain('superseded');
    tables.mockRejectedValueOnce(new Error('read failed'));
    await wait();
    expect(handover().attributes('disabled')).toBeDefined();
    expect(button('Create Excel file').attributes('disabled')).toBeDefined();
    expect(button('Create CSV').attributes('disabled')).toBeDefined();
    expect(w.find('td').exists()).toBe(false);
    expect(app.handover).not.toHaveBeenCalled();
    tables.mockResolvedValueOnce(result('reviewed'));
    await button('Read tables again').trigger('click');
    await flushPromises();
    await handover().trigger('click');
    expect(app.handover).toHaveBeenCalledTimes(1);
    expect(app.handover).toHaveBeenCalledWith(
      expect.objectContaining({
        rows: [{ sourceRow: 1, cells: ['reviewed'] }],
        warnings: expect.arrayContaining([expect.objectContaining({ detail: 'Page 2 has text outside the table.' })]),
      }),
      file,
    );
  } finally {
    w.unmount();
    running.delete('tables');
    unsaved.delete('tables');
    vi.useRealTimers();
  }
});
