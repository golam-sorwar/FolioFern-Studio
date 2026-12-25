import { mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import SignaturePad, {
  boundsOf,
  cleanImagePixels,
  clearSessionMarks,
  cropMask,
  fitProportional,
  forgetMark,
  inkStrokes,
  rememberMark,
  rotateStrokes,
  sessionMarks,
  strokePath,
} from '@/editor/SignaturePad.vue';

function pixels(width: number, height: number) {
  const data = new Uint8ClampedArray(width * height * 4);
  for (let i = 0; i < width * height; i++) {
    data[i * 4] = 255;
    data[i * 4 + 1] = 255;
    data[i * 4 + 2] = 255;
    data[i * 4 + 3] = 255;
  }
  return data;
}
function ink(data: Uint8ClampedArray, width: number, x: number, y: number, rgb: [number, number, number] = [22, 50, 92]) {
  const at = (y * width + x) * 4;
  data[at] = rgb[0];
  data[at + 1] = rgb[1];
  data[at + 2] = rgb[2];
  data[at + 3] = 255;
}

describe('visual signature helpers', () => {
  it('removes light paper and crops to the ink', () => {
    const w = 10,
      h = 8,
      data = pixels(w, h);
    for (let y = 2; y <= 4; y++) for (let x = 2; x <= 4; x++) ink(data, w, x, y);
    const cropped = cleanImagePixels(data, w, h, { paper: 235, trim: true });
    expect([cropped.width, cropped.height]).toEqual([3, 3]);
    expect(cropped.mask.filter((v) => v > 100).length).toBe(9);
    const whole = cleanImagePixels(data, w, h, { paper: 235, trim: false });
    expect([whole.width, whole.height]).toEqual([10, 8]);
    expect(whole.mask[0]).toBe(0);
    // A stricter paper value removes pale grey that the normal threshold keeps.
    const faint = pixels(w, h);
    ink(faint, w, 1, 1, [190, 190, 190]);
    expect(inkStrokes(cleanImagePixels(faint, w, h, { paper: 235 }).mask, 1, 1).points.length).toBeGreaterThan(0);
    expect(cleanImagePixels(faint, w, h, { paper: 180 }).width).toBe(0);
  });
  it('crops a mask and reports empty input', () => {
    const mask = new Uint8Array(16);
    mask[5] = 200;
    mask[10] = 100;
    const c = cropMask(mask, 4, 4);
    expect([c.width, c.height]).toEqual([2, 2]);
    expect(Array.from(c.mask)).toEqual([200, 0, 0, 100]);
    expect(cropMask(new Uint8Array(4), 2, 2).width).toBe(0);
    expect(cleanImagePixels(new Uint8ClampedArray(0), 2, 2).width).toBe(0);
  });
  it('turns ink runs into strokes with a break between separate runs', () => {
    const w = 8,
      h = 4,
      mask = new Uint8Array(w * h);
    for (const x of [1, 2, 3, 5, 6]) mask[1 * w + x] = 220;
    const s = inkStrokes(mask, w, h, { columns: 8, rows: 4, threshold: 48 });
    expect(s.breaks).toEqual([2]);
    expect(s.points).toHaveLength(4);
    expect(s.points[0]).toEqual({ x: 1.5, y: 1.5 });
    expect(s.points[1]).toEqual({ x: 3.5, y: 1.5 });
    expect(s.points[2]).toEqual({ x: 5.5, y: 1.5 });
    expect(s.points[3]).toEqual({ x: 6.5, y: 1.5 });
    expect(strokePath(s.points, s.breaks)).toBe('M1.5 1.5L3.5 1.5M5.5 1.5L6.5 1.5');
  });
  it('keeps one scale when fitting and turning a mark', () => {
    const points = [
      { x: 0, y: 0 },
      { x: 20, y: 0 },
      { x: 20, y: 10 },
      { x: 0, y: 10 },
    ];
    const box = { x: 0, y: 0, w: 100, h: 100 },
      flat = fitProportional(points, [], box, { margin: 10 }),
      flatBounds = boundsOf(flat.points)!;
    expect(Math.round(flatBounds.w)).toBe(80);
    expect(Math.round(flatBounds.h)).toBe(40);
    expect(Math.round(flatBounds.x)).toBe(10);
    expect(Math.round(flatBounds.y)).toBe(30);
    const turned = fitProportional(points, [], box, { margin: 10, rotation: 90 }),
      turnedBounds = boundsOf(turned.points)!;
    expect(Math.round(turnedBounds.w)).toBe(40);
    expect(Math.round(turnedBounds.h)).toBe(80);
    expect(Math.round(turnedBounds.x)).toBe(30);
    expect(Math.round(turnedBounds.y)).toBe(10);
    const rotated = rotateStrokes(
      [
        { x: 0, y: 0 },
        { x: 10, y: 0 },
      ],
      [],
      90,
    );
    expect(Math.round(rotated.points[0]!.x)).toBe(5);
    expect(Math.round(rotated.points[0]!.y)).toBe(-5);
  });
  it('keeps reusable marks in memory only and forgets them when removed', () => {
    clearSessionMarks();
    const a = rememberMark({
      label: 'Initials',
      kind: 'draw',
      points: [
        { x: 1, y: 1 },
        { x: 2, y: 2 },
      ],
      breaks: [],
      width: 2,
      colour: '#16325c',
      rotation: 0,
      text: '',
      style: 'script',
      bold: false,
      italic: false,
      paper: 235,
      trim: true,
    });
    const b = rememberMark({ ...a, label: 'Signature' });
    expect(a.id).not.toBe(b.id);
    expect(sessionMarks().map((m) => m.label)).toEqual(['Initials', 'Signature']);
    forgetMark(a.id);
    expect(sessionMarks().map((m) => m.id)).toEqual([b.id]);
    clearSessionMarks();
    expect(sessionMarks()).toEqual([]);
  });
});

describe('SignaturePad', () => {
  beforeEach(() => clearSessionMarks());
  it('labels a visual mark apart from a certificate signature and offers its modes', () => {
    const w = mount(SignaturePad, { attachTo: document.body });
    expect(w.text()).toContain('Visual mark');
    expect(w.text()).toContain('not a certificate signature');
    expect(w.text()).toContain('Kept only until you close QuireHut');
    expect(w.findAll('[role=radio]').map((b) => b.text())).toEqual(['Draw', 'Type', 'Picture']);
    expect(w.text()).toContain('Undo last stroke');
    expect(w.find('input[aria-label="Signature text"]').exists()).toBe(false);
    w.unmount();
  });
  it('draws, undoes a stroke, turns it and emits a visual mark', async () => {
    const w = mount(SignaturePad, { attachTo: document.body }),
      svg = w.get('svg.sheet'),
      el = svg.element as SVGElement;
    el.getBoundingClientRect = () =>
      ({ left: 0, top: 0, width: 560, height: 200, right: 560, bottom: 200, x: 0, y: 0, toJSON: () => ({}) }) as DOMRect;
    const fire = (type: string, x: number, y: number) => {
      const E = typeof PointerEvent === 'function' ? PointerEvent : MouseEvent;
      el.dispatchEvent(new E(type, { bubbles: true, clientX: x, clientY: y, button: 0 }));
    };
    const stroke = async () => {
      fire('pointerdown', 40, 40);
      fire('pointermove', 160, 90);
      fire('pointerup', 160, 90);
      await nextTick();
    };
    await stroke();
    const use = w.findAll('button').find((b) => b.text() === 'Use signature')!;
    expect(use.attributes('disabled')).toBeUndefined();
    const undo = w.findAll('button').find((b) => b.text() === 'Undo last stroke')!;
    await undo.trigger('click');
    expect(use.attributes('disabled')).toBeDefined();
    // Draw again, then emit.
    await stroke();
    await use.trigger('click');
    const done = w.emitted('done')?.[0]?.[0] as Record<string, unknown>;
    expect(done.visual).toBe(true);
    expect(done.kind).toBe('draw');
    expect(done.rotation).toBe(0);
    expect(done.width).toBe(2.5);
    expect((done.points as unknown[]).length).toBeGreaterThanOrEqual(2);
    expect(Array.isArray(done.breaks)).toBe(true);
    w.unmount();
  });
  it('switches to typed and picture controls and keeps initials for the session', async () => {
    const w = mount(SignaturePad, { attachTo: document.body });
    const tab = (name: string) => w.findAll('[role=radio]').find((b) => b.text() === name)!;
    await tab('Type').trigger('click');
    expect(w.find('input[aria-label="Signature text"]').exists()).toBe(true);
    expect(w.find('select[aria-label="Letter style"]').exists()).toBe(true);
    expect(w.text()).toContain('Bold');
    await tab('Picture').trigger('click');
    expect(w.find('input[aria-label="Choose a signature picture"]').exists()).toBe(true);
    expect(w.text()).toContain('Remove paper');
    expect(w.text()).toContain('Crop to the ink');
    w.unmount();
  });
  it('fills typed letters instead of leaving stripes between the rows', async () => {
    // A canvas on which the name came out as one solid block of ink.
    const context = {
      measureText: () => ({
        width: 2040,
        actualBoundingBoxLeft: 52,
        actualBoundingBoxRight: 2060,
        actualBoundingBoxAscent: 124,
        actualBoundingBoxDescent: 46,
      }),
      fillText: vi.fn(),
      getImageData: (_x: number, _y: number, w: number, h: number) => {
        const [, x, y] = context.fillText.mock.calls[0]!;
        expect(x).toBeGreaterThanOrEqual(52);
        expect(y).toBeGreaterThanOrEqual(124);
        expect(w).toBeGreaterThanOrEqual(x + 2060);
        expect(h).toBeGreaterThanOrEqual(y + 46);
        const data = new Uint8ClampedArray(w * h * 4);
        for (let y = 10; y < 110; y++) for (let x = 40; x < 440; x++) data[(y * w + x) * 4 + 3] = 255;
        return { data };
      },
      createImageData: (w: number, h: number) => ({ data: new Uint8ClampedArray(w * h * 4) }),
      putImageData: () => {},
    };
    const canvas = vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(context as never);
    const picture = vi.spyOn(HTMLCanvasElement.prototype, 'toDataURL').mockReturnValue('data:image/png;base64,');
    const w = mount(SignaturePad, { attachTo: document.body });
    await w
      .findAll('[role=radio]')
      .find((b) => b.text() === 'Type')!
      .trigger('click');
    await w.get('input[aria-label="Signature text"]').setValue('W'.repeat(60));
    await w
      .findAll('button')
      .find((b) => b.text() === 'Use signature')!
      .trigger('click');
    const done = w.emitted('done')![0]![0] as { points: { x: number; y: number }[]; width: number };
    const rows = [...new Set(done.points.map((p) => p.y))].sort((a, b) => a - b);
    const apart = Math.max(...rows.slice(1).map((y, i) => y - rows[i]!));
    expect(apart).toBeLessThan(done.width);
    // The block keeps its size: what the pen adds beyond the runs brings it to 4 by 1.
    const xs = done.points.map((p) => p.x);
    const across = Math.max(...xs) - Math.min(...xs) + done.width,
      down = rows[rows.length - 1]! - rows[0]! + done.width;
    expect(across / down).toBeGreaterThan(3.9);
    expect(across / down).toBeLessThan(4.1);
    w.unmount();
    canvas.mockRestore();
    picture.mockRestore();
  });
});

describe('SignaturePad strokes', () => {
  it('keeps each lifted pen stroke separate in the preview and the mark', async () => {
    clearSessionMarks();
    const w = mount(SignaturePad, { attachTo: document.body }),
      svg = w.get('svg.sheet'),
      el = svg.element as SVGElement;
    el.getBoundingClientRect = () =>
      ({ left: 0, top: 0, width: 560, height: 200, right: 560, bottom: 200, x: 0, y: 0, toJSON: () => ({}) }) as DOMRect;
    const fire = (type: string, x: number, y: number) => {
      const E = typeof PointerEvent === 'function' ? PointerEvent : MouseEvent;
      el.dispatchEvent(new E(type, { bubbles: true, clientX: x, clientY: y, button: 0 }));
    };
    const stroke = async (x1: number, y1: number, x2: number, y2: number) => {
      fire('pointerdown', x1, y1);
      fire('pointermove', x2, y2);
      fire('pointerup', x2, y2);
      await nextTick();
    };
    await stroke(40, 40, 160, 40);
    await stroke(40, 100, 160, 100);
    expect(el.querySelector('path')?.getAttribute('d')).toBe('M40.0 40.0L160.0 40.0M40.0 100.0L160.0 100.0');
    await w
      .findAll('button')
      .find((b) => b.text() === 'Use signature')!
      .trigger('click');
    const done = w.emitted('done')?.[0]?.[0] as { points: { x: number; y: number }[]; breaks: number[] };
    expect(done.breaks).toEqual([2]);
    expect(done.points).toEqual([
      { x: 40, y: 40 },
      { x: 160, y: 40 },
      { x: 40, y: 100 },
      { x: 160, y: 100 },
    ]);
    w.unmount();
  });
});

describe('SignaturePad with pauses between moves and strokes', () => {
  it('shows and emits every stroke when the person pauses before lifting the pen', async () => {
    clearSessionMarks();
    const w = mount(SignaturePad, { attachTo: document.body }),
      svg = w.get('svg.sheet'),
      el = svg.element as SVGElement;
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
    expect(el.querySelector('path')?.getAttribute('d')).toBe('M40.0 40.0L80.0 50.0L160.0 40.0');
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
    const done = w.emitted('done')?.[0]?.[0] as { points: { x: number; y: number }[]; breaks: number[] };
    expect(done.breaks).toEqual([3]);
    expect(done.points).toEqual([
      { x: 40, y: 40 },
      { x: 80, y: 50 },
      { x: 160, y: 40 },
      { x: 40, y: 100 },
      { x: 90, y: 110 },
      { x: 160, y: 100 },
    ]);
    w.unmount();
  });
});
