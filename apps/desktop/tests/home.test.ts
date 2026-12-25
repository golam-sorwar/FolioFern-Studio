import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';

const bridge = vi.hoisted(() => ({ reply: {} as Record<string, (a: never) => unknown>, calls: [] as [string, unknown][] }));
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

import * as store from '@/lib/store';
import { settings } from '@/lib/store';
import HomeView from '@/views/HomeView.vue';
import MarkdownStudio from '@/views/MarkdownStudio.vue';
import ToolsView from '@/views/ToolsView.vue';

beforeEach(() => {
  store.tabs.splice(1);
  store.activeId.value = 'home';
  bridge.calls.length = 0;
  store.history.value = [];
  settings.favourites = ['edit-pdf', 'merge', 'compress-pdf', 'resize-image', 'compress-image', 'convert'];
  bridge.reply.history = () => [];
});

describe('Home', () => {
  it('shows a restored review without a misleading zero change count', () => {
    const name = 'Comparison of left and right (no decisions)';
    store.leftovers.value = [{ id: 'run/review', name, changes: 0, when: 1000 }];
    const w = mount(HomeView);
    try {
      expect(w.text()).toContain(name);
      expect(w.text()).not.toContain('0 changes');
    } finally {
      w.unmount();
      store.leftovers.value = [];
    }
  });
  it('shows everyday tools beside favourites, without repeating one', async () => {
    const w = mount(HomeView);
    await flushPromises();
    const text = w.text();
    for (const name of [
      'Edit PDF',
      'Compress PDF',
      'Merge',
      'Split',
      'Organise pages',
      'PDF to Word',
      'PDF to Excel',
      'Compare documents',
    ])
      expect(text, name).toContain(name);
    const cards = w.findAll('button.card');
    expect(cards.filter((c) => c.text().includes('Edit PDF'))).toHaveLength(1);
    expect(cards.filter((c) => c.text().includes('Compare documents'))).toHaveLength(1);
  });

  it('searches tools on the page and opens the first match with Enter', async () => {
    const w = mount(HomeView);
    await flushPromises();
    const input = w.get('input[type="search"]');
    await input.setValue('PDF to Word');
    await nextTick();
    expect(w.find('#home-results').text()).toContain('PDF to Word');
    expect(w.find('#fav').exists()).toBe(false);
    await input.trigger('keydown', { key: 'Enter' });
    expect(store.tabs.at(-1)).toMatchObject({ kind: 'tool', tool: 'pdf-to-word' });
    expect((input.element as HTMLInputElement).value).toBe('');
  });

  it('turns a typed request into steps, and says when nothing matches', async () => {
    const w = mount(HomeView);
    await flushPromises();
    const input = w.get('input[type="search"]');
    await input.setValue('compress below 2 MB');
    await nextTick();
    expect(w.find('#home-results').text()).toContain('Compress below 2 MB');
    await input.trigger('keydown', { key: 'Enter' });
    expect(store.tabs.at(-1)).toMatchObject({
      kind: 'tool',
      tool: 'command',
      values: { text: 'compress below 2 MB', option: 0 },
    });

    const second = mount(HomeView);
    await flushPromises();
    const box = second.get('input[type="search"]');
    await box.setValue('zzzz');
    await nextTick();
    expect(second.find('#home-results').text()).toContain('No tool matches');
    await second
      .get('#home-results')
      .findAll('button')
      .find((b) => b.text() === 'Clear')!
      .trigger('click');
    expect(second.find('#fav').exists()).toBe(true);
    expect(second.text()).toContain('Split');
  });

  it('adds and removes a favourite from the All tools card without opening the tool', async () => {
    const w = mount(ToolsView);
    const star = w.get('button[aria-label="Split is a favourite"]');
    expect(star.attributes('aria-pressed')).toBe('false');
    await star.trigger('click');
    await nextTick();
    expect(settings.favourites).toContain('split');
    expect(store.tabs).toHaveLength(1);
    await w.get('button[aria-label="Split is a favourite"]').trigger('click');
    await nextTick();
    expect(settings.favourites).not.toContain('split');
  });

  it('shows the latest five Markdown documents and removes one', async () => {
    store.history.value = Array.from({ length: 7 }, (_, i) => ({
      id: `m${i}`,
      name: `note${i}.md`,
      folder: 'Docs',
      at: i,
      what: 'opened' as const,
      file: { handle: `h${i}`, name: `note${i}.md`, bytes: 10, revision: '1', info: null, error: null },
    }));
    bridge.reply.history = () => store.history.value;
    bridge.reply.forgetHistory = ({ id }: { id: string }) => {
      store.history.value = store.history.value.filter((h) => h.id !== id);
      return null;
    };
    const w = mount(MarkdownStudio, { props: { id: 'md', files: [] } });
    await flushPromises();
    expect(w.findAll('.recent-list li')).toHaveLength(5);
    await w.get('button[aria-label="Remove note0.md from recent documents"]').trigger('click');
    await flushPromises();
    expect(bridge.calls.filter(([name]) => name === 'forgetHistory')).toEqual([['forgetHistory', { id: 'm0' }]]);
    expect(store.history.value.some((h) => h.id === 'm0')).toBe(false);
  });

  it('removes one file from recent files without opening it', async () => {
    bridge.reply.history = () => [
      {
        id: 'one',
        name: 'notes.md',
        folder: 'Work',
        at: 1,
        what: 'opened',
        file: { handle: 'h1', name: 'notes.md', bytes: 120, revision: '1', info: null, error: null },
      },
    ];
    const w = mount(HomeView);
    await flushPromises();
    await w.get('button[aria-label="Remove notes.md from recent files"]').trigger('click');
    await flushPromises();
    expect(bridge.calls.filter(([name]) => name === 'forgetHistory')).toEqual([['forgetHistory', { id: 'one' }]]);
    expect(store.tabs).toHaveLength(1);
  });
});

it('opens files directly and protects recovered changes until discard is confirmed', async () => {
  store.leftovers.value = [{ id: 'one', name: 'First.pdf', changes: 2, when: 1000 }];
  bridge.reply.pickFiles = () => [];
  const w = mount(HomeView);
  try {
    await w
      .findAll('button')
      .find((b) => b.text().includes('Open files'))!
      .trigger('click');
    expect(bridge.calls).toContainEqual(['pickFiles', { many: true, kinds: [] }]);
    const remove = () => w.get('[aria-label="Discard the changes to First.pdf"]').trigger('click');
    await remove();
    await w.get('[autofocus]').trigger('click');
    expect(bridge.calls.some(([name]) => name === 'forgetUnsaved')).toBe(false);
    await remove();
    await w.get('[role=dialog] .danger').trigger('click');
    await flushPromises();
    expect(bridge.calls).toContainEqual(['forgetUnsaved', { id: 'one' }]);
    expect(store.leftovers.value).toEqual([]);
  } finally {
    w.unmount();
    store.leftovers.value = [];
  }
});
