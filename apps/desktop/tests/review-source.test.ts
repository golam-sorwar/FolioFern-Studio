import { flushPromises, shallowMount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { defineComponent } from 'vue';
import { useJob } from '@/lib/job';
import * as store from '@/lib/store';
import PrepareView from '@/views/PrepareView.vue';
import ReviewText from '@/views/ReviewText.vue';
import TablesView from '@/views/TablesView.vue';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

const info = { type: 'pdf', pages: [{ width: 600, height: 800 }] };
const file = { handle: 'pdf', revision: '1', name: 'ledger.pdf', bytes: 20, info: null, error: null };
const changed = () => store.documents.value[0]!.session.version++;
const props = () => ({ id: 'tool', files: store.offeredFiles() });
function blocked() {
  expect(call.mock.calls.map(([cmd]) => cmd)).not.toContain('start');
  expect(store.notices.at(-1)).toMatchObject({ tone: 'error', text: expect.stringContaining('document changed') });
}
beforeEach(() => {
  store.tabs.push({
    id: 'doc',
    kind: 'document',
    title: file.name,
    file,
    mode: '',
    session: { session: 'session', version: 1, info, bytes: 20 },
  } as unknown as store.Tab);
  store.activeId.value = 'doc';
  store.show('home');
  call.mockReset().mockImplementation(async (cmd) => {
    if (cmd === 'open') return { session: 'preview', version: 0, info };
    if (cmd === 'recognise') return { page: 0, words: [] };
    if (cmd === 'recipes') return { recipes: [] };
    if (cmd === 'planNeeds') return { clashes: [], steps: [] };
    if (cmd === 'tables')
      return [
        {
          name: 'Ledger',
          columns: 1,
          rows: 1,
          notes: [],
          parts: [],
          cells: [{ row: 0, column: 0, text: 'reviewed', down: 1, across: 1 }],
        },
      ];
  });
});
afterEach(() => {
  store.tabs.splice(1);
  store.activeId.value = 'home';
  store.chooseAnother();
  store.notices.splice(0);
  store.running.delete('tool');
  store.unsaved.delete('tool');
});
it('stops a shared job if even the last reviewed input changed', async () => {
  const w = shallowMount(defineComponent({ setup: () => useJob('tool'), render: () => null }));
  try {
    const files = [file, ...store.offeredFiles()];
    changed();
    await w.vm.run(files, [], '{stem}.pdf');
    blocked();
  } finally {
    w.unmount();
  }
});
it('keeps stale reviewed cells out of exports and Data Studio', async () => {
  const w = shallowMount(TablesView, { props: props() });
  try {
    await w.get('form').trigger('submit');
    await flushPromises();
    expect(w.get('td').text()).toBe('reviewed');
    changed();
    for (const action of ['Create Excel file', 'Create CSV', 'Open in Data Studio']) {
      store.notices.splice(0);
      await w
        .findAll('button')
        .find((b) => b.text() === action)!
        .trigger('click');
      blocked();
      expect(store.tabs.some((t) => t.kind === 'tool')).toBe(false);
    }
  } finally {
    w.unmount();
  }
});
it('keeps recognised words off a changed document', async () => {
  const w = shallowMount(ReviewText, { props: props() });
  try {
    await w.get('form').trigger('submit');
    await flushPromises();
    changed();
    await w
      .findAll('button')
      .find((b) => b.text() === 'Create searchable PDF')!
      .trigger('click');
    blocked();
  } finally {
    w.unmount();
  }
});
it('rechecks the reviewed document after planning requirements', async () => {
  const w = shallowMount(PrepareView, { props: { ...props(), preset: '' } });
  try {
    await flushPromises();
    call.mockImplementationOnce(async () => {
      changed();
      return { clashes: [], steps: [] };
    });
    await w.get('form').trigger('submit');
    await flushPromises();
    blocked();
  } finally {
    w.unmount();
  }
});
