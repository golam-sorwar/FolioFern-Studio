import { searchTools } from '@/lib/search';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string) => Promise.resolve(name === 'history' ? [] : null),
  windowDo: () => Promise.resolve(),
  windowStays: () => Promise.resolve(true),
  listen: () => Promise.resolve(),
}));

import CommandPalette from '@/components/CommandPalette.vue';
import * as store from '@/lib/store';
import { findTools } from '@/lib/tools';
import HomeView from '@/views/HomeView.vue';
import ToolsView from '@/views/ToolsView.vue';

beforeEach(() => {
  store.tabs.splice(1);
  store.activeId.value = 'home';
});

const palette = () => mount(CommandPalette, { global: { stubs: { ModalDialog: { template: '<div><slot /></div>' } } } });

async function searched(query: string) {
  const home = mount(HomeView),
    all = mount(ToolsView),
    quick = palette();
  await home.get('input[type="search"]').setValue(query);
  await all.get('input[type="search"]').setValue(query);
  await quick.get('input').setValue(query);
  await flushPromises();
  return [home.get('#home-results'), all, quick];
}

describe('asking for a tool by what it does to a PDF', () => {
  for (const [query, name] of [
    ['sign pdf', 'Sign with a certificate'],
    ['rotate pdf', 'Rotate pages'],
  ] as const)
    it(`finds “${name}” for “${query}” in every search box`, async () => {
      for (const where of await searched(query)) {
        expect(where.text()).toContain(name);
        expect(where.text()).not.toContain('isn’t something this box understands');
      }
    });

  it('keeps the plain word “sign” for certificate signing', () => {
    expect(findTools('sign')[0]?.id).toBe('sign');
    expect(findTools('sign pdf')[0]?.id).toBe('sign');
    expect(findTools('rotate pdf')[0]?.id).toBe('rotate-pdf');
  });

  it('matches the kind of file for other verbs too', () => {
    for (const [query, id] of [
      ['unlock pdf', 'unlock'],
      ['crop pdfs', 'crop-pdf'],
    ] as const)
      expect(findTools(query).map((t) => t.id)).toContain(id);
  });
});

describe('asking with other everyday words', () => {
  for (const [query, id] of [
    ['add text to pdf', 'add-content'],
    ['convert image', 'convert'],
    ['sql', 'developer-tools'],
    ['timestamp', 'developer-tools'],
    ['color picker', 'capture'],
  ] as const)
    it(`finds something for “${query}”`, () => expect(searchTools(query)[0]?.id).toBe(id));
});
