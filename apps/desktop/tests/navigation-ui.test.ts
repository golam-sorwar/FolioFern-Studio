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
import ToolsView from '@/views/ToolsView.vue';

const keptNames = [
  'Edit PDF',
  'Compress PDF',
  'Merge',
  'Split',
  'Organise pages',
  'PDF to Word',
  'PDF to Excel',
  'Compare documents',
];
const freshNames = ['Fill or build a form', 'Scan from a device', 'Resize image', 'Markdown Studio'];

function pinButton(root: ReturnType<typeof mount>, tool: string) {
  const row = root.findAll('li').find((el) => el.text().includes(tool));
  return row?.findAll('button').find((b) => {
    const label = `${b.attributes('aria-label') ?? ''} ${b.attributes('title') ?? ''} ${b.text()}`;
    return /\bpin(?:ned)?\b/i.test(label);
  });
}

beforeEach(() => {
  store.tabs.splice(1);
  store.activeId.value = 'home';
  bridge.calls.length = 0;
  store.history.value = [];
  settings.homeSet = 'kept';
  settings.favourites = ['edit-pdf', 'merge', 'compress-pdf', 'resize-image', 'compress-image', 'convert'];
  settings.pins = ['markdown-studio', 'data-studio', 'capture', 'files', 'developer-tools'];
  bridge.reply.history = () => [];
});

describe('Home', () => {
  it('shows the kept everyday names beside the default favourites', async () => {
    const w = mount(HomeView);
    await flushPromises();
    const text = w.text();
    for (const name of keptNames) expect(text, name).toContain(name);
    const cards = w.findAll('button.card');
    expect(cards.filter((c) => c.text().includes('Edit PDF'))).toHaveLength(1);
    expect(cards.filter((c) => c.text().includes('Compare documents'))).toHaveLength(1);
  });

  it('shows the fresh home set once each when favourites are empty', async () => {
    settings.homeSet = 'fresh';
    settings.favourites = [];
    const w = mount(HomeView);
    await flushPromises();
    const cards = w.findAll('button.card');
    for (const name of freshNames) {
      expect(w.text(), name).toContain(name);
      expect(
        cards.filter((c) => c.text().includes(name)),
        name,
      ).toHaveLength(1);
    }
    const labels = cards.map((c) => c.get('strong').text());
    expect(new Set(labels).size).toBe(labels.length);
  });

  it('opens compare folders in Files when Enter is pressed', async () => {
    const w = mount(HomeView);
    await flushPromises();
    const input = w.get('input[type="search"]');
    await input.setValue('compare folders');
    await nextTick();
    await input.trigger('keydown', { key: 'Enter' });
    expect(store.tabs.at(-1)).toMatchObject({ kind: 'tool', tool: 'files', values: { section: 'compare-folders' } });
  });
});

describe('All tools', () => {
  it('pins a tool and leaves its name on the page', async () => {
    const before = [...settings.pins];
    const w = mount(ToolsView);
    const pin = pinButton(w, 'Split');
    expect(pin, 'Pin button').toBeTruthy();
    await pin!.trigger('click');
    await flushPromises();
    expect(settings.pins).not.toEqual(before);
    expect(w.text()).toContain('Split');
  });
});
