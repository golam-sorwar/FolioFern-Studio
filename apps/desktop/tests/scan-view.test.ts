import { flushPromises, shallowMount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import { jobs, unsaved, running } from '@/lib/store';
import ScanView from '@/views/ScanView.vue';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
it('starts one export for rapid clicks and allows retry after rejection', async () => {
  let reject!: (e: Error) => void;
  const start = vi.fn(() => new Promise((_, no) => (reject = no)));
  call.mockImplementation(async (command) => {
    if (command === 'scanners') return { possible: true, installed: true, devices: [] };
    if (command === 'pickFiles') return [{ name: 'page.png', bytes: 12, handle: 'scan', revision: 'r' }];
    if (command === 'start') return start();
    if (command === 'snapshot')
      return {
        job: 'scanned',
        state: 'completed',
        items: [
          {
            state: 'completed',
            outputs: [
              { name: 'a.pdf', saved: true },
              { name: 'b.pdf', saved: false },
            ],
          },
        ],
      };
  });
  const w = shallowMount(ScanView, { props: { id: 'scan' } });
  try {
    await flushPromises();
    await w
      .findAll('button')
      .find((b) => b.text().includes('Insert pictures'))!
      .trigger('click');
    await flushPromises();
    const create = w.get('button.primary.big.wide');
    await Promise.all([create.trigger('click'), create.trigger('click')]);
    expect(start).toHaveBeenCalledTimes(1);
    expect(create.attributes('disabled')).toBeDefined();
    reject(new Error('cancelled'));
    await flushPromises();
    expect(create.attributes('disabled')).toBeUndefined();
    start.mockResolvedValueOnce('scanned');
    await create.trigger('click');
    expect(start).toHaveBeenCalledTimes(2);
    await flushPromises();
    expect(unsaved.get('scan')?.()).toBe(true);
    const status = jobs.get('scanned')!;
    jobs.set('scanned', {
      ...status,
      items: status.items.map((item) => ({ ...item, outputs: item.outputs.map((o) => ({ ...o, saved: true })) })),
    });
    expect(unsaved.get('scan')?.()).toBe(false);
  } finally {
    w.unmount();
    unsaved.delete('scan');
    running.delete('scan');
  }
});
