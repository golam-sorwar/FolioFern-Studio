import { mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';

const bridge = vi.hoisted(() => ({
  reply: {} as Record<string, (a: never) => unknown>,
  calls: [] as [string, unknown][],
}));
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

import PdfInspector from '@/editor/PdfInspector.vue';
import { clearSessionMarks } from '@/editor/SignaturePad.vue';
import { createEditor, editorKey } from '@/lib/editor';
import type { Tab } from '@/lib/store';

const pdf = { type: 'pdf', pages: [{ width: 400, height: 600 }] };
const file = { handle: 'a.pdf', revision: '1', name: 'a.pdf', bytes: 10, info: pdf, error: null };

beforeEach(() => {
  clearSessionMarks();
  bridge.calls.length = 0;
  bridge.reply = {
    edit: () => ({ session: 's', version: 1, dirty: true, bytes: 10, info: pdf, warnings: [] }),
    pickSave: () => ({ grant: 'g', name: 'signed.pdf' }),
    saveSession: () => ({ session: 's', version: 1, dirty: false, bytes: 10, info: pdf }),
  };
});

describe('a drawn signature saved straight after drawing', () => {
  it('keeps the last stroke in the preview and the first save when the pen pauses', async () => {
    const tab = {
      id: 'd',
      kind: 'document',
      title: 'a.pdf',
      file,
      session: { session: 's', version: 0, dirty: false, bytes: 10, info: pdf },
      mode: 'add',
    } as unknown as Tab;
    const ed = createEditor(tab as Extract<Tab, { kind: 'document' }>, 'add');
    ed.addTool.value = 'signature';
    const w = mount(PdfInspector, {
      attachTo: document.body,
      global: { provide: { [editorKey as symbol]: ed } },
    });
    await nextTick();
    ed.draft.value = { page: 0, area: { x: 50, y: 60, w: 200, h: 80 }, points: [], breaks: [] };
    await nextTick();
    await w
      .findAll('button')
      .find((b) => b.text() === 'Add to page')!
      .trigger('click');
    const el = w.get('svg.sheet').element as SVGElement;
    el.getBoundingClientRect = () =>
      ({ left: 0, top: 0, width: 560, height: 200, right: 560, bottom: 200, x: 0, y: 0, toJSON: () => ({}) }) as DOMRect;
    const fire = (type: string, x: number, y: number) => {
      const E = typeof PointerEvent === 'function' ? PointerEvent : MouseEvent;
      el.dispatchEvent(new E(type, { bubbles: true, clientX: x, clientY: y, button: 0 }));
    };
    const pause = async () => {
      await nextTick();
      await new Promise((resolve) => setTimeout(resolve, 15));
      await nextTick();
    };
    const stroke = async (points: [number, number][]) => {
      fire('pointerdown', points[0]![0], points[0]![1]);
      await pause();
      for (const [x, y] of points.slice(1)) {
        fire('pointermove', x, y);
        await pause();
      }
      const [x, y] = points.at(-1)!;
      fire('pointerup', x, y);
      await pause();
    };
    await stroke([
      [40, 40],
      [80, 50],
      [160, 40],
    ]);
    await stroke([
      [40, 100],
      [90, 110],
      [160, 100],
    ]);
    expect(el.querySelector('path')?.getAttribute('d')).toBe('M40.0 40.0L80.0 50.0L160.0 40.0M40.0 100.0L90.0 110.0L160.0 100.0');
    await w
      .findAll('button')
      .find((b) => b.text() === 'Use signature')!
      .trigger('click');
    expect(await ed.save()).toBe(true);
    const edit = bridge.calls.find(([name]) => name === 'edit')![1] as {
      op: {
        op: string;
        kind: string;
        points: { x: number; y: number }[];
        breaks: number[];
      };
    };
    expect(edit.op.op).toBe('add-shape');
    expect(edit.op.kind).toBe('polyline');
    expect(edit.op.breaks).toEqual([3]);
    expect(edit.op.points).toHaveLength(6);
    const k = Math.min(200 / 120, 80 / 70);
    expect(edit.op.points[0]!.x).toBeCloseTo(50 + (200 - 120 * k) / 2, 5);
    expect(edit.op.points[0]!.y).toBeCloseTo(60 + (80 - 70 * k) / 2, 5);
    expect(edit.op.points[5]!.x).toBeCloseTo(50 + (200 - 120 * k) / 2 + 120 * k, 5);
    expect(edit.op.points[5]!.y).toBeCloseTo(60 + (80 - 70 * k) / 2 + 60 * k, 5);
    w.unmount();
  });
});
