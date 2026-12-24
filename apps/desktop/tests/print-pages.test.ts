import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { loadQueueDraft, saveQueueDraft, QUEUE_STORAGE_KEY, printPages } from '@/lib/print';
import * as bridge from '@/lib/bridge';
import * as tiles from '@/lib/tiles';

const send = (name: string, proceed = () => true) => printPages(name, [{ width: 24, height: 24 }], [0], name + '.pdf', proceed);
const handoff = vi.fn(async () => {});
beforeEach(() => {
  vi.spyOn(bridge, 'windowDo').mockImplementation(handoff);
  vi.spyOn(bridge, 'draw').mockResolvedValue({} as Awaited<ReturnType<typeof bridge.draw>>);
  vi.spyOn(tiles, 'paint').mockImplementation(() => document.createElement('canvas'));
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({ drawImage() {} } as unknown as CanvasRenderingContext2D);
  vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation((cb) => cb(new Blob(['page'])));
  vi.spyOn(HTMLImageElement.prototype, 'decode').mockResolvedValue();
  vi.spyOn(URL, 'createObjectURL').mockImplementation(() => 'blob:' + crypto.randomUUID());
  vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});
});
afterEach(() => {
  window.dispatchEvent(new Event('afterprint'));
  vi.restoreAllMocks();
  handoff.mockReset();
});
it('hands only the current document to consecutive dialogs and releases the last one on close', async () => {
  const title = document.title,
    count = document.adoptedStyleSheets.length;
  await send('one');
  const first = document.querySelector('img')!.src;
  await send('two');
  expect(document.querySelectorAll('#sheets img')).toHaveLength(1);
  expect(document.querySelector('img')!.src).not.toBe(first);
  expect(URL.revokeObjectURL).toHaveBeenCalledWith(first);
  expect(document.title).toBe('two');
  window.dispatchEvent(new Event('afterprint'));
  expect(document.title).toBe(title);
  expect(document.adoptedStyleSheets).toHaveLength(count);
  expect(document.querySelector('#sheets')).toBeNull();
});
it('rejects cancelled preparation and concurrent submissions before opening the dialog', async () => {
  await expect(send('cancelled', () => false)).rejects.toThrow();
  expect(handoff).not.toHaveBeenCalled();
  const first = send('one');
  await expect(send('repeat')).rejects.toThrow();
  await first;
  expect(handoff).toHaveBeenCalledTimes(1);
});
it('stops between files and records dialog handoff without claiming print success', async () => {
  const { flushPromises, shallowMount } = await import('@vue/test-utils');
  const { default: PrintDialog } = await import('@/editor/PrintDialog.vue');
  const info = { pages: [{ width: 24, height: 24 }] } as import('@/bindings/PdfInfo').PdfInfo;
  const source = {
    info: { value: info },
    tab: { title: 'one.pdf', file: { handle: 'h', revision: 'r' } as import('@/bindings/OpenedFile').OpenedFile },
    ready: async () => true,
  };
  const prepared = vi.fn(async () => 'job');
  let release!: () => void;
  const wait = new Promise<void>((ok) => (release = ok));
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string) => {
    if (name === 'printers') return [];
    if (name === 'start') return prepared();
    if (name === 'snapshot') return { state: 'completed', items: [{ outputs: [{ handle: 'p' }] }] };
    if (name === 'useOutput') {
      await wait;
      return { handle: 'f' };
    }
    if (name === 'open') return { session: 's', info };
  }) as typeof bridge.call);
  saveQueueDraft(
    localStorage,
    ['a', 'b'].map((id) => ({ id, name: 'one.pdf', pages: 'all', count: 1, copies: 1, status: 'pending' })),
  );
  const w = shallowMount(PrintDialog, {
    props: { source },
    global: { stubs: { ModalDialog: { template: '<div><slot /></div>' } } },
  });
  try {
    const click = (label: string) =>
      w
        .findAll('button')
        .find((b) => b.text() === label)!
        .trigger('click');
    await flushPromises();
    await click('Review and print…');
    await click('Confirm and print');
    await flushPromises();
    await click('Stop after this file');
    release();
    await flushPromises();
    expect(handoff).toHaveBeenCalledTimes(1);
    expect(prepared).toHaveBeenCalledTimes(1);
    expect(loadQueueDraft(localStorage)?.map((job) => job.status)).toEqual(['dialog', 'pending']);
  } finally {
    w.unmount();
    localStorage.removeItem(QUEUE_STORAGE_KEY);
  }
});
