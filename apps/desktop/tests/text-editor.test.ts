import { flushPromises, mount } from '@vue/test-utils';
import { it, expect, vi } from 'vitest';
import { shallowRef } from 'vue';
import type { TextBlock } from '@/bindings/TextBlock';
import type { TextDraft } from '@/bindings/TextDraft';
import TextEditor from '@/editor/TextEditor.vue';
import { editorKey, type TextControl } from '@/lib/editor';
const call = vi.hoisted(() => vi.fn().mockResolvedValue(null));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const area = { x: 0, y: 0, w: 40, h: 15 };
const block: TextBlock = {
  index: 0,
  text: 'Text',
  area,
  linked: [],
  fonts: [],
  blocked: '',
  angle: 0,
  align: 'left',
  indent: 0,
  leading: 12,
  lines: 1,
  spans: [
    {
      from: 0,
      to: 4,
      font: 'Test',
      size: 10,
      colour: '#000000',
      bold: false,
      italic: false,
      underline: false,
      strike: false,
      spacing: 0,
      words: 0,
      stretch: 100,
      script: 'normal',
    },
  ],
};
function open() {
  const ed = {
    id: 'a',
    text: shallowRef<TextControl | null>(null),
    pendingText: shallowRef(null),
    open: shallowRef(true),
    onward: shallowRef(null),
    painter: shallowRef(null),
    style: { push: true },
    approved: new Set(),
    edit: vi.fn().mockResolvedValue(true),
  };
  const view = mount(TextEditor, {
    props: { page: 0, block, zoom: 1, width: 100, height: 100, at: { x: 0, y: 5 }, painted: 0 },
    global: { provide: { [editorKey as symbol]: ed }, stubs: { TextBar: true } },
  });
  return { view, ed, field: view.get('textarea') };
}

it('keeps End inside the paragraph while the first layout is loading', async () => {
  let finish!: (d: TextDraft) => void;
  call.mockReturnValueOnce(
    new Promise<TextDraft>((resolve) => {
      finish = resolve;
    }),
  );
  const { view, field } = open();
  const end = new KeyboardEvent('keydown', { key: 'End', cancelable: true, bubbles: true });
  field.element.dispatchEvent(end);
  expect(end.defaultPrevented).toBe(true);
  await field.trigger('keydown', { key: 'End', metaKey: true });
  finish({
    angle: 0,
    area,
    changed: area,
    warnings: [],
    missing: [],
    over: 0,
    carried: null,
    lines: [
      {
        from: 0,
        to: 4,
        x: 0,
        y: 10,
        up: 10,
        down: 2,
        chars: [
          [0, 5],
          [5, 10],
          [10, 15],
          [15, 20],
        ],
      },
    ],
  });
  await flushPromises();
  expect(field.element.selectionStart).toBe(4);
  expect(field.element.selectionEnd).toBe(4);
  view.unmount();
});

it.each(['Escape', 'Cancel', 'scroll'])('handles unfinished typing on %s', async (action) => {
  const { view, field, ed } = open();
  await field.setValue('Changed');
  if (action === 'Escape') await field.trigger('keydown', { key: 'Escape' });
  if (action === 'Cancel') ed.text.value!.cancel();
  view.unmount();
  expect(ed.edit).toHaveBeenCalledTimes(action === 'scroll' ? 1 : 0);
});
