<script setup lang="ts">
/** Edit one picture: every change is a setting over the untouched original, previewed live. */
import { computed, onUnmounted, reactive, ref, shallowRef, toRaw, useTemplateRef, watch } from 'vue';
import type { ImageFormat } from '@/bindings/ImageFormat';
import type { Operation } from '@/bindings/Operation';
import type { ImageInfo } from '@/bindings/ImageInfo';
import type { Area } from '@/bindings/Area';
import type { Point } from '@/bindings/Point';
import type { ResizeMode } from '@/bindings/ResizeMode';
import type { ScanLook } from '@/bindings/ScanLook';
import type { ShapeKind } from '@/bindings/ShapeKind';
import AnchorPicker from '@/components/AnchorPicker.vue';
import AppIcon from '@/components/AppIcon.vue';
import AreaBox from '@/components/AreaBox.vue';
import CopyResult from '@/components/CopyResult.vue';
import CurveEditor from '@/components/CurveEditor.vue';
import CornerBox from '@/components/CornerBox.vue';
import ColourField from '@/components/ColourField.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import NumberInput from '@/components/NumberInput.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import SizeLimit from '@/components/SizeLimit.vue';
import SliderField from '@/components/SliderField.vue';
import StudioCompare from '@/components/StudioCompare.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import ZoomStage from '@/components/ZoomStage.vue';
import { call, draw } from '@/lib/bridge';
import { useCandidate } from '@/lib/candidate';
import { bytes, change, explain, note } from '@/lib/format';
import type { IconName } from '@/lib/icons';
import { hint, useShortcuts, useVisible } from '@/lib/shortcuts';
import { handoff, identify, imageEdits, notify, report, saveSettings, settings, show, type Tab } from '@/lib/store';
import * as studio from '@/lib/studio';
import type { Panel, SizeUnit, Studio } from '@/lib/studio';
const props = defineProps<{ tab: Extract<Tab, { kind: 'document' }> }>();
const info = props.tab.session.info as ImageInfo & { type: 'image' },
  session = props.tab.session.session;
const panels: { id: Panel; label: string; icon: IconName }[] = [
  { id: 'adjust', label: 'Adjust', icon: 'sliders' },
  { id: 'crop', label: 'Crop', icon: 'crop' },
  { id: 'rotate', label: 'Rotate', icon: 'rotate' },
  { id: 'resize', label: 'Resize', icon: 'resize' },
  { id: 'cutout', label: 'Background', icon: 'cutout' },
  { id: 'mark', label: 'Annotate', icon: 'stamp' },
  { id: 'export', label: 'Export', icon: 'convert' },
  { id: 'page', label: 'Scan', icon: 'scan' },
];
const panel = ref<Panel>(panels.find((p) => p.id === props.tab.mode)?.id ?? 'resize');
watch(
  () => props.tab.mode,
  (mode) => {
    const next = panels.find((p) => p.id === mode);
    if (next && panel.value !== next.id) panel.value = next.id;
  },
);
watch(panel, (id) => {
  if (props.tab.mode !== id) props.tab.mode = id;
});
const s = reactive<Studio>(studio.fresh(info.format, info.alpha));
if (info.format === 'svg') s.format = 'png';

// History: whole settings, one entry per pause in editing.
const plain = () => JSON.parse(JSON.stringify(toRaw(s))) as Studio;
const past = ref<string[]>([]),
  future = ref<string[]>([]);
let last = JSON.stringify(plain()),
  settle = 0,
  quiet = false;
const first = last;
let savedCopy: { settings: string; handle: string } | undefined;
imageEdits.set(props.tab.id, {
  saved: () =>
    savedCopy && savedCopy.settings === JSON.stringify(plain()) && ready.value && output.value?.handle === savedCopy.handle
      ? savedCopy.handle
      : undefined,
  changed: () => JSON.stringify(plain()) !== first,
  showExport: () => {
    comparing.value = false;
    panel.value = 'export';
  },
});
function commit() {
  clearTimeout(settle);
  const now = JSON.stringify(plain());
  if (now === last) return;
  past.value.push(last);
  if (past.value.length > 100) past.value.shift();
  future.value = [];
  last = now;
}
function restore(text: string) {
  quiet = true;
  Object.assign(s, JSON.parse(text) as Studio);
  last = text;
  picked.value = -1;
}
function undo() {
  commit();
  const p = past.value.pop();
  if (p) {
    future.value.push(last);
    restore(p);
  }
}
function redo() {
  const f = future.value.pop();
  if (f) {
    past.value.push(last);
    restore(f);
  }
}
function reset() {
  commit();
  if (last !== first) {
    past.value.push(last);
    restore(first);
  }
}

/** Pages of one file can differ in size. */
const whole = computed(() => info.pageSizes[s.page] ?? [info.width, info.height]);
const dims = computed(() => {
  const [w, h] = whole.value as [number, number],
    r = studio.turned(w, h, s),
    g = studio.flat(w, h, s),
    c = studio.cropped(w, h, s),
    o = studio.output(w, h, s);
  return { r, g, c, o };
});
const steps = computed(() => studio.operations(s));
/** Corners are being placed, so the whole photo is shown. */
const placing = ref(!s.sheet),
  aiming = computed(() => panel.value === 'page' && !!s.sheet && placing.value);
/** The finished file is shown beside the picture before it was packed. */
const comparing = ref(false);
const visible = useVisible(),
  picked = ref(-1),
  marking = ref<'hide' | 'shape' | 'text' | 'picture'>('hide');
const { output, error, working, saving, touch, save, ready } = useCandidate(
  () => ({ file: props.tab.file, steps: plainSteps(), pattern: studio.pattern(s), extras: studio.extras(s) }),
  600,
);
const plainSteps = () => JSON.parse(JSON.stringify(steps.value)) as typeof steps.value;

// Live preview: one request at a time, always finishing with the newest settings.
const canvas = useTemplateRef<HTMLCanvasElement>('canvas'),
  stage = useTemplateRef<InstanceType<typeof ZoomStage>>('stage');
const zoom = ref(1),
  shown = shallowRef<[number, number]>([info.width, info.height]);
const wantedSteps = () => {
  // The brush works on the untouched picture, where its strokes stay in place.
  if (panel.value === 'cutout') return studio.base(s);
  return [
    ...studio.geometry(s),
    ...(aiming.value ? [] : studio.sheet(s)),
    ...(panel.value === 'crop' || panel.value === 'page' ? [] : studio.crop(s)),
    // Cleaning is judged on the page alone; the table around it would only distract.
    ...(aiming.value ? [] : studio.adjusted(s)),
    ...(panel.value === 'crop' || panel.value === 'page' ? [] : studio.marks(s)),
    ...(panel.value === 'resize' || panel.value === 'export' ? studio.resizing(s) : []),
  ];
};
const wantedSize = (): [number, number] => {
  const d = dims.value;
  if (panel.value === 'cutout') return whole.value as [number, number];
  if (aiming.value) return d.r;
  if (panel.value === 'crop' || panel.value === 'page') return d.g;
  return panel.value === 'resize' || panel.value === 'export' ? d.o : d.c;
};
const detail = computed(() => {
  const need = Math.max(...shown.value) * zoom.value * Math.min(2, devicePixelRatio);
  return [1024, 1600, 2560, 4096].find((n) => n >= need) ?? 4096;
});
let drawing = false,
  again = false,
  alive = true,
  previewFault = ref('');
async function preview() {
  if (drawing) {
    again = true;
    return;
  }
  drawing = true;
  do {
    again = false;
    const size = wantedSize();
    try {
      const p = await draw('preview', {
          session,
          steps: JSON.parse(JSON.stringify(wantedSteps())),
          max: detail.value,
          extras: studio.extras(s).map((f) => f.handle),
        }),
        c = canvas.value;
      if (c && alive) {
        c.width = p.width;
        c.height = p.height;
        c.getContext('2d')?.putImageData(new ImageData(p.data, p.width, p.height), 0, 0);
        shown.value = size;
        previewFault.value = '';
      }
    } catch (e) {
      previewFault.value = explain((e as { info?: Parameters<typeof explain>[0] }).info ?? { code: 'workerCrashed' }).title;
    }
  } while (again && alive);
  drawing = false;
}
let soon = 0;
const later = () => {
  clearTimeout(soon);
  soon = window.setTimeout(() => void preview(), 110);
};
watch(
  s,
  () => {
    if (quiet) quiet = false;
    else {
      clearTimeout(settle);
      settle = window.setTimeout(commit, 450);
    }
    props.tab.session.dirty = JSON.stringify(plain()) !== first;
    later();
    touch();
  },
  { deep: true },
);
watch([panel, detail, visible, aiming], () => {
  if (visible.value) later();
});
watch(panel, () => {
  picked.value = -1;
  comparing.value = false;
});
void preview();
touch();
onUnmounted(() => {
  imageEdits.delete(props.tab.id);
  alive = false;
  clearTimeout(soon);
  clearTimeout(settle);
});

// Resize
const unit = ref<SizeUnit>('px'),
  ppi = computed(() => s.ppi ?? info.ppi ?? 300);
const field = (axis: 'w' | 'h') =>
  computed<number | null>({
    get: () => {
      const i = axis === 'w' ? 0 : 1,
        px = s.size?.[axis] ?? dims.value.c[i]!;
      return Math.round(studio.fromPx(px, unit.value, ppi.value, dims.value.c[i]!) * 100) / 100;
    },
    set: (v) => {
      if (!v || v <= 0) return;
      const [cw, ch] = dims.value.c,
        whole = axis === 'w' ? cw : ch,
        px = Math.min(65000, studio.toPx(v, unit.value, ppi.value, whole)),
        old = s.size ?? { w: cw, h: ch };
      s.size = s.locked
        ? axis === 'w'
          ? { w: px, h: Math.max(1, Math.round((px * ch) / cw)) }
          : { w: Math.max(1, Math.round((px * cw) / ch)), h: px }
        : { ...old, [axis]: px };
      if (unit.value !== 'px' && unit.value !== '%') s.ppi ??= ppi.value;
    },
  });
const width = field('w'),
  height = field('h');
function lock() {
  s.locked = !s.locked;
  if (s.locked && s.size) {
    const [cw, ch] = dims.value.c;
    s.mode = 'fit';
    s.size = { w: s.size.w, h: Math.max(1, Math.round((s.size.w * ch) / cw)) };
  } else if (!s.locked && s.mode === 'fit') s.mode = 'cover';
}
const presets: { name: string; w: number; h: number; ppi?: number; limit?: number }[] = [
  { name: 'ID photo upload, 600 × 600 px JPG under 200 KB', w: 600, h: 600, limit: 199_999 },
  { name: 'ID photo, 600 × 600 px', w: 600, h: 600 },
  { name: 'Passport, 35 × 45 mm at 300 PPI', w: 413, h: 531, ppi: 300 },
  { name: 'Passport, 2 × 2 in at 300 PPI', w: 600, h: 600, ppi: 300 },
  { name: 'Full HD, 1920 × 1080', w: 1920, h: 1080 },
  { name: 'Square post, 1080 × 1080', w: 1080, h: 1080 },
  { name: 'Tall post, 1080 × 1350', w: 1080, h: 1350 },
];
function preset(e: Event) {
  const el = e.target as HTMLSelectElement,
    p = presets[Number(el.value)];
  el.value = '';
  if (!p) return;
  Object.assign(s, { locked: false, size: { w: p.w, h: p.h }, mode: 'cover', ppi: p.ppi ?? s.ppi });
  if (p.limit) demand({ format: 'jpeg', maxBytes: p.limit, policy: 'remove-personal', background: '#ffffff' });
  unit.value = 'px';
}
/** What the place that takes the picture asks for besides its size. */
function demand(x: Pick<(typeof settings.sizes)[number], 'format' | 'maxBytes' | 'policy' | 'background' | 'lossless'>) {
  if (!x.format) return;
  const lossless = x.format === 'webp' && !!x.lossless;
  Object.assign(s, {
    format: x.format,
    lossless,
    limit: lossless ? null : (x.maxBytes ?? null),
    background: x.background ?? s.background,
    policy: x.policy ?? s.policy,
  });
}
function setFormat(format: ImageFormat) {
  if (s.format === format) return;
  s.format = format;
  s.lossless = false;
  s.limit = null;
}
function setLossless(on: boolean) {
  s.lossless = on;
  if (on) s.limit = null;
}
const fits: { value: ResizeMode; label: string; text: string }[] = [
  { value: 'cover', label: 'Fill and crop', text: 'Trims what doesn’t fit' },
  { value: 'pad', label: 'Add borders', text: 'Keeps the whole picture' },
  { value: 'fit', label: 'Fit inside', text: 'One side may be smaller' },
  { value: 'stretch', label: 'Stretch', text: 'Changes the proportions' },
];
const mismatch = computed(() => {
  if (!s.size) return false;
  const [a, b] = dims.value.c;
  return Math.abs(s.size.w / s.size.h / (a / b) - 1) > 0.005;
});
const larger = computed(() => dims.value.o[0] > dims.value.c[0] || dims.value.o[1] > dims.value.c[1]);

// Crop
const ratios: [string, string, number][] = [
  ['free', 'Free', 0],
  ['original', 'Original', -1],
  ['1', '1:1', 1],
  ['0.8', '4:5', 0.8],
  ['1.5', '3:2', 1.5],
  ['1.7778', '16:9', 16 / 9],
  ['0.7778', '35:45 mm', 35 / 45],
];
const ratio = ref('free'),
  held = computed(() => {
    const r = ratios.find((x) => x[0] === ratio.value)?.[2] ?? 0;
    return r < 0 ? dims.value.g[0] / dims.value.g[1] : r;
  });
const box = computed<Area>(() => s.crop ?? { x: 0, y: 0, w: dims.value.g[0], h: dims.value.g[1] });
const setCrop = (a: Area) => {
  const [W, H] = dims.value.g,
    c = studio.clamp(a, W, H);
  s.crop = c.w === W && c.h === H ? null : c;
};
watch(ratio, () => {
  const k = held.value;
  if (!k) return;
  const [W, H] = dims.value.g,
    w = Math.min(W, H * k);
  setCrop({ x: (W - w) / 2, y: (H - w / k) / 2, w, h: w / k });
});
function side(axis: 'w' | 'h', v: number | null) {
  if (!v || v < 1) return;
  const a = { ...box.value, [axis]: v };
  if (held.value) {
    if (axis === 'w') a.h = v / held.value;
    else a.w = v * held.value;
  }
  // Too large for the picture: shrink both sides together so the shape stays.
  const [W, H] = dims.value.g,
    k = held.value ? Math.min(1, W / a.w, H / a.h) : 1;
  setCrop({ ...a, w: a.w * k, h: a.h * k });
}

// Saved sizes
const naming = ref<string | null>(null),
  everything = ref(true);
async function keepSize() {
  const name = naming.value?.trim(),
    [w, h] = s.size ? [s.size.w, s.size.h] : dims.value.o;
  if (!name) return;
  await saveSettings({
    sizes: [
      ...settings.sizes.filter((x) => x.name !== name),
      {
        name,
        width: w,
        height: h,
        ppi: s.ppi ?? undefined,
        mode: s.mode,
        anchor: s.anchor,
        background: s.background,
        ...(everything.value
          ? {
              format: s.format,
              lossless: s.lossless || undefined,
              maxBytes: s.lossless ? undefined : (s.limit ?? undefined),
              policy: s.policy,
            }
          : {}),
      },
    ],
  });
  naming.value = null;
}
const forgetSize = (name: string) => saveSettings({ sizes: settings.sizes.filter((x) => x.name !== name) });
function useSize(x: (typeof settings.sizes)[number]) {
  Object.assign(s, {
    locked: false,
    size: { w: x.width, h: x.height },
    mode: x.mode,
    anchor: x.anchor,
    ppi: x.ppi ?? s.ppi,
    background: x.background ?? s.background,
  });
  demand(x);
  unit.value = 'px';
}
const asks = (x: (typeof settings.sizes)[number]) =>
  [
    `${x.width} × ${x.height}`,
    formats.find(([f]) => f === x.format)?.[1],
    x.lossless && 'Lossless',
    x.maxBytes && `up to ${bytes(x.maxBytes)}`,
  ]
    .filter(Boolean)
    .join(', ');
/** Where a head belongs, as fractions of the height: highest crown, lowest crown, highest chin, lowest chin. */
const heads = { none: null, passport: [0.04, 0.13, 0.75, 0.93], square: [0.08, 0.22, 0.66, 0.84] } as const;
const head = ref<keyof typeof heads>('none');

// Page
const page = computed({
  get: () => s.page,
  set: (n: number) =>
    placed(() => {
      s.page = n;
      s.size = null;
      if (s.cutout) s.cutout.strokes = [];
    }),
});

// Background
const fills: [studio.Cutout['fill'], string][] = [
  ['clear', 'None'],
  ['colour', 'Colour'],
  ['gradient', 'Gradient'],
  ['blur', 'Blur'],
  ['picture', 'Picture'],
];
const brush = reactive({ keep: false, width: 0.06 });
async function choosePicture() {
  const f = (await call('pickFiles', { many: false, kinds: ['image'] }))[0];
  if (!f) return null;
  const o = await identify(f);
  if (o.error) {
    const x = explain(o.error);
    notify(x.title, x.next, 'error');
    return null;
  }
  return o;
}
async function chooseBackdrop() {
  const f = await choosePicture().catch(report);
  if (f && s.cutout) Object.assign(s.cutout, { fill: 'picture', picture: f });
}
async function chooseLogo() {
  const f = await choosePicture().catch(report);
  if (f) s.logo = { ...(s.logo ?? { x: 0.85, y: 0.88, width: 0.2, opacity: 1, angle: 0, tile: false }), file: f };
}
function stroke(e: PointerEvent) {
  if (!s.cutout || e.button !== 0) return;
  const el = e.currentTarget as HTMLElement,
    r = el.getBoundingClientRect(),
    at = (m: PointerEvent): Point => ({ x: (m.clientX - r.left) / r.width, y: (m.clientY - r.top) / r.height });
  trace.value = [at(e)];
  el.setPointerCapture(e.pointerId);
  const move = (m: PointerEvent) => {
    trace.value = [...trace.value, at(m)];
  };
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
    s.cutout?.strokes.push({ ...brush, points: trace.value });
    trace.value = [];
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}

// Colour picker and pixel grid
const picking = ref(false),
  /** The colour that is picked next is the one of the wall. */
  aimWall = ref(false),
  seen = ref<{ x: number; y: number; hex: string } | null>(null);
watch(picking, (on) => {
  if (!on) aimWall.value = false;
});
function pickWall() {
  aimWall.value = true;
  picking.value = true;
}
function look(e: PointerEvent) {
  const c = canvas.value;
  if (!c) return;
  const r = c.getBoundingClientRect(),
    fx = (e.clientX - r.left) / r.width,
    fy = (e.clientY - r.top) / r.height;
  if (fx < 0 || fy < 0 || fx >= 1 || fy >= 1) return;
  const d = c.getContext('2d')?.getImageData(Math.floor(fx * c.width), Math.floor(fy * c.height), 1, 1).data;
  if (d)
    seen.value = {
      x: Math.floor(fx * shown.value[0]),
      y: Math.floor(fy * shown.value[1]),
      hex: d[3] ? `#${[d[0]!, d[1]!, d[2]!].map((v) => v.toString(16).padStart(2, '0')).join('')}` : 'transparent',
    };
}
/** The chosen colour goes where colours are set now, and to the clipboard. */
function take() {
  const c = seen.value?.hex;
  if (!c?.startsWith('#')) return;
  picking.value = false;
  if (panel.value === 'mark' && label.value) label.value.colour = c;
  else if (panel.value === 'mark') restyle({ colour: c });
  else if (panel.value === 'cutout' && s.cutout?.wall && aimWall.value) {
    s.cutout.wall.colour = c;
    aimWall.value = false;
  } else if (panel.value === 'cutout' && s.cutout) Object.assign(s.cutout, { fill: 'colour', colour: c });
  else s.background = c;
  void navigator.clipboard?.writeText(c).catch(() => null);
  notify(`Colour ${c}`, 'It is now the colour of this panel, and was copied.');
}

// Tone curves
const tones = {
  curve: ['All', 'var(--ink)'],
  curveRed: ['Red', '#d92d20'],
  curveGreen: ['Green', '#1a8f4b'],
  curveBlue: ['Blue', '#2f6fde'],
} as const;
const tone = ref<keyof typeof tones>('curve');

// Rotate: earlier crops and marks would point at the wrong place, so they follow or reset.
function placed(change: () => void, sheet: Point[] | null = null) {
  const had =
    (!!s.crop && !s.straighten) || (!!s.sheet && !sheet) || s.hide.areas.length > 0 || s.labels.length > 0 || s.shapes.length > 0;
  change();
  s.sheet = sheet;
  s.crop = sheet ? null : studio.inscribed(whole.value[0]!, whole.value[1]!, s);
  if (had) {
    s.hide.areas = [];
    s.labels = [];
    s.shapes = [];
    notify('Crop and marks were cleared', 'Their positions no longer matched. Undo brings them back.');
  }
  if (s.size && s.locked) {
    const [cw, ch] = dims.value.c;
    s.size.h = Math.max(1, Math.round((s.size.w * ch) / cw));
  }
}
/** Turns and mirrors act on what is shown, whatever was done before. */
function quarter(right: boolean) {
  const by = right !== (s.flipH !== s.flipV) ? 90 : 270;
  placed(
    () => {
      s.turn = (s.turn + by) % 360;
    },
    s.sheet && studio.moved[right ? 'right' : 'left'](s.sheet),
  );
}
function mirror(axis: 'h' | 'v') {
  placed(
    () => {
      if (axis === 'h') s.flipH = !s.flipH;
      else s.flipV = !s.flipV;
    },
    s.sheet && studio.moved[axis](s.sheet),
  );
}
const straighten = computed({
  get: () => s.straighten,
  set: (v: number) =>
    placed(() => {
      s.straighten = v;
    }),
});

// Scan
const finding = ref(false),
  unsure = ref(false);
async function findPage() {
  finding.value = true;
  unsure.value = false;
  try {
    // Corners are found on the untouched picture, then follow the turning done so far.
    const q = await call('findPage', { session });
    unsure.value = !q;
    let c = q ?? [
      { x: 0.1, y: 0.1 },
      { x: 0.9, y: 0.1 },
      { x: 0.9, y: 0.9 },
      { x: 0.1, y: 0.9 },
    ];
    for (let n = s.turn; n; n -= 90) c = studio.moved.right(c);
    if (s.flipH) c = studio.moved.h(c);
    if (s.flipV) c = studio.moved.v(c);
    placed(() => {
      s.straighten = 0;
    }, c);
    placing.value = true;
  } catch (e) {
    report(e);
  } finally {
    finding.value = false;
  }
}
/** Moving a corner changes the straightened size, so a crop made earlier no longer fits. */
const corner = (q: Point[]) => {
  s.sheet = q;
  s.crop = null;
};
const looks: { value: ScanLook; label: string }[] = [
  { value: 'keep', label: 'Off' },
  { value: 'colour', label: 'Colour' },
  { value: 'grey', label: 'Grey' },
  { value: 'black-white', label: 'B&W' },
];

// Marks
const shapeKinds: { value: ShapeKind; label: string; icon: IconName }[] = [
  { value: 'arrow', label: 'Arrow', icon: 'arrow' },
  { value: 'line', label: 'Line', icon: 'line' },
  { value: 'rectangle', label: 'Box', icon: 'rect' },
  { value: 'ellipse', label: 'Circle', icon: 'ellipse' },
  { value: 'polyline', label: 'Pen', icon: 'ink' },
];
const pencil = reactive({ kind: 'arrow' as ShapeKind, colour: '#d92d20', width: 0.008, opacity: 1, filled: false }),
  trace = ref<Point[]>([]);
const shape = computed(() => (marking.value === 'shape' ? s.shapes[picked.value] : undefined));
/** Settings belong to the chosen shape, or to the next one when none is chosen. */
const restyle = (v: Partial<Pick<studio.Shape, 'colour' | 'width' | 'opacity'>>) => {
  Object.assign(pencil, v);
  if (!shape.value) return;
  Object.assign(shape.value, v);
  if (shape.value.fill) shape.value.fill = shape.value.colour;
};
const ink = computed(() => shape.value ?? pencil);
const filled = computed({
  get: () => (shape.value ? !!shape.value.fill : pencil.filled),
  set: (v: boolean) => {
    pencil.filled = v;
    if (shape.value) shape.value.fill = v ? shape.value.colour : null;
  },
});
const canFill = computed(() => ['rectangle', 'ellipse'].includes((shape.value ?? pencil).kind));
const shapeBox = (p: studio.Shape): Area => {
  const [W, H] = shown.value,
    xs = p.points.map((q) => q.x * W),
    ys = p.points.map((q) => q.y * H),
    m = (p.width * Math.min(W, H)) / 2,
    x = Math.min(...xs) - m,
    y = Math.min(...ys) - m;
  return { x, y, w: Math.max(...xs) + m - x, h: Math.max(...ys) + m - y };
};
function moveShape(p: studio.Shape, a: Area) {
  const o = shapeBox(p),
    [W, H] = shown.value;
  p.points = p.points.map((q) => ({ x: q.x + (a.x - o.x) / W, y: q.y + (a.y - o.y) / H }));
}
const tracePath = computed(() =>
  trace.value.map((p, i) => `${i ? 'L' : 'M'}${p.x * shown.value[0] * zoom.value} ${p.y * shown.value[1] * zoom.value}`).join(''),
);
function sketch(e: PointerEvent) {
  const el = e.currentTarget as HTMLElement,
    r = el.getBoundingClientRect(),
    at = (m: PointerEvent): Point => ({
      x: Math.min(1, Math.max(0, (m.clientX - r.left) / r.width)),
      y: Math.min(1, Math.max(0, (m.clientY - r.top) / r.height)),
    });
  trace.value = [at(e)];
  el.setPointerCapture(e.pointerId);
  const move = (m: PointerEvent) => {
    trace.value = pencil.kind === 'polyline' ? [...trace.value, at(m)] : [trace.value[0]!, at(m)];
  };
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
    const p = trace.value,
      [a, b] = [p[0]!, p.at(-1)!];
    trace.value = [];
    picked.value = -1;
    if (p.length < 2 || (pencil.kind !== 'polyline' && Math.hypot((a.x - b.x) * r.width, (a.y - b.y) * r.height) < 5)) return;
    addShape(p);
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}
function addShape(points: Point[]) {
  const { kind, colour, width, opacity } = pencil;
  s.shapes.push({ kind, points, colour, width, opacity, fill: pencil.filled && canFill.value ? colour : null });
  picked.value = s.shapes.length - 1;
}
/** The same shape without a pointer: placed in the middle, then moved with the arrow keys. */
const placeShape = () => {
  picked.value = -1;
  addShape([
    { x: 0.35, y: 0.6 },
    { x: 0.65, y: 0.4 },
  ]);
};
function mark(e: PointerEvent) {
  if (marking.value === 'shape' && e.button === 0 && e.target === e.currentTarget) sketch(e);
  if (marking.value !== 'hide' || e.button !== 0 || e.target !== e.currentTarget) return;
  const el = e.currentTarget as HTMLElement,
    r = el.getBoundingClientRect(),
    at = (m: PointerEvent) => [(m.clientX - r.left) / zoom.value, (m.clientY - r.top) / zoom.value] as const,
    [x0, y0] = at(e),
    [W, H] = shown.value;
  const draft = ref<Area | null>(null);
  el.setPointerCapture(e.pointerId);
  const move = (m: PointerEvent) => {
    const [x, y] = at(m),
      l = Math.max(0, Math.min(x, x0)),
      t = Math.max(0, Math.min(y, y0));
    draft.value = { x: l, y: t, w: Math.min(W, Math.max(x, x0)) - l, h: Math.min(H, Math.max(y, y0)) - t };
    ghost.value = draft.value;
  };
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    ghost.value = null;
    const d = draft.value;
    if (d && d.w > 3 && d.h > 3) {
      s.hide.areas.push(studio.clamp(d, W, H));
      picked.value = s.hide.areas.length - 1;
    } else picked.value = -1;
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
}
const ghost = ref<Area | null>(null);
function addArea() {
  const [w, h] = dims.value.c;
  s.hide.areas.push(studio.clamp({ x: w * 0.35, y: h * 0.4, w: w * 0.3, h: h * 0.2 }, w, h));
  picked.value = s.hide.areas.length - 1;
}
function addText(tile = false) {
  s.labels.push({
    text: tile ? 'Draft' : 'Your text',
    x: 0.5,
    y: tile ? 0.5 : 0.85,
    size: tile ? 0.07 : 0.09,
    colour: '#ffffff',
    opacity: tile ? 0.35 : 1,
    angle: tile ? 30 : 0,
    tile,
    bold: !tile,
  });
  picked.value = s.labels.length - 1;
}
// Text is stored as fractions of the picture, centred on its point, so it fits any size in a batch.
const pen = document.createElement('canvas').getContext('2d');
const labelBox = (l: studio.Label): Area => {
  const [W, H] = shown.value,
    px = l.size * H,
    lines = l.text.split('\n');
  if (pen) pen.font = `${l.bold ? 700 : 400} 100px "Liberation Sans", Arial, sans-serif`;
  const w = Math.max(px, ...lines.map((t) => ((pen?.measureText(t).width ?? t.length * 56) * px) / 100)),
    h = lines.length * px * 1.2;
  return { x: l.x * W - w / 2, y: l.y * H - h / 2, w, h };
};
const moveLabel = (l: studio.Label, a: Area) => {
  l.x = (a.x + a.w / 2) / shown.value[0];
  l.y = (a.y + a.h / 2) / shown.value[1];
};
const logoBox = computed<Area>(() => {
  const l = s.logo,
    [W, H] = shown.value,
    i = l?.file.info;
  if (!l) return { x: 0, y: 0, w: 1, h: 1 };
  const w = l.width * W,
    h = i?.type === 'image' ? (w * i.height) / i.width : w;
  return { x: l.x * W - w / 2, y: l.y * H - h / 2, w, h };
});
const moveLogo = (a: Area) => {
  if (s.logo) Object.assign(s.logo, { x: (a.x + a.w / 2) / shown.value[0], y: (a.y + a.h / 2) / shown.value[1] });
};
/** The area the face guides belong to, in hundredths of what is shown. */
const headBox = computed(() => {
  const [W, H] = shown.value;
  if (panel.value !== 'crop') return { x: 0, y: 0, w: 100, h: 100 };
  const b = box.value;
  return { x: (b.x / W) * 100, y: (b.y / H) * 100, w: (b.w / W) * 100, h: (b.h / H) * 100 };
});
const label = computed(() => (marking.value === 'text' ? s.labels[picked.value] : undefined));
function removeMark() {
  if (panel.value !== 'mark' || picked.value < 0) return;
  (marking.value === 'hide' ? s.hide.areas : marking.value === 'shape' ? s.shapes : s.labels).splice(picked.value, 1);
  picked.value = -1;
}

// Format
const formats: [ImageFormat, string][] = [
  ['jpeg', 'JPG'],
  ['png', 'PNG'],
  ['webp', 'WebP'],
  ['avif', 'AVIF'],
  ['tiff', 'TIFF'],
  ['bmp', 'BMP'],
  ['gif', 'GIF'],
  ['ico', 'ICO'],
];
const lossy = computed(() => ['jpeg', 'webp', 'avif'].includes(s.format)),
  limitable = computed(() => ['jpeg', 'webp', 'avif'].includes(s.format));
const opaque = computed(() => s.format === 'jpeg' || s.format === 'bmp');

async function keep() {
  if (!ready.value) return;
  commit();
  const savingState = last;
  const result = await save();
  if (result && JSON.stringify(plain()) === savingState) {
    savedCopy = { settings: savingState, handle: result.handle };
    props.tab.session.dirty = false;
  }
}
const reviewBatch = ref(false);
function many() {
  if (s.hide.areas.length) reviewBatch.value = true;
  else openBatch();
}
function openBatch() {
  reviewBatch.value = false;
  handoff.value = {
    steps: [
      ...studio.geometry(s),
      ...(s.sheet ? [{ op: 'straighten-page' } satisfies Operation] : []),
      ...studio.adjusted(s),
      ...studio.marks({ ...s, hide: { ...s.hide, areas: [] } }),
      ...studio.resizing(s),
      ...plainSteps().filter((o) => ['density', 'metadata', 'encode'].includes(o.op)),
    ],
    pattern: studio.pattern(s).replace('-edited', ''),
    files: [props.tab.file],
    extras: studio.extras(s),
  };
  if (s.sheet) notify('Pages will be found one by one', 'Each picture is straightened to its own sheet.');
  if (s.crop) notify('The crop stays with this picture', 'Review the full pictures in the batch.');
  show('batch');
}
const mm = computed(() => dims.value.o.map((v) => ((v / ppi.value) * 25.4).toFixed(1)));
useShortcuts({
  save: () => void keep().catch(report),
  'save-as': () => void keep().catch(report),
  undo,
  redo,
  delete: removeMark,
  'zoom-in': () => stage.value?.zoomTo(zoom.value * 1.25),
  'zoom-out': () => stage.value?.zoomTo(zoom.value / 1.25),
  'zoom-fit': () => stage.value?.fit(),
});
</script>
<template>
  <div class="studio">
    <h1 class="sr">Image studio · {{ tab.title }}</h1>
    <div class="strip fit-1120" role="toolbar" aria-label="Image tools">
      <div class="seg" role="tablist" aria-label="Tools">
        <button
          v-for="p in panels"
          :key="p.id"
          type="button"
          role="tab"
          :title="p.label"
          :aria-label="p.label"
          :aria-selected="panel === p.id"
          @click="panel = p.id"
        >
          <AppIcon :name="p.icon" :size="18" /><span class="bar-word">{{ p.label }}</span>
        </button>
      </div>
      <span class="grow" />
      <label v-if="info.pageSizes.length > 1" class="row pages"
        >Page
        <select v-model="page" class="select">
          <option v-for="(_, i) in info.pageSizes" :key="i" :value="i">{{ i + 1 }} of {{ info.pageSizes.length }}</option>
        </select></label
      >
      <button
        v-if="!comparing"
        type="button"
        class="icon-btn"
        :aria-pressed="picking"
        title="Pick a colour from the picture"
        aria-label="Pick a colour from the picture"
        @click="picking = !picking"
      >
        <AppIcon name="brush" />
      </button>
      <button type="button" class="icon-btn" :disabled="!past.length" :title="hint('undo')" aria-label="Undo" @click="undo">
        <AppIcon name="undo" />
      </button>
      <button type="button" class="icon-btn" :disabled="!future.length" :title="hint('redo')" aria-label="Redo" @click="redo">
        <AppIcon name="redo" />
      </button>
      <button type="button" class="btn quiet" aria-label="Reset" title="Reset" :disabled="!tab.session.dirty" @click="reset">
        <AppIcon name="history" :size="18" /><span class="bar-word">Reset</span>
      </button>
    </div>
    <StudioCompare
      v-if="comparing"
      :file="tab.file"
      :steps="steps"
      :extras="studio.extras(s)"
      :output="working ? null : output"
      :failed="!working && !!error"
    />
    <ZoomStage
      v-show="!comparing"
      ref="stage"
      v-model:zoom="zoom"
      :width="shown[0]"
      :height="shown[1]"
      :pan="panel !== 'mark' && panel !== 'crop' && panel !== 'page' && !picking && !(panel === 'cutout' && !!s.cutout)"
    >
      <template #default>
        <div class="sheet" :class="{ clipped: panel === 'crop' }">
          <canvas ref="canvas" class="checks" :class="{ exact: zoom >= 4 }" role="img" :aria-label="`${tab.title}, preview`" />
          <AreaBox
            v-if="panel === 'crop'"
            :area="box"
            :zoom="zoom"
            :max-w="shown[0]"
            :max-h="shown[1]"
            :ratio="held"
            label="Crop area"
            shade
            @change="setCrop"
            @done="commit"
          />
          <CornerBox v-if="aiming && s.sheet" :corners="s.sheet" @change="corner" @done="commit" />
          <div v-if="zoom >= 8" class="pixels" aria-hidden="true" :style="{ backgroundSize: `${zoom}px ${zoom}px` }" />
          <div v-if="head !== 'none' && (panel === 'crop' || panel === 'resize')" class="head" aria-hidden="true">
            <i
              v-for="(n, i) in [0, 2]"
              :key="n"
              :style="{
                left: `${headBox.x}%`,
                width: `${headBox.w}%`,
                top: `${headBox.y + heads[head]![n]! * headBox.h}%`,
                height: `${(heads[head]![n + 1]! - heads[head]![n]!) * headBox.h}%`,
              }"
              >{{ i ? 'Chin' : 'Top of the head' }}</i
            >
          </div>
          <div v-if="panel === 'cutout' && s.cutout" class="marks cross" @pointerdown="stroke">
            <svg v-if="trace.length" class="trace round" aria-hidden="true">
              <path
                :d="tracePath + (trace.length === 1 ? 'h0.1' : '')"
                :stroke="brush.keep ? '#1a8f4b' : '#d92d20'"
                stroke-opacity="0.5"
                :stroke-width="brush.width * Math.min(...shown) * zoom"
              />
            </svg>
          </div>
          <div v-if="picking" class="marks cross top" @pointermove="look" @pointerdown.stop="look" @click="take" />
          <div v-if="panel === 'mark'" class="marks" :class="{ cross: marking !== 'text' }" @pointerdown="mark">
            <template v-if="marking === 'hide'"
              ><AreaBox
                v-for="(a, i) in s.hide.areas"
                :key="i"
                :area="a"
                :zoom="zoom"
                :max-w="shown[0]"
                :max-h="shown[1]"
                :fixed="picked !== i"
                :label="`Hidden area ${i + 1}`"
                @pick="picked = i"
                @change="s.hide.areas[i] = studio.clamp($event, shown[0], shown[1])"
                @done="commit" />
              <div
                v-if="ghost"
                class="ghost"
                :style="{
                  left: `${ghost.x * zoom}px`,
                  top: `${ghost.y * zoom}px`,
                  width: `${ghost.w * zoom}px`,
                  height: `${ghost.h * zoom}px`,
                }"
            /></template>
            <template v-else-if="marking === 'shape'"
              ><AreaBox
                v-for="(p, i) in s.shapes"
                :key="i"
                fixed
                :class="{ soft: picked !== i, faint: picked !== i }"
                :area="shapeBox(p)"
                :zoom="zoom"
                :max-w="shown[0]"
                :max-h="shown[1]"
                :label="`Shape ${i + 1}`"
                @pick="picked = i"
                @change="moveShape(p, $event)"
                @done="commit" /><svg v-if="trace.length > 1" class="trace" aria-hidden="true">
                <rect
                  v-if="pencil.kind === 'rectangle'"
                  :x="Math.min(trace[0]!.x, trace[1]!.x) * shown[0] * zoom"
                  :y="Math.min(trace[0]!.y, trace[1]!.y) * shown[1] * zoom"
                  :width="Math.abs(trace[0]!.x - trace[1]!.x) * shown[0] * zoom"
                  :height="Math.abs(trace[0]!.y - trace[1]!.y) * shown[1] * zoom"
                  :stroke="pencil.colour"
                />
                <ellipse
                  v-else-if="pencil.kind === 'ellipse'"
                  :cx="((trace[0]!.x + trace[1]!.x) / 2) * shown[0] * zoom"
                  :cy="((trace[0]!.y + trace[1]!.y) / 2) * shown[1] * zoom"
                  :rx="(Math.abs(trace[0]!.x - trace[1]!.x) / 2) * shown[0] * zoom"
                  :ry="(Math.abs(trace[0]!.y - trace[1]!.y) / 2) * shown[1] * zoom"
                  :stroke="pencil.colour"
                />
                <path v-else :d="tracePath" :stroke="pencil.colour" /></svg
            ></template>
            <AreaBox
              v-else-if="marking === 'picture' && s.logo && !s.logo.tile"
              :area="logoBox"
              :zoom="zoom"
              :max-w="shown[0]"
              :max-h="shown[1]"
              fixed
              label="Picture"
              @change="moveLogo"
              @done="commit"
            />
            <template v-else-if="marking === 'text'"
              ><template v-for="(l, i) in s.labels" :key="i"
                ><AreaBox
                  v-if="!l.tile"
                  fixed
                  :class="{ soft: picked !== i }"
                  :area="labelBox(l)"
                  :zoom="zoom"
                  :max-w="shown[0]"
                  :max-h="shown[1]"
                  :label="`Text ${i + 1}`"
                  @pick="picked = i"
                  @change="moveLabel(l, $event)"
                  @done="commit" /></template
            ></template>
          </div>
        </div>
      </template>
      <template #over
        ><div v-if="previewFault" class="fault note bad" role="alert">{{ previewFault }}</div>
        <div v-else-if="picking" class="fault note num" role="status">
          <i class="swatch" :style="{ background: seen?.hex }" />{{
            seen ? `${seen.hex} at ${seen.x}, ${seen.y}` : 'Point at a colour and select it'
          }}
        </div></template
      >
    </ZoomStage>
    <aside class="panel">
      <div class="settings scroll stack">
        <template v-if="panel === 'resize'">
          <h2>Resize</h2>
          <div class="wh">
            <label class="field"><span class="label">Width</span><NumberInput v-model="width" :unit="unit" :min="1" /></label>
            <button
              type="button"
              class="icon-btn lock"
              :aria-pressed="s.locked"
              :aria-label="
                s.locked
                  ? 'Proportions are kept. Select to set width and height separately'
                  : 'Width and height are separate. Select to keep proportions'
              "
              :title="s.locked ? 'Proportions kept' : 'Proportions free'"
              @click="lock"
            >
              <AppIcon :name="s.locked ? 'link' : 'link-off'" :size="18" />
            </button>
            <label class="field"><span class="label">Height</span><NumberInput v-model="height" :unit="unit" :min="1" /></label>
          </div>
          <SegmentedControl
            v-model="unit"
            label="Units"
            :options="[
              { value: 'px', label: 'px' },
              { value: '%', label: '%' },
              { value: 'mm', label: 'mm' },
              { value: 'cm', label: 'cm' },
              { value: 'in', label: 'in' },
            ]"
          />
          <label class="field"
            ><span class="label">Ready-made sizes</span
            ><select class="select" value="" @change="preset">
              <option value="">Choose a size</option>
              <option v-for="(p, i) in presets" :key="p.name" :value="i">{{ p.name }}</option>
            </select></label
          >
          <div class="field">
            <span class="label">Your sizes</span>
            <div v-for="x in settings.sizes" :key="x.name" class="row saved">
              <button type="button" class="btn grow" @click="useSize(x)">
                <span class="clip">{{ x.name }}</span><span class="muted num asks">{{ asks(x) }}</span></button
              ><button type="button" class="icon-btn" :aria-label="`Forget ${x.name}`" title="Forget" @click="forgetSize(x.name)">
                <AppIcon name="trash" :size="16" />
              </button>
            </div>
            <form v-if="naming !== null" class="row" @submit.prevent="keepSize().catch(report)">
              <input
                v-model="naming"
                class="input grow"
                aria-label="Name for this size"
                placeholder="Name"
                maxlength="80"
              /><button class="btn" :disabled="!naming.trim()">Save</button>
            </form>
            <ToggleSwitch
              v-if="naming !== null"
              v-model="everything"
              label="With format, size limit and photo details"
              :hint="
                [formats.find(([f]) => f === s.format)?.[1], s.lossless && 'Lossless', s.limit && `up to ${bytes(s.limit)}`]
                  .filter(Boolean)
                  .join(', ')
              "
            />
            <button v-else type="button" class="link start" @click="naming = ''">
              Save {{ dims.o[0] }} × {{ dims.o[1] }} for later
            </button>
          </div>
          <div v-if="!s.locked && mismatch" class="field">
            <span class="label">When the shape is different</span>
            <div class="fits" role="radiogroup" aria-label="Fit">
              <button
                v-for="f in fits"
                :key="f.value"
                type="button"
                role="radio"
                :aria-checked="s.mode === f.value"
                @click="s.mode = f.value"
              >
                <i :class="f.value"><b /></i
                ><span
                  ><strong>{{ f.label }}</strong
                  ><span class="muted">{{ f.text }}</span></span
                >
              </button>
            </div>
          </div>
          <div v-if="!s.locked && mismatch && (s.mode === 'cover' || s.mode === 'pad')" class="field">
            <span class="label">{{ s.mode === 'cover' ? 'Part to keep' : 'Position' }}</span><AnchorPicker
              v-model="s.anchor"
              label="Position"
            />
          </div>
          <div v-if="s.mode === 'pad' && mismatch" class="field">
            <span class="label">Border colour</span><ColourField v-model="s.background" label="Border colour" />
          </div>
          <label class="field"
            ><span class="label">Guides for a face</span
            ><select v-model="head" class="select">
              <option value="none">Off</option>
              <option value="passport">Passport, 35 × 45 mm</option>
              <option value="square">Square, 2 × 2 in</option></select
            ><span v-if="head !== 'none'" class="hint">Only a help. Check the rules of the office you send it to.</span></label
          >
          <label class="field"
            ><span class="label">Print resolution</span
            ><NumberInput v-model="s.ppi" unit="PPI" :min="1" :max="10000" :placeholder="String(info.ppi ?? 'Not set')" /><span
              class="hint num"
              >Prints at {{ mm[0] }} × {{ mm[1] }} mm</span
            ></label
          >
          <div v-if="larger" class="note">
            <AppIcon name="info" :size="18" /><span
              >This is larger than the original, so it will look softer.
              <button
                type="button"
                class="link"
                @click="
                  s.upscale = false;
                  s.locked = true;
                  s.mode = 'fit';
                "
              >
                Don’t enlarge
              </button></span
            >
          </div>
          <ToggleSwitch v-if="!s.upscale" :model-value="true" label="Never enlarge" @update:model-value="s.upscale = true" />
          <button
            v-if="s.size"
            type="button"
            class="link start"
            @click="
              s.size = null;
              s.locked = true;
              s.mode = 'fit';
            "
          >
            Back to original size
          </button>
        </template>
        <template v-else-if="panel === 'crop'">
          <h2>Crop</h2>
          <div class="field">
            <span class="label">Shape</span>
            <div class="chips" role="radiogroup" aria-label="Shape">
              <button
                v-for="r in ratios"
                :key="r[0]"
                type="button"
                role="radio"
                :aria-checked="ratio === r[0]"
                @click="ratio = r[0]"
              >
                {{ r[1] }}
              </button>
            </div>
          </div>
          <div class="two">
            <label class="field"
              ><span class="label">Width</span
              ><NumberInput :model-value="box.w" unit="px" :min="1" @update:model-value="side('w', $event)" /></label
            ><label class="field"
              ><span class="label">Height</span
              ><NumberInput :model-value="box.h" unit="px" :min="1" @update:model-value="side('h', $event)"
            /></label>
          </div>
          <p class="muted">Drag the frame or its handles. Arrow keys move it one pixel at a time, or ten with Shift.</p>
          <button
            v-if="s.crop"
            type="button"
            class="link start"
            @click="
              ratio = 'free';
              s.crop = null;
            "
          >
            Use the whole picture
          </button>
        </template>
        <template v-else-if="panel === 'cutout'">
          <h2>Background</h2>
          <template v-if="!s.cutout"
            ><p class="muted">Finds the main subject and clears the rest. The picture stays on this computer.</p>
            <button type="button" class="btn primary" @click="s.cutout = studio.separate()">
              <AppIcon name="cutout" :size="18" />Remove the background
            </button>
            <p class="muted">For a subject in front of an evenly lit green or blue wall, its colour is enough.</p>
            <button type="button" class="btn" @click="s.cutout = studio.separate(true)">
              <AppIcon name="brush" :size="18" />Remove a green or blue wall
            </button></template
          >
          <template v-else>
            <div class="field">
              <span class="label">New background</span>
              <div class="chips" role="radiogroup" aria-label="New background">
                <button
                  v-for="[f, n] in fills"
                  :key="f"
                  type="button"
                  role="radio"
                  :aria-checked="s.cutout.fill === f"
                  @click="f === 'picture' && !s.cutout.picture ? void chooseBackdrop() : (s.cutout.fill = f)"
                >
                  {{ n }}
                </button>
              </div>
            </div>
            <ColourField
              v-if="s.cutout.fill === 'colour' || s.cutout.fill === 'gradient'"
              v-model="s.cutout.colour"
              :label="s.cutout.fill === 'gradient' ? 'First colour' : 'Background colour'"
            />
            <template v-if="s.cutout.fill === 'gradient'"
              ><ColourField v-model="s.cutout.second" label="Second colour" /><SliderField
                v-model="s.cutout.angle"
                label="Direction"
                :min="0"
                :max="360"
                unit="°"
                :rest="90"
            /></template>
            <SliderField v-if="s.cutout.fill === 'blur'" v-model="s.cutout.blur" label="Blur" :min="1" :rest="40" />
            <template v-if="s.cutout.fill === 'picture'"
              ><button type="button" class="btn" @click="chooseBackdrop">
                <AppIcon name="image" :size="16" /><span class="clip">{{ s.cutout.picture?.name }}</span></button
              ><span class="hint">It fills the area behind the subject. Other panels show it.</span></template
            >
            <template v-if="s.cutout.wall">
              <hr class="rule" />
              <div class="field">
                <span class="label">Colour of the wall</span>
                <ColourField v-if="s.cutout.wall.colour" v-model="s.cutout.wall.colour" label="Colour of the wall" />
                <span v-else class="hint">Taken from the rim of the picture.</span>
                <button type="button" class="link start" @click="pickWall">Pick it from the picture</button>
                <button v-if="s.cutout.wall.colour" type="button" class="link start" @click="s.cutout.wall.colour = null">
                  Take it from the rim
                </button>
              </div>
              <SliderField v-model="s.cutout.wall.reach" label="Shadows and folds of the wall" :rest="35" /><SliderField
                v-model="s.cutout.wall.spill"
                label="Take its light off the subject"
                :rest="100"
                unit="%"
              />
            </template>
            <hr class="rule" />
            <SegmentedControl
              :model-value="brush.keep ? 'keep' : 'remove'"
              label="Brush"
              :options="[
                { value: 'remove', label: 'Take away' },
                { value: 'keep', label: 'Bring back' },
              ]"
              @update:model-value="brush.keep = $event === 'keep'"
            />
            <p class="muted">Paint over parts that were cut wrongly.</p>
            <SliderField
              :model-value="Math.round(brush.width * 1000) / 10"
              label="Brush size"
              :min="0.5"
              :max="30"
              :step="0.5"
              unit="%"
              @update:model-value="brush.width = $event / 100"
            />
            <button v-if="s.cutout.strokes.length" type="button" class="link start" @click="s.cutout.strokes = []">
              Remove all brush strokes
            </button>
            <hr class="rule" />
            <SliderField v-model="s.cutout.edge.soft" label="Soft edge" :rest="50" /><SliderField
              v-model="s.cutout.edge.grow"
              label="Smaller or larger"
              :min="-100"
              :rest="0"
            /><ToggleSwitch
              v-if="!s.cutout.wall"
              v-model="s.cutout.edge.fine"
              label="Follow fine edges"
              hint="Hair and other small detail"
            /><ToggleSwitch
              v-if="!s.cutout.wall"
              v-model="s.cutout.edge.clean"
              label="Clean soft edges"
              hint="Takes the old background out of hair"
            />
            <button type="button" class="link start" @click="s.cutout = null">Bring back the original background</button>
          </template>
        </template>
        <template v-else-if="panel === 'page'">
          <h2>Scan clean-up</h2>
          <p class="muted">For a photo of a page, receipt or whiteboard: flatten it and remove the shadows.</p>
          <template v-if="!s.sheet"
            ><button type="button" class="btn" :disabled="finding" @click="findPage">
              <AppIcon name="crop" :size="18" />{{ finding ? 'Looking for the page…' : 'Straighten the page' }}
            </button></template
          >
          <template v-else>
            <div v-if="unsure && placing" class="note">
              <AppIcon name="info" :size="18" />No clear page edge was found. Drag the four corners onto the page.
            </div>
            <p v-else-if="placing" class="muted">Drag the corners if they’re not exactly on the page. Arrow keys work too.</p>
            <button type="button" class="btn" :class="{ primary: placing }" @click="placing = !placing">
              {{ placing ? 'Show the result' : 'Adjust the corners' }}
            </button>
            <button type="button" class="link start" @click="placed(() => {})">Don’t straighten</button>
          </template>
          <div class="field">
            <span class="label">White paper</span><SegmentedControl v-model="s.look" label="White paper" :options="looks" />
            <span class="hint">Evens out light and shadow. Best for text, not for photos.</span>
          </div>
        </template>
        <template v-else-if="panel === 'rotate'">
          <h2>Rotate and flip</h2>
          <div class="four">
            <button type="button" class="btn" @click="quarter(false)"><AppIcon name="rotate-left" />Left</button
            ><button type="button" class="btn" @click="quarter(true)"><AppIcon name="rotate" />Right</button
            ><button type="button" class="btn" :class="{ on: s.flipH }" :aria-pressed="s.flipH" @click="mirror('h')">
              <AppIcon name="flip-h" />Mirror</button
            ><button type="button" class="btn" :class="{ on: s.flipV }" :aria-pressed="s.flipV" @click="mirror('v')">
              <AppIcon name="flip-v" />Flip
            </button>
          </div>
          <SliderField v-model="straighten" label="Straighten" :min="-15" :max="15" :step="0.1" unit="°" :rest="0" />
          <p class="muted">Straightening trims the empty corners. Double-click the slider to return to zero.</p>
        </template>
        <template v-else-if="panel === 'adjust'">
          <div class="row">
            <h2 class="grow">Light and colour</h2>
            <button type="button" class="link" @click="s.adjust = { ...studio.neutral }">Reset</button>
          </div>
          <SliderField v-model="s.adjust.exposure" label="Exposure" :min="-3" :max="3" :step="0.05" :rest="0" /><SliderField
            v-model="s.adjust.brightness"
            label="Brightness"
            :min="-100"
            :rest="0"
          /><SliderField v-model="s.adjust.contrast" label="Contrast" :min="-100" :rest="0" /><SliderField
            v-model="s.adjust.gamma"
            label="Midtones"
            :min="0.3"
            :max="3"
            :step="0.01"
            :rest="1"
          />
          <div class="field">
            <span class="label">Tone curve</span
            ><SegmentedControl
              v-model="tone"
              label="Curve"
              :options="Object.entries(tones).map(([value, [label]]) => ({ value: value as keyof typeof tones, label }))"
            /><CurveEditor :key="tone" v-model="s.adjust[tone]" :label="`${tones[tone][0]} tones`" :colour="tones[tone][1]" />
          </div>
          <hr class="rule" />
          <SliderField v-model="s.adjust.temperature" label="Warmth" :min="-100" :rest="0" /><SliderField
            v-model="s.adjust.tint"
            label="Tint"
            :min="-100"
            :rest="0"
          /><SliderField v-model="s.adjust.saturation" label="Saturation" :min="-100" :rest="0" /><SliderField
            v-model="s.adjust.vibrance"
            label="Vibrance"
            :min="-100"
            :rest="0"
          /><ToggleSwitch v-model="s.adjust.grayscale" label="Black and white" />
          <hr class="rule" />
          <SliderField v-model="s.adjust.sharpen" label="Sharpen" :rest="0" /><SliderField
            v-model="s.adjust.denoise"
            label="Reduce noise"
            :rest="0"
          /><SliderField v-model="s.adjust.blur" label="Blur" :rest="0" />
        </template>
        <template v-else-if="panel === 'mark'">
          <h2>Mark up</h2>
          <SegmentedControl
            v-model="marking"
            label="Markup type"
            :options="[
              { value: 'hide', label: 'Hide' },
              { value: 'shape', label: 'Shapes' },
              { value: 'text', label: 'Text' },
              { value: 'picture', label: 'Picture' },
            ]"
            @update:model-value="picked = -1"
          />
          <template v-if="marking === 'hide'">
            <p class="muted">Drag over anything you want to hide, such as a face, name or address.</p>
            <SegmentedControl
              v-model="s.hide.mode"
              label="Hide with"
              :options="[
                { value: 'opaque', label: 'Solid' },
                { value: 'pixelate', label: 'Pixels' },
                { value: 'blur', label: 'Blur' },
              ]"
            />
            <div v-if="s.hide.mode !== 'opaque'" class="note warn">
              <AppIcon name="warning" :size="18" />Blurred or pixelated text can sometimes be recovered. Use Solid for private
              information.
            </div>
            <button type="button" class="btn" @click="addArea"><AppIcon name="plus" :size="16" />Add an area</button>
            <button v-if="picked >= 0" type="button" class="btn" @click="removeMark">
              <AppIcon name="trash" :size="16" />Remove selected area
            </button>
          </template>
          <template v-else-if="marking === 'shape'">
            <p class="muted">Choose a shape and drag on the picture.</p>
            <div class="chips" role="radiogroup" aria-label="Shape to draw">
              <button
                v-for="k in shapeKinds"
                :key="k.value"
                type="button"
                role="radio"
                :aria-checked="pencil.kind === k.value"
                @click="
                  pencil.kind = k.value;
                  picked = -1;
                "
              >
                <AppIcon :name="k.icon" :size="16" />{{ k.label }}
              </button>
            </div>
            <div class="field">
              <span class="label">Colour</span
              ><ColourField :model-value="ink.colour" label="Shape colour" @update:model-value="restyle({ colour: $event })" />
            </div>
            <SliderField
              :model-value="Math.round(ink.width * 1000) / 10"
              label="Thickness"
              :min="0.1"
              :max="6"
              :step="0.1"
              unit="%"
              @update:model-value="restyle({ width: $event / 100 })"
            /><SliderField
              :model-value="Math.round(ink.opacity * 100)"
              label="Strength"
              :min="5"
              unit="%"
              @update:model-value="restyle({ opacity: $event / 100 })"
            /><ToggleSwitch v-if="canFill" v-model="filled" label="Filled" />
            <button v-if="pencil.kind !== 'polyline'" type="button" class="btn" @click="placeShape">
              <AppIcon name="plus" :size="16" />Place in the middle
            </button>
            <button v-if="shape" type="button" class="btn" @click="removeMark">
              <AppIcon name="trash" :size="16" />Remove selected shape
            </button>
          </template>
          <template v-else-if="marking === 'picture'">
            <p class="muted">Add a logo or another picture. PNG keeps its transparent parts.</p>
            <button type="button" class="btn" @click="chooseLogo">
              <AppIcon name="image" :size="16" /><span class="clip">{{ s.logo?.file.name ?? 'Choose a picture' }}</span>
            </button>
            <template v-if="s.logo"
              ><SliderField
                :model-value="Math.round(s.logo.width * 100)"
                label="Size"
                :min="1"
                unit="%"
                @update:model-value="s.logo.width = $event / 100"
              /><SliderField
                :model-value="Math.round(s.logo.opacity * 100)"
                label="Strength"
                :min="5"
                unit="%"
                @update:model-value="s.logo.opacity = $event / 100"
              /><SliderField v-model="s.logo.angle" label="Angle" :min="-90" :max="90" unit="°" :rest="0" /><ToggleSwitch
                v-model="s.logo.tile"
                label="Repeat across the picture"
              />
              <button type="button" class="btn" @click="s.logo = null">
                <AppIcon name="trash" :size="16" />Remove picture
              </button></template
            >
          </template>
          <template v-else>
            <div class="two">
              <button type="button" class="btn" @click="addText()">Add text</button
              ><button type="button" class="btn" @click="addText(true)">Add watermark</button>
            </div>
            <div v-if="s.labels.length" class="chips">
              <button
                v-for="(l, i) in s.labels"
                :key="i"
                type="button"
                :aria-pressed="picked === i"
                class="clip"
                @click="picked = i"
              >
                {{ l.text || 'Empty text' }}
              </button>
            </div>
            <template v-if="label"
              ><label class="field"><span class="label">Text</span><textarea v-model="label.text" class="input" rows="2" /></label
              ><SliderField
                :model-value="Math.round(label.size * 1000) / 10"
                label="Size"
                :min="1"
                :max="60"
                :step="0.5"
                unit="%"
                @update:model-value="label.size = $event / 100"
              /><SliderField
                :model-value="Math.round(label.opacity * 100)"
                label="Strength"
                :min="5"
                unit="%"
                @update:model-value="label.opacity = $event / 100"
              /><SliderField v-model="label.angle" label="Angle" :min="-90" :max="90" unit="°" :rest="0" />
              <div class="field"><span class="label">Colour</span><ColourField v-model="label.colour" label="Text colour" /></div>
              <ToggleSwitch v-model="label.bold" label="Bold" /><ToggleSwitch
                v-model="label.tile"
                label="Repeat across the picture"
              /><button type="button" class="btn" @click="removeMark">
                <AppIcon name="trash" :size="16" />Remove this text
              </button></template
            >
          </template>
        </template>
        <template v-else>
          <h2>Format and quality</h2>
          <div class="field">
            <span class="label">Save as</span>
            <div class="chips" role="radiogroup" aria-label="Format">
              <button
                v-for="[f, n] in formats"
                :key="f"
                type="button"
                role="radio"
                :aria-checked="s.format === f"
                @click="setFormat(f)"
              >
                {{ n }}
              </button>
            </div>
          </div>
          <ToggleSwitch
            v-if="s.format === 'webp'"
            :model-value="s.lossless"
            @update:model-value="setLossless"
            label="Lossless"
            hint="Identical pixels, larger file"
          />
          <p v-if="s.limit" class="hint">Changing format clears the size limit.</p>
          <SliderField v-if="lossy && !s.lossless && !s.limit" v-model="s.quality" label="Quality" :min="1" :rest="90" unit="%" />
          <div v-if="limitable && !s.lossless" class="field">
            <span class="label">Size limit</span><SizeLimit v-model="s.limit" label="Size limit" /><span class="hint"
              >Optional. Finds the best quality that fits.</span
            >
          </div>
          <div v-if="opaque && (info.alpha || s.cutout?.fill === 'clear')" class="field">
            <span class="label">Background for transparent areas</span><ColourField v-model="s.background" label="Background" />
            <p class="hint">{{ s.format === 'jpeg' ? 'JPG' : 'BMP' }} fills transparent areas. Choose PNG to keep them.</p>
          </div>
          <label class="field"
            ><span class="label">Photo details</span
            ><select v-model="s.policy" class="select">
              <option value="remove-personal">Remove personal details</option>
              <option value="preserve">Keep everything</option>
              <option value="strip">Remove everything</option></select
            ><span v-if="info.hasGps" class="hint">{{
              s.policy === 'preserve'
                ? 'The location where this was taken will be included.'
                : 'The location stored in this picture will be removed.'
            }}</span></label
          >
        </template>
      </div>
      <footer class="stack">
        <div class="total" aria-live="polite">
          <div class="big num">{{ dims.o[0] }} × {{ dims.o[1] }}<span class="muted"> px</span></div>
          <div class="muted num">
            {{
              error && !working
                ? ''
                : output && !working
                  ? `${bytes(output.facts.bytes)}, ${change(tab.file.bytes, output.facts.bytes).toLowerCase()}`
                  : 'Calculating size…'
            }}
          </div>
        </div>
        <div v-if="error && !working" class="bad" role="alert">{{ explain(error).title }}. {{ explain(error).next }}</div>
        <div v-for="w in working ? [] : (output?.facts.warnings ?? [])" :key="w.code" class="hint">{{ note(w) }}.</div>
        <button type="button" class="btn primary big wide" :disabled="!ready" :title="hint('save')" @click="keep">
          <AppIcon name="save" />{{ saving ? 'Saving…' : 'Save a copy' }}
        </button>
        <div class="row">
          <button
            type="button"
            class="btn grow"
            :aria-pressed="comparing"
            title="Compare the finished file with the picture before saving"
            @click="comparing = !comparing"
          >
            <AppIcon :name="comparing ? 'pen' : 'compare'" :size="16" />{{ comparing ? 'Edit' : 'Compare' }}
          </button>
          <CopyResult v-if="output" small :handle="output.handle" :disabled="!ready" />
        </div>
        <button type="button" class="link centre" @click="many">Use these settings on many images</button>
      </footer>
    </aside>
    <div class="status num" role="status">
      <span>Original {{ info.width }} × {{ info.height }}, {{ info.format.toUpperCase() }}, {{ bytes(tab.file.bytes) }}</span
      ><span v-if="info.profile" class="clip">{{ info.profile }}</span
      ><span v-if="info.extensionMismatch" class="warned">The file’s extension doesn’t match its contents</span
      ><span class="grow" /><span>{{ tab.session.dirty ? 'Unsaved changes' : 'No changes' }}</span>
    </div>
    <ModalDialog v-if="reviewBatch" title="Hidden areas will be visible" @close="reviewBatch = false">
      <p>
        Batch starts with the original pictures. It leaves out every area you covered, blurred or pixelated, including on this
        picture. Save each picture separately to keep those changes.
      </p>
      <div class="actions">
        <button type="button" class="btn" autofocus @click="reviewBatch = false">Cancel</button>
        <button type="button" class="btn" @click="openBatch">Continue without hidden areas</button>
      </div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.studio {
  height: 100%;
  display: grid;
  grid-template: 48px minmax(0, 1fr) 28px / minmax(0, 1fr) 312px;
}
.strip {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 0 12px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
}
.strip .seg button {
  display: flex;
  align-items: center;
  gap: 7px;
}
.panel {
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--panel);
  border-left: 1px solid var(--line);
}
.settings {
  flex: 1;
  padding: 20px;
  gap: 16px;
}
footer {
  padding: 14px 20px 18px;
  border-top: 1px solid var(--line);
  gap: 10px;
}
.big.num {
  font: 600 21px/1.2 var(--display);
  letter-spacing: -0.012em;
}
.big .muted {
  font-size: 15px;
  font-weight: 450;
}
.status {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  gap: 16px;
  padding: 0 14px;
  background: var(--panel);
  border-top: 1px solid var(--line);
  color: var(--muted);
  font-size: 12.5px;
  white-space: nowrap;
}
.warned {
  color: var(--warn);
}
.sheet {
  position: absolute;
  inset: 0;
}
.clipped {
  overflow: clip;
  overflow-clip-margin: 12px;
}
.sheet canvas.exact {
  image-rendering: pixelated;
}
.sheet canvas {
  width: 100%;
  height: 100%;
}
.checks {
  background: repeating-conic-gradient(#e4e8e6 0 25%, #fff 0 50%) 0 0 / 18px 18px;
}
.pages {
  gap: 8px;
  color: var(--muted);
}
.pages .select {
  width: 104px;
}
.saved {
  gap: 4px;
}
.saved .btn {
  flex-direction: column;
  align-items: flex-start;
  gap: 0;
  height: auto;
  min-width: 0;
  padding-block: 5px;
  text-align: left;
}
.saved .btn .clip {
  max-width: 100%;
}
.asks {
  font-size: 12.5px;
  font-weight: 450;
  white-space: normal;
}
.pixels {
  position: absolute;
  inset: 0;
  pointer-events: none;
  background-image:
    linear-gradient(to right, rgb(128 128 128 / 0.5) 1px, transparent 1px),
    linear-gradient(to bottom, rgb(128 128 128 / 0.5) 1px, transparent 1px);
}
.head {
  position: absolute;
  inset: 0;
  pointer-events: none;
}
.head i {
  position: absolute;
  background: rgb(47 111 222 / 0.22);
  border-block: 1.5px solid #2f6fde;
  color: #fff;
  font: 600 12px/1.3 var(--body, sans-serif);
  text-shadow: 0 0 3px #000;
  padding: 1px 6px;
  overflow: hidden;
}
.round path {
  stroke-linecap: round;
  stroke-linejoin: round;
}
.top {
  z-index: 4;
}
.swatch {
  width: 20px;
  height: 20px;
  border-radius: 5px;
  border: 1px solid var(--line-strong);
}
.marks {
  position: absolute;
  inset: 0;
}
.cross {
  cursor: crosshair;
  touch-action: none;
}
.ghost {
  position: absolute;
  outline: 1.5px dashed var(--focus);
  background: var(--mark);
  pointer-events: none;
}
.trace {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  pointer-events: none;
  fill: none;
  stroke-width: 2;
}
.faint:not(:hover, :focus-visible) {
  outline-color: transparent;
}
.soft {
  outline-style: dashed;
  outline-color: rgb(255 255 255 / 0.8);
}
.fault {
  position: absolute;
  top: 14px;
  left: 50%;
  translate: -50% 0;
  box-shadow: var(--shadow-2);
}
.wh {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 34px minmax(0, 1fr);
  gap: 4px;
  align-items: end;
}
.two,
.chips button {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.four {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}
.btn.on {
  background: var(--tint);
  border-color: var(--action);
  color: var(--tint-ink);
}
.chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.chips button {
  min-height: 32px;
  padding: 0 12px;
  border-radius: 9px;
  border: 1px solid var(--line);
  font-size: 13px;
  max-width: 100%;
}
.chips button:hover {
  border-color: var(--line-strong);
}
.chips [aria-checked='true'],
.chips [aria-pressed='true'] {
  background: var(--tint);
  border-color: var(--action);
  color: var(--tint-ink);
}
.fits {
  display: grid;
  gap: 4px;
}
.fits button {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 7px 8px;
  border-radius: var(--r);
  text-align: left;
  border: 1px solid transparent;
}
.fits button:hover {
  background: var(--sunken);
}
.fits [aria-checked='true'] {
  background: var(--tint);
  border-color: var(--action);
}
.fits button > span {
  display: grid;
  font-size: 13px;
  line-height: 1.35;
}
.fits i {
  position: relative;
  flex: none;
  width: 38px;
  height: 38px;
  border: 1.5px solid var(--line-strong);
  border-radius: 5px;
  background: var(--panel);
}
.fits b {
  position: absolute;
  background: var(--action);
  opacity: 0.8;
  border-radius: 2px;
}
.cover b {
  inset: 2px -7px;
  clip-path: inset(0 9px);
  box-shadow: none;
}
.pad b,
.fit b {
  inset: 9px 2px;
}
.stretch b {
  inset: 2px;
}
.fits i.fit {
  height: 24px;
  margin: 7px 0;
}
.fits i.fit b {
  inset: 2px;
}
.start {
  justify-self: start;
}
.centre {
  justify-self: center;
}
@media (max-width: 1100px) {
  .studio {
    grid-template-columns: minmax(0, 1fr) 284px;
  }
}
/* A very short window, such as at 200% zoom: the panel scrolls as one, or the choices are squeezed away. */
@media (max-height: 480px) {
  .panel {
    overflow-y: auto;
  }
  .settings {
    flex: none;
    overflow: visible;
  }
}
</style>
