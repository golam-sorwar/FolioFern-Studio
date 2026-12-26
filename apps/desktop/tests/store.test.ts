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
  store.activeId.value = 'home';
  store.closing.value = null;
  store.offerCurrent.value = false;
  store.reviewedTables.clear();
  bridge.reply = {};
});
describe('tabs', () => {
  it('reopens pictures from history in the editor even with an uncommon extension', async () => {
    for (const name of ['logo.SVG', 'image.psd', 'photo.jfif']) {
      bridge.reply.open = () => ({ session: name, warnings: [] });
      const file = { handle: name, name, info: { type: 'image' } } as OpenedFile;
      await store.reopen({ name, file, id: name, folder: '', at: 1, what: 'opened' });
      expect(store.activeId.value).toBe('doc-' + name);
    }
  });
  it('sends a video with unknown dimensions to the video tool alongside other file types', async () => {
    const files = [
      { handle: 'video', name: 'movie.flv', info: { type: 'media', details: { videoTracks: 1, width: 0, audioTracks: 1 } } },
      { handle: 'audio', name: 'audio.mka', info: { type: 'media', details: { videoTracks: 0, width: 0, audioTracks: 1 } } },
      { handle: 'text', name: 'readme.MD', info: { type: 'document', format: 'md' } },
      { handle: 'office', name: 'sheet.xlsx', info: { type: 'document', format: 'xlsx' } },
    ] as OpenedFile[];
    await store.openFiles(files);
    const opened = store.tabs.flatMap((t) => (t.kind === 'tool' ? t.files.map((file) => [t.tool, file.handle]) : []));
    expect(opened).toEqual([
      ['convert-video', 'video'],
      ['convert-audio', 'audio'],
      ['markdown-studio', 'text'],
      ['office-to-pdf', 'office'],
    ]);
  });
  it('keeps a document sent while a close question is waiting', async () => {
    await store.start();
    store.closing.value = doc('pending', true);
    bridge.emit({ type: 'opened', data: [{ handle: 'note', name: 'note.md', info: { type: 'document', format: 'md' } }] });
    await tick();
    expect(store.tabs).toHaveLength(1);
    store.closing.value = null;
    await tick();
    expect(store.tabs[1]?.title).toBe('note.md');
  });
  it('waits for the window close question before asking for a password after inspection', async () => {
    const file = { handle: 'locked', name: 'locked.pdf' } as OpenedFile;
    bridge.reply.inspect = () => ({ ...file, error: { code: 'passwordRequired' } });
    const opening = store.openFiles([file]);
    store.leaving.value = { unsaved: ['note.md'], working: false };
    await tick();
    const early = store.locked.value;
    store.leaving.value = null;
    await tick();
    const prompt = store.locked.value;
    prompt?.done(null);
    await opening;
    expect(early).toBeNull();
    expect(prompt?.file.name).toBe(file.name);
  });
  it('keeps focus on a close question that appears while an image is opening', async () => {
    const file = { handle: 'img', name: 'picture.png', info: { type: 'image' } } as OpenedFile;
    bridge.reply.open = () => {
      store.closing.value = doc('pending', true);
      return { session: 'img', warnings: [] };
    };
    const opening = store.openFiles([file]);
    await tick();
    const before = store.activeId.value;
    store.closing.value = null;
    await opening;
    expect(before).toBe('home');
    expect(store.activeId.value).toBe('doc-img');
  });
  it('only a drop sends a file to the active tool', async () => {
    await store.start();
    const data = [{ handle: 'image', name: 'valley.png', info: { type: 'image' } }];
    const receive = vi.fn();
    store.dropped.value = receive;
    bridge.reply.open = () => ({ session: 'image', warnings: [] });
    try {
      bridge.emit({ type: 'opened', data });
      await tick();
      expect(receive).not.toHaveBeenCalled();
      expect(store.activeId.value).toBe('doc-image');
      bridge.emit({ type: 'dropped', data });
      expect(receive).toHaveBeenCalledWith(data);
    } finally {
      store.dropped.value = null;
    }
  });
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
describe('opening a tool on a document that is already open', () => {
  const file = { handle: 'disk', revision: 'old', name: 'a.pdf', bytes: 10, info: { type: 'pdf' }, error: null };
  function live() {
    store.tabs.push({
      id: 'doc-1',
      kind: 'document',
      title: 'a.pdf',
      mode: 'view',
      file,
      session: { session: 'live', bytes: 24, info: { type: 'pdf' }, dirty: true, version: 3 },
    } as unknown as store.Tab);
    store.activeId.value = 'doc-1';
  }
  it('gives the form the edited session, and the same handle when the file is chosen again', () => {
    live();
    store.openTool('rotate-pdf');
    const opened = store.tabs.find((t) => t.kind === 'tool' && t.tool === 'rotate-pdf');
    expect(opened?.kind === 'tool' ? opened.files[0] : null).toMatchObject({ handle: 'live', bytes: 24, revision: '' });
    store.openTool('crop-pdf', [file as unknown as OpenedFile]);
    const crop = store.tabs.find((t) => t.kind === 'tool' && t.tool === 'crop-pdf');
    expect(crop?.kind === 'tool' ? crop.files[0]?.handle : '').toBe('live');
  });
  it('does not open another tool while a close question is waiting', () => {
    live();
    store.closing.value = store.tabs[1] ?? null;
    const before = store.tabs.length;
    store.openTool('edit-pdf');
    expect(store.tabs).toHaveLength(before);
    expect(store.activeId.value).toBe('doc-1');
  });
  it('focuses the open document instead of reading the disk file again', async () => {
    live();
    let opened = false;
    bridge.reply.open = () => {
      opened = true;
      return { session: 'other', warnings: [] };
    };
    store.modeSetters.set('doc-1', () => Promise.resolve(false));
    await store.openFiles([file as unknown as OpenedFile], 'form');
    expect(opened).toBe(false);
    expect(store.tabs.filter((t) => t.kind === 'document')).toHaveLength(1);
    const tab = store.tabs.find((t) => t.id === 'doc-1');
    expect(tab?.kind === 'document' ? tab.mode : '').toBe('view');
    store.modeSetters.delete('doc-1');
  });
  it('opens the disk file when that is asked for', async () => {
    live();
    bridge.reply.open = () => ({ session: 'disk', warnings: [], bytes: 10, info: { type: 'pdf' }, dirty: false, version: 1 });
    await store.openFiles([file as unknown as OpenedFile], '', true);
    expect(store.tabs.filter((t) => t.kind === 'document').map((t) => t.id)).toEqual(['doc-1', 'doc-disk']);
  });
  it('opens reviewed cells in a new Data Studio tab', () => {
    store.openReviewedTable({ sheetName: 'Prices', sourceName: 'a.pdf' } as never);
    const tab = store.tabs.at(-1);
    expect(tab).toMatchObject({ kind: 'tool', tool: 'data-studio', title: 'Prices' });
    expect(tab && store.reviewedTables.get(tab.id)).toMatchObject({ sourceName: 'a.pdf' });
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
