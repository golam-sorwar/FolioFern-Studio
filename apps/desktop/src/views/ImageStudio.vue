<script setup lang="ts">
/** Edit one picture: every change is a setting over the untouched original, previewed live. */
import { computed, onUnmounted, reactive, ref, shallowRef, toRaw, useTemplateRef, watch } from 'vue';
import type { ImageFormat } from '@/bindings/ImageFormat';
import type { ImageInfo } from '@/bindings/ImageInfo';
import type { Area } from '@/bindings/Area';
import type { ResizeMode } from '@/bindings/ResizeMode';
import AnchorPicker from '@/components/AnchorPicker.vue';
import AppIcon from '@/components/AppIcon.vue';
import AreaBox from '@/components/AreaBox.vue';
import ColourField from '@/components/ColourField.vue';
import NumberInput from '@/components/NumberInput.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import SizeLimit from '@/components/SizeLimit.vue';
import SliderField from '@/components/SliderField.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import ZoomStage from '@/components/ZoomStage.vue';
import { draw } from '@/lib/bridge';
import { useCandidate } from '@/lib/candidate';
import { bytes, change, explain, note } from '@/lib/format';
import type { IconName } from '@/lib/icons';
import { hint, useShortcuts, useVisible } from '@/lib/shortcuts';
import { handoff, notify, report, show, type Tab } from '@/lib/store';
import * as studio from '@/lib/studio';
import type { Panel, SizeUnit, Studio } from '@/lib/studio';
const props = defineProps<{ tab: Extract<Tab, { kind: 'document' }> }>();
const info = props.tab.session.info as ImageInfo & { type: 'image' },
  session = props.tab.session.session;
const panels: { id: Panel; label: string; icon: IconName }[] = [
  { id: 'resize', label: 'Resize', icon: 'resize' },
  { id: 'crop', label: 'Crop', icon: 'crop' },
  { id: 'rotate', label: 'Rotate', icon: 'rotate' },
  { id: 'adjust', label: 'Adjust', icon: 'sliders' },
  { id: 'mark', label: 'Mark up', icon: 'stamp' },
  { id: 'export', label: 'Format', icon: 'convert' },
];
const panel = ref<Panel>(panels.find((p) => p.id === props.tab.mode)?.id ?? 'resize');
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

const dims = computed(() => {
  const g = studio.turned(info.width, info.height, s),
    c = studio.cropped(info.width, info.height, s),
    o = studio.output(info.width, info.height, s);
  return { g, c, o };
});
const steps = computed(() => studio.operations(s));
const visible = useVisible(),
  picked = ref(-1),
  marking = ref<'hide' | 'text'>('hide');
const { output, error, working, saving, touch, save, ready } = useCandidate(
  () => ({ file: props.tab.file, steps: plainSteps(), pattern: studio.pattern(s) }),
  600,
);
const plainSteps = () => JSON.parse(JSON.stringify(steps.value)) as typeof steps.value;

// Live preview: one request at a time, always finishing with the newest settings.
const canvas = useTemplateRef<HTMLCanvasElement>('canvas'),
  stage = useTemplateRef<InstanceType<typeof ZoomStage>>('stage');
const zoom = ref(1),
  shown = shallowRef<[number, number]>([info.width, info.height]);
const wantedSteps = () => [
  ...studio.geometry(s),
  ...(panel.value === 'crop' ? [] : studio.crop(s)),
  ...studio.adjusted(s),
  ...(panel.value === 'crop' ? [] : studio.marks(s)),
  ...(panel.value === 'resize' || panel.value === 'export' ? studio.resizing(s) : []),
];
const wantedSize = (): [number, number] =>
  panel.value === 'crop' ? dims.value.g : panel.value === 'resize' || panel.value === 'export' ? dims.value.o : dims.value.c;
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
      const p = await draw('preview', { session, steps: JSON.parse(JSON.stringify(wantedSteps())), max: detail.value }),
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
watch([panel, detail, visible], () => {
  if (visible.value) later();
});
watch(panel, () => {
  picked.value = -1;
});
void preview();
touch();
onUnmounted(() => {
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
const presets: { name: string; w: number; h: number; ppi?: number }[] = [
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
  unit.value = 'px';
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

// Rotate: earlier crops and marks would point at the wrong place, so they follow or reset.
function placed(change: () => void) {
  const had = (!!s.crop && !s.straighten) || s.hide.areas.length > 0 || s.labels.length > 0;
  change();
  s.crop = studio.inscribed(info.width, info.height, s);
  if (had) {
    s.hide.areas = [];
    s.labels = [];
    notify('Crop and marks were cleared', 'Their positions no longer matched after turning. Undo brings them back.');
  }
  if (s.size && s.locked) {
    const [cw, ch] = dims.value.c;
    s.size.h = Math.max(1, Math.round((s.size.w * ch) / cw));
  }
}
const straighten = computed({
  get: () => s.straighten,
  set: (v: number) =>
    placed(() => {
      s.straighten = v;
    }),
});

// Marks
function mark(e: PointerEvent) {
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
const label = computed(() => (marking.value === 'text' ? s.labels[picked.value] : undefined));
function removeMark() {
  if (panel.value !== 'mark' || picked.value < 0) return;
  (marking.value === 'hide' ? s.hide.areas : s.labels).splice(picked.value, 1);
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
watch(
  () => s.format,
  (f) => {
    if (f !== 'webp') s.lossless = false;
    if (!limitable.value) s.limit = null;
  },
);
const opaque = computed(() => s.format === 'jpeg' || s.format === 'bmp');

async function keep() {
  commit();
  if (await save()) {
    props.tab.session.dirty = false;
  }
}
function many() {
  handoff.value = {
    steps: [
      ...studio.geometry(s),
      ...studio.adjusted(s),
      ...studio.marks({ ...s, hide: { ...s.hide, areas: [] } }),
      ...studio.resizing(s),
      ...plainSteps().filter((o) => ['density', 'metadata', 'encode'].includes(o.op)),
    ],
    pattern: studio.pattern(s).replace('-edited', ''),
    files: [props.tab.file],
  };
  const left = [s.crop && 'the crop', s.hide.areas.length && 'hidden areas'].filter(Boolean).join(' and ');
  if (left)
    notify(`Not carried over: ${left}`, 'These belong to one picture. Everything else applies to the whole batch.', 'error');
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
    <div class="strip" role="toolbar" aria-label="Image tools">
      <div class="seg" role="tablist" aria-label="Tools">
        <button v-for="p in panels" :key="p.id" type="button" role="tab" :aria-selected="panel === p.id" @click="panel = p.id">
          <AppIcon :name="p.icon" :size="18" /><span>{{ p.label }}</span>
        </button>
      </div>
      <span class="grow" />
      <button type="button" class="icon-btn" :disabled="!past.length" :title="hint('undo')" aria-label="Undo" @click="undo">
        <AppIcon name="undo" />
      </button>
      <button type="button" class="icon-btn" :disabled="!future.length" :title="hint('redo')" aria-label="Redo" @click="redo">
        <AppIcon name="redo" />
      </button>
      <button type="button" class="btn quiet" :disabled="!tab.session.dirty" @click="reset">Reset</button>
    </div>
    <ZoomStage ref="stage" v-model:zoom="zoom" :width="shown[0]" :height="shown[1]" :pan="panel !== 'mark' && panel !== 'crop'">
      <template #default>
        <div class="sheet" :class="{ clipped: panel === 'crop' }">
          <canvas ref="canvas" class="checks" role="img" :aria-label="`${tab.title}, preview`" />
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
          <div v-if="panel === 'mark'" class="marks" :class="{ cross: marking === 'hide' }" @pointerdown="mark">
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
            <template v-else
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
      <template v-if="previewFault" #over
        ><div class="fault note bad" role="alert">{{ previewFault }}</div></template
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
        <template v-else-if="panel === 'rotate'">
          <h2>Rotate and flip</h2>
          <div class="four">
            <button
              type="button"
              class="btn"
              @click="
                placed(() => {
                  s.turn = (s.turn + 270) % 360;
                })
              "
            >
              <AppIcon name="rotate-left" />Left</button
            ><button
              type="button"
              class="btn"
              @click="
                placed(() => {
                  s.turn = (s.turn + 90) % 360;
                })
              "
            >
              <AppIcon name="rotate" />Right</button
            ><button
              type="button"
              class="btn"
              :class="{ on: s.flipH }"
              :aria-pressed="s.flipH"
              @click="
                placed(() => {
                  s.flipH = !s.flipH;
                })
              "
            >
              <AppIcon name="flip-h" />Mirror</button
            ><button
              type="button"
              class="btn"
              :class="{ on: s.flipV }"
              :aria-pressed="s.flipV"
              @click="
                placed(() => {
                  s.flipV = !s.flipV;
                })
              "
            >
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
              { value: 'hide', label: 'Hide areas' },
              { value: 'text', label: 'Text' },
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
                @click="s.format = f"
              >
                {{ n }}
              </button>
            </div>
          </div>
          <ToggleSwitch v-if="s.format === 'webp'" v-model="s.lossless" label="Lossless" hint="Identical pixels, larger file" />
          <SliderField v-if="lossy && !s.lossless && !s.limit" v-model="s.quality" label="Quality" :min="1" :rest="90" unit="%" />
          <div v-if="limitable && !s.lossless" class="field">
            <span class="label">Size limit</span><SizeLimit v-model="s.limit" label="Size limit" /><span class="hint"
              >Optional. Finds the best quality that fits.</span
            >
          </div>
          <div v-if="opaque && info.alpha" class="field">
            <span class="label">Background for transparent areas</span><ColourField v-model="s.background" label="Background" />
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
              error
                ? ''
                : output && !working
                  ? `${bytes(output.facts.bytes)}, ${change(tab.file.bytes, output.facts.bytes).toLowerCase()}`
                  : 'Calculating size…'
            }}
          </div>
        </div>
        <div v-if="error" class="bad" role="alert">{{ explain(error).title }}. {{ explain(error).next }}</div>
        <div v-for="w in output?.facts.warnings ?? []" :key="w.code" class="hint">{{ note(w) }}.</div>
        <button type="button" class="btn primary big wide" :disabled="!ready" :title="hint('save')" @click="keep">
          <AppIcon name="save" />{{ saving ? 'Saving…' : 'Save a copy' }}
        </button>
        <button type="button" class="link centre" @click="many">Use these settings on many images</button>
      </footer>
    </aside>
    <div class="status num" role="status">
      <span>Original {{ info.width }} × {{ info.height }}, {{ info.format.toUpperCase() }}, {{ bytes(tab.file.bytes) }}</span
      ><span v-if="info.profile" class="clip">{{ info.profile }}</span
      ><span v-if="info.extensionMismatch" class="warned">The file’s extension doesn’t match its contents</span
      ><span class="grow" /><span>{{ tab.session.dirty ? 'Unsaved changes' : 'No changes' }}</span>
    </div>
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
.sheet canvas {
  width: 100%;
  height: 100%;
}
.checks {
  background: repeating-conic-gradient(#e4e8e6 0 25%, #fff 0 50%) 0 0 / 18px 18px;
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
  font-weight: 550;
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
  .strip .seg button span {
    display: none;
  }
}
</style>
