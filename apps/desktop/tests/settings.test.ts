import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const bridge = vi.hoisted(() => ({ reply: {} as Record<string, (a: never) => unknown> }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string, args: never) => Promise.resolve(bridge.reply[name]?.(args) ?? null),
  windowDo: () => Promise.resolve(),
  windowStays: () => Promise.resolve(true),
  listen: () => Promise.resolve(),
}));

import { languages } from '@/lib/languages';
import { batchPane, capabilities, showRunning } from '@/lib/store';
import BatchView from '@/views/BatchView.vue';
import SettingsView from '@/views/SettingsView.vue';

beforeEach(() => {
  batchPane.value = 'setup';
  capabilities.value = {
    pdf: true,
    office: true,
    ocrLanguages: ['eng'],
    heic: true,
    background: true,
    archiveCheck: true,
    components: [],
    encoders: [],
    version: '0.4.0',
    platform: 'test',
  };
  bridge.reply.cacheBytes = () => 0;
  bridge.reply.scratch = () => null;
  bridge.reply.languages = () => ({ engine: '5', licence: '', models: [], installed: [] });
  bridge.reply.recipes = () => ({ recipes: [], damaged: [] });
  bridge.reply.watches = () => [];
  bridge.reply.queueOrder = () => [];
  bridge.reply.addedFonts = () => [];
  bridge.reply.components = () => ({ known: [], installed: [] });
});
afterEach(() => {
  capabilities.value = null;
  languages.value = null;
  batchPane.value = 'setup';
});

describe('Settings', () => {
  it('uses everyday words and keeps language files out of the way', async () => {
    const w = mount(SettingsView);
    await flushPromises();
    const text = w.text();
    expect(text).toContain('Follows this computer');
    expect(text).toContain('Your name on comments');
    expect(text).not.toContain('Tesseract');
    expect(text).not.toContain('LibreOffice');
    expect(text).not.toContain('helper');
    const recognition = w.findAll('button[role="tab"]').find((b) => b.text() === 'Text recognition');
    expect(recognition).toBeTruthy();
    await recognition!.trigger('click');
    expect(w.text()).toContain('Languages to read');
    expect(w.find('input[aria-label="Search languages"]').exists()).toBe(false);
    await w.get('button[aria-expanded="false"]').trigger('click');
    expect(w.find('input[aria-label="Search languages"]').exists()).toBe(true);
    expect(w.text()).not.toContain('traineddata');
    expect(w.text()).not.toContain('Tesseract');
  });

  it('does not offer system utility files as languages to read', async () => {
    const listed = {
      engine: '5',
      licence: '',
      models: [
        {
          id: 'eng',
          kind: 'language' as const,
          name: 'English',
          native: 'English',
          script: 'Latin',
          tags: ['en'],
          rtl: false,
          vertical: false,
          files: [{ tier: 'fast' as const, bytes: 1, sha256: '', neural: true, older: true }],
        },
        {
          id: 'snum',
          kind: 'language' as const,
          name: 'snum',
          native: '',
          script: '',
          tags: [],
          rtl: false,
          vertical: false,
          files: [],
        },
      ],
      installed: [
        { id: 'eng', tier: 'fast' as const, bytes: 1, version: '', ours: false, neural: true, older: false, problem: '' },
        { id: 'snum', tier: 'own' as const, bytes: 1, version: '', ours: false, neural: false, older: true, problem: '' },
      ],
    };
    bridge.reply.languages = () => listed;
    languages.value = listed;
    const w = mount(SettingsView);
    await flushPromises();
    await w
      .findAll('button[role="tab"]')
      .find((b) => b.text() === 'Text recognition')!
      .trigger('click');
    expect(w.text()).toContain('English');
    expect(w.text()).not.toContain('snum');
  });

  it('says everything is ready without naming engines', async () => {
    const w = mount(SettingsView);
    await flushPromises();
    const extras = w.findAll('button[role="tab"]').find((b) => b.text() === 'Extras');
    await extras!.trigger('click');
    expect(w.text()).toContain('Everything needed is ready');
    expect(w.text()).not.toContain('veraPDF');
    expect(w.text()).not.toContain('Tesseract');
  });
});

describe('Batch', () => {
  it('keeps a new batch and work that is running in one place', async () => {
    const w = mount(BatchView);
    await flushPromises();
    expect(w.text()).toContain('Set up');
    expect(w.text()).toContain('What’s running');
    expect(w.text()).not.toContain('Nothing is running');
    showRunning();
    await flushPromises();
    expect(w.text()).toContain('Nothing is running');
    expect(w.find('[role="region"][aria-label="What’s running"]').exists()).toBe(true);
  });
});
