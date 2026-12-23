import { mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { JobSnapshot } from '@/bindings/JobSnapshot';
import type { OpenedFile } from '@/bindings/OpenedFile';

const bridge = vi.hoisted(() => ({ reply: {} as Record<string, (a: never) => unknown>, emit: (_: unknown) => {} }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string, args: never) => Promise.resolve(bridge.reply[name]?.(args) ?? null),
  windowDo: () => Promise.resolve(),
  windowStays: () => Promise.resolve(true),
  listen: (f: (e: unknown) => void) => {
    bridge.emit = f;
    return Promise.resolve();
  },
}));
import NumberInput from '@/components/NumberInput.vue';
import * as store from '@/lib/store';
import { problems } from '@/lib/tools';

const doc = (id: string, dirty: boolean) =>
  ({ id, kind: 'document', title: id, session: { session: id, dirty }, file: {}, mode: '' }) as unknown as store.Tab;
const tick = () => new Promise((r) => setTimeout(r));

beforeEach(() => {
  store.tabs.splice(1);
  store.closing.value = null;
  bridge.reply = {};
});
describe('tabs', () => {
  it('closing twice quickly never reaches the next tab', () => {
    store.tabs.push(doc('a', false), doc('b', true));
    store.closeTab('a');
    store.closeTab('a');
    expect(store.tabs.map((t) => t.id)).toEqual(['home', 'b']);
    store.closeTab('b');
    expect(store.closing.value?.id).toBe('b');
  });
  it('asks before dropping an unsaved result or typed form entry', () => {
    store.tabs.push({ id: 't', kind: 'tool', title: 'Merge', tool: 'merge', files: [] });
    let pending = true;
    store.unsaved.set('t', () => pending);
    store.closeTab('t');
    expect(store.tabs).toHaveLength(2);
    pending = false;
    store.closeTab('t');
    expect(store.tabs).toHaveLength(1);
  });
});
describe('jobs', () => {
  it('notices a job that ends while its first snapshot is on the way', async () => {
    await store.start();
    const item = { state: 'completed', outputs: [] };
    let first = true;
    bridge.reply.snapshot = () => {
      if (!first) return { job: 'j', state: 'completed', items: [item] };
      first = false;
      bridge.emit({ type: 'job', data: { job: 'j', index: 0, item, state: 'completed', sequence: 1 } });
      return { job: 'j', state: 'running', items: [{ state: 'running', outputs: [] }] };
    };
    const s: JobSnapshot | string = await Promise.race([
      store.finished('j'),
      new Promise<string>((r) => setTimeout(() => r('never ended'), 200)),
    ]);
    expect(s).toMatchObject({ state: 'completed' });
  });
});
describe('passwords', () => {
  it('asks for one file at a time', async () => {
    bridge.reply.inspect = ({ handle }: { handle: string }) => ({ handle, name: handle, error: { code: 'passwordRequired' } });
    const file = (handle: string) => ({ handle, name: handle, info: null }) as unknown as OpenedFile;
    const both = Promise.all([store.identify(file('one')), store.identify(file('two'))]);
    await tick();
    for (const name of ['one', 'two']) {
      expect(store.locked.value?.file.name).toBe(name);
      store.locked.value!.done({ ...file(name), info: { type: 'pdf' } } as unknown as OpenedFile);
      await tick();
    }
    expect((await both).every((f) => f.info)).toBe(true);
    expect(store.locked.value).toBeNull();
  });
});
describe('numbers', () => {
  it('leaves typed text alone while its owner rounds the value', async () => {
    // Like a size in per cent: 1234 pixels wide, kept as whole pixels.
    const w = mount(NumberInput, {
      props: {
        modelValue: 100,
        'onUpdate:modelValue': (v: number | null) =>
          w.setProps({ modelValue: Math.round((Math.round(((v ?? 0) / 100) * 1234) / 1234) * 1e4) / 100 }),
      },
    });
    const i = w.get('input');
    for (const t of ['5', '50', '50.', '50.5']) {
      await i.setValue(t);
      expect((i.element as HTMLInputElement).value).toBe(t);
    }
    await i.trigger('blur');
    expect((i.element as HTMLInputElement).value).toBe('50.49');
  });
  it('refuses fractions where only whole numbers make sense', () => {
    const f = { key: 'n', label: 'Pages', type: 'number', value: 1, min: 1 } as const;
    expect(problems([f], { n: 1.5 })).toEqual({ n: 'Use a whole number' });
    expect(problems([{ ...f, decimal: true }], { n: 1.5 })).toEqual({});
  });
});
