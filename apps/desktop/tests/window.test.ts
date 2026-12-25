import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { OpenedFile } from '@/bindings/OpenedFile';

const bridge = vi.hoisted(() => ({
  reply: {} as Record<string, (a: never) => unknown>,
  calls: [] as [string, unknown][],
  close: () => {},
}));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string, args: never) => {
    bridge.calls.push([name, args]);
    return Promise.resolve(bridge.reply[name]?.(args) ?? null);
  },
  windowDo: (what: string) => {
    bridge.calls.push([what, null]);
    return Promise.resolve();
  },
  windowStays: () => Promise.resolve(true),
  listen: (_: unknown, close: () => void) => {
    bridge.close = close;
    return Promise.resolve();
  },
}));

import CommandPalette from '@/components/CommandPalette.vue';
import PdfInspector from '@/editor/PdfInspector.vue';
import { createEditor, editorKey } from '@/lib/editor';
import { explain } from '@/lib/format';
import { findAnything, searchTools } from '@/lib/search';
import * as store from '@/lib/store';
import DataStudio from '@/views/DataStudio.vue';
import FormBuilder from '@/views/FormBuilder.vue';
import HomeView from '@/views/HomeView.vue';
import ToolsView from '@/views/ToolsView.vue';

const file = (name: string, info: unknown = null): OpenedFile =>
  ({ handle: name, revision: '1', name, bytes: 10, info, error: null }) as OpenedFile;
const pdf = { type: 'pdf', pages: [{ width: 100, height: 100 }] };
const offerDocument = () => {
  store.tabs.push({
    id: 'd',
    kind: 'document',
    title: 'report.pdf',
    file: file('report.pdf', pdf),
    session: { session: 's', version: 0, dirty: false, bytes: 10, info: pdf },
    mode: '',
  } as unknown as store.Tab);
  store.activeId.value = 'd';
  store.show('home');
};

beforeEach(() => {
  store.tabs.splice(1);
  store.activeId.value = 'home';
  store.closing.value = null;
  store.leaving.value = null;
  store.palette.value = false;
  store.offerCurrent.value = false;
  store.history.value = [];
  store.notices.splice(0);
  bridge.calls.length = 0;
  bridge.reply = { history: () => [] };
});

describe('search in ordinary words', () => {
  const first = (q: string) => searchTools(q)[0]?.id;

  it('leads with the tool an everyday phrase means', () => {
    const asked: [string, string][] = [
      ['PDF to spreadsheet', 'pdf-to-excel'],
      ['Scan to PDF', 'scan'],
      ['Remove bg', 'remove-background'],
      ['Background removal', 'remove-background'],
      ['Blur background', 'remove-background'],
      ['Flip PDF', 'rotate-pdf'],
      ['Make PDF searchable', 'ocr'],
      ['Prepare passport photo', 'resize-image'],
      ['sign a contract', 'sign'],
      ['e-sign', 'sign'],
      ['add my signature', 'add-content'],
      ['rotate a picture', 'rotate-image'],
      ['rotate pdf', 'rotate-pdf'],
      ['join files', 'merge'],
      ['make smaller', 'compress-pdf'],
      ['make the file smaller', 'compress-pdf'],
      ['reduce file size', 'compress-pdf'],
      ['make a photo smaller', 'compress-image'],
      ['separate pages', 'split'],
      ['password', 'protect'],
      ['lock pdf', 'protect'],
      ['remove the password', 'unlock'],
      ['word to pdf', 'office-to-pdf'],
      ['excel to pdf', 'sheets-to-pdf'],
      ['jpg to pdf', 'images-to-pdf'],
      ['pdf to jpg', 'pdf-to-jpg'],
      ['ocr', 'ocr'],
      ['screenshot', 'capture'],
      ['unzip', 'files'],
      ['copy to usb', 'copy-files'],
      ['hide text', 'redact'],
      ['print', 'view-pdf'],
    ];
    for (const [words, tool] of asked) expect(first(words), words).toBe(tool);
  });

  it('keeps a drawn signature apart from signing with a certificate', () => {
    for (const words of ['sign pdf', 'sign document', 'signature'])
      expect(
        searchTools(words)
          .slice(0, 2)
          .map((t) => t.id)
          .sort(),
        words,
      ).toEqual(['add-content', 'sign']);
    expect(findAnything('digital signature').rows[0]?.key).toBe('sign');
  });

  it('finds the places that are not tools', () => {
    expect(findAnything('dark mode').rows[0]).toMatchObject({ place: 'settings' });
    expect(findAnything('updates').rows[0]).toMatchObject({ place: 'updates' });
    expect(findAnything('history').rows[0]).toMatchObject({ place: 'history' });
    expect(findAnything('dark mode').missed).toBe('');
  });

  it('shows the same answers on All tools and in the search box', async () => {
    const all = mount(ToolsView);
    await all.get('input[type="search"]').setValue('join files');
    expect(all.get('button.pick, button.card, li button').text()).toContain('Merge');
    all.unmount();

    store.palette.value = true;
    const box = mount(CommandPalette, { attachTo: document.body });
    const field = box.get('input[role="combobox"]');
    await field.setValue('dark mode');
    expect(box.findAll('[role="option"]')[0]!.text()).toContain('Settings');
    await field.trigger('keydown', { key: 'Enter' });
    expect(store.activeId.value).toBe('settings');
    box.unmount();
  });

  it('opens the row that was chosen, not the one the words name', () => {
    store.openSearched('json formatter', 'merge');
    expect(store.active.value).toMatchObject({ tool: 'merge' });
  });

  it('gives a typed request the document that is offered by name', async () => {
    offerDocument();
    const w = mount(HomeView);
    await flushPromises();
    await w.get('input[type="search"]').setValue('remove pages 2-3');
    await w.get('input[type="search"]').trigger('keydown.enter');
    await flushPromises();
    expect(store.active.value).toMatchObject({ kind: 'tool', files: [{ name: 'report.pdf' }] });
    expect(bridge.calls.some(([name]) => name === 'pickFiles')).toBe(false);
  });
});

describe('opening', () => {
  it('reads a file once when it is asked for twice', async () => {
    let answer!: () => void;
    const identified = new Promise<void>((r) => (answer = r));
    const picture = file('hills.jpg', { type: 'image' });
    bridge.reply.inspect = () => identified.then(() => picture);
    bridge.reply.open = () => ({ session: 's', version: 0, dirty: false, bytes: 10, info: picture.info });
    const raw = file('hills.jpg');
    const both = [store.openFiles([raw]), store.openFiles([raw])];
    expect(store.opening.size).toBe(1);
    answer();
    await Promise.all(both);
    expect(store.opening.size).toBe(0);
    expect(bridge.calls.filter(([name]) => name === 'inspect')).toHaveLength(1);
    expect(store.tabs.filter((t) => t.kind !== 'home')).toHaveLength(1);
  });
});

describe('the system file window', () => {
  it('is asked for once however often the button is pressed', async () => {
    const real = await vi.importActual<typeof import('@/lib/bridge')>('@/lib/bridge');
    let answer!: (r: unknown) => void;
    const fetch = vi.fn(() => new Promise((r) => (answer = r)));
    vi.stubGlobal('fetch', fetch);
    const first = real.call('pickFiles', { many: false, kinds: ['pdf'] });
    expect(await real.call('pickFiles', { many: false, kinds: ['pdf'] })).toEqual([]);
    expect(fetch).toHaveBeenCalledTimes(1);
    answer({ ok: true, json: () => Promise.resolve([file('a.pdf')]) });
    expect(await first).toHaveLength(1);
    vi.unstubAllGlobals();
  });
});

describe('closing while something is under way', () => {
  const tool = () => store.tabs.push({ id: 't', kind: 'tool', title: 'Merge', tool: 'merge', files: [] });

  it('asks before a tab or the window with running work is closed', async () => {
    bridge.reply.unsaved = () => [];
    await store.start();
    tool();
    let busy = true;
    store.running.set('t', () => busy);
    store.closeTab('t');
    expect(store.tabs).toHaveLength(2);
    expect(store.closing.value?.id).toBe('t');
    bridge.close();
    expect(store.leaving.value).toMatchObject({ working: true });
    busy = false;
    store.closeTab('t');
    expect(store.tabs).toHaveLength(1);
  });

  it('asks before fields laid out on a form are dropped', async () => {
    bridge.reply.open = () => ({ session: 's', version: 0, dirty: false, bytes: 10, info: pdf });
    bridge.reply.page = () => ({ kind: 'text', fields: [], blocks: [], runs: [] });
    store.tabs.push({ id: 'b', kind: 'tool', title: 'Build a form', tool: 'build-form', files: [] });
    const w = mount(FormBuilder, {
      props: { id: 'b', files: [file('form.pdf', pdf)] },
      global: { stubs: { TileSurface: { template: '<div><slot /></div>' }, FileList: true } },
    });
    await flushPromises();
    expect(store.hasUnsaved(store.tabs[1]!)).toBe(false);
    await w
      .findAll('button')
      .find((b) => b.text() === 'Add field')!
      .trigger('click');
    expect(store.hasUnsaved(store.tabs[1]!)).toBe(true);
    w.unmount();
  });
});

describe('text typed in Add text and not put on a page', () => {
  const editor = () => {
    bridge.reply.pickSave = () => ({ grant: 'g', name: 'copy.pdf' });
    bridge.reply.saveSession = () => ({ session: 's', version: 0, dirty: false, bytes: 10, info: pdf });
    const tab = {
      id: 'd',
      kind: 'document',
      title: 'a.pdf',
      file: file('a.pdf', pdf),
      session: { session: 's', version: 0, dirty: false, bytes: 10, info: pdf },
      mode: 'add',
    } as unknown as Extract<store.Tab, { kind: 'document' }>;
    const ed = createEditor(tab, 'add');
    const w = mount(PdfInspector, { global: { provide: { [editorKey as symbol]: ed } } });
    return { ed, w };
  };

  it('is said, not left out of a saved copy', async () => {
    const { ed, w } = editor();
    await w.get('textarea[placeholder="Type here"]').setValue('ZEBRA');
    expect(ed.pending.value).toBe(true);
    // Another tool of the same document does not make it go away.
    ed.mode.value = 'edit';
    expect(await ed.save()).toBe(false);
    expect(bridge.calls.some(([name]) => name === 'pickSave')).toBe(false);
    expect(store.notices.at(-1)?.title).toBe('Your typed text isn’t on a page yet');
    w.unmount();
  });

  it('lets the copy be saved once the box is cleared', async () => {
    const { ed, w } = editor();
    const box = w.get('textarea[placeholder="Type here"]');
    await box.setValue('ZEBRA');
    await box.setValue('');
    expect(ed.pending.value).toBe(false);
    expect(await ed.save()).toBe(true);
    w.unmount();
  });
});

describe('steps lined up for a table', () => {
  it('are not dropped with the tab without asking', async () => {
    const table = {
      sourceName: 't.csv',
      sourceKind: 'csv' as const,
      sheetName: null,
      availableSheets: [],
      delimiter: ',',
      encoding: 'utf-8',
      dateConvention: 'ymd' as const,
      headers: ['id'],
      columns: [{ index: 0, name: 'id', inferred: 'text' as const, emptyCount: 0, hasLeadingZeros: false, hasLongDigits: false }],
      rows: [{ sourceRow: 2, cells: ['1'] }],
      warnings: [],
    };
    store.tabs.push({ id: 'ds', kind: 'tool', title: 'Data Studio', tool: 'data-studio', files: [] });
    const w = mount(DataStudio, { props: { id: 'ds', initialLeft: table } });
    await flushPromises();
    expect(store.hasUnsaved(store.tabs[1]!)).toBe(false);
    const button = (text: string) => w.findAll('button').find((b) => b.text().startsWith(text))!;
    await button('Transform (').trigger('click');
    await button('Add step').trigger('click');
    expect(w.findAll('[aria-label="Queued transform steps"] li')).toHaveLength(1);
    expect(store.hasUnsaved(store.tabs[1]!)).toBe(true);
    w.unmount();
  });
});

describe('a rename that stopped', () => {
  it('says which files to look at and stays on screen', () => {
    const stopped = explain({ code: 'invalidRequest', detail: 'the rename stopped (file error: busy). a.txt is now b.txt' });
    expect(stopped.title).toBe('The rename stopped');
    expect(stopped.next).toContain('a.txt is now b.txt');
    expect(stopped.next).not.toContain('setting');
    vi.useFakeTimers();
    store.report({ code: 'invalidRequest', detail: 'the rename stopped (file error: busy). a.txt is now b.txt' });
    vi.advanceTimersByTime(60_000);
    expect(store.notices).toHaveLength(1);
    vi.useRealTimers();
  });
  it('says when an earlier one was undone', () => {
    const undone = explain({
      code: 'invalidRequest',
      detail: 'an interrupted rename in this folder has been undone. Check the names, then choose the files again',
    });
    expect(undone.title).toBe('An interrupted rename was undone');
    expect(undone.next).toBe('Check the names in this folder, then choose the files again.');
  });
});
