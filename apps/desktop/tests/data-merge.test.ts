import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { DataPreview } from '@/bindings/DataPreview';
import type { OpenedFile } from '@/bindings/OpenedFile';

const bridge = vi.hoisted(() => ({ calls: [] as [string, unknown][], reply: {} as Record<string, (a: never) => unknown> }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string, args: never) => {
    bridge.calls.push([name, args]);
    return Promise.resolve(bridge.reply[name]?.(args) ?? null);
  },
  windowDo: () => Promise.resolve(),
  windowStays: () => Promise.resolve(true),
  listen: () => Promise.resolve(),
}));

import DataMerge from '@/views/DataMerge.vue';

const file = (handle: string, name: string): OpenedFile => ({
  handle,
  revision: 'r',
  name,
  bytes: 100,
  info: null,
  error: null,
});
const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

beforeEach(() => {
  bridge.calls.length = 0;
  bridge.reply = {};
});
afterEach(() => {
  vi.restoreAllMocks();
});

it('pages a wide data preview and keeps the newest preview when several changes arrive', async () => {
  const columns = Array.from({ length: 120 }, (_, i) => ({
    name: `Column_${i + 1}`,
    field: null,
    empty: 0,
    sample: `value ${i + 1}`,
  }));
  const preview: DataPreview = {
    rows: 2,
    columns,
    fields: ['Full name'],
    unfilled: ['Full name'],
    sheets: [],
    sheet: null,
    names: ['001', '002'],
    sameName: [],
    noName: [],
    sameRow: [],
    missing: [],
    refused: [],
  };
  let resolveFirst!: (v: DataPreview) => void;
  let calls = 0;
  bridge.reply.pickFiles = () => [file('csv', 'wide.csv')];
  bridge.reply.previewData = () => {
    calls++;
    if (calls === 1) return new Promise<DataPreview>((resolve) => (resolveFirst = resolve));
    return preview;
  };
  const wrapper = mount(DataMerge, {
    props: { id: 'merge-tab', files: [file('form', 'form.pdf')] },
  });
  await wrapper
    .findAll('button')
    .find((b) => b.text().includes('Choose…'))!
    .trigger('click');
  await flushPromises();
  await wait(250);
  await flushPromises();
  expect(calls).toBe(1);
  // A change while the first preview is still running must wait, not stack another worker call.
  await wrapper.get('input.input').setValue('Full name');
  await wait(250);
  await flushPromises();
  expect(calls).toBe(1);
  resolveFirst(preview);
  await flushPromises();
  await wait(150);
  await flushPromises();
  expect(calls).toBe(2);
  expect(wrapper.findAll('.plan table tbody tr')).toHaveLength(50);
  expect(wrapper.get('.pager').text()).toContain('Columns 1–50 of 120');
  await wrapper
    .findAll('.pager button')
    .find((b) => b.text().includes('Next columns'))!
    .trigger('click');
  await flushPromises();
  expect(wrapper.get('.pager').text()).toContain('Columns 51–100 of 120');
  expect(wrapper.findAll('.plan table tbody tr')).toHaveLength(50);
  wrapper.unmount();
});
