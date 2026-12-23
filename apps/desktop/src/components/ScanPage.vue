<script setup lang="ts">
/** One scanned page, large: compare it with the scan, turn it, and mark the parts that are wanted. */
import { computed, nextTick, onMounted, ref, useTemplateRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Point } from '@/bindings/Point';
import { call, draw } from '@/lib/bridge';
import { plural } from '@/lib/format';
import { quadValid, shown, splitAt, splitPercent, type Sheet } from '@/lib/scan';
import { report } from '@/lib/store';
import AppIcon from './AppIcon.vue';
import ModalDialog from './ModalDialog.vue';
import PartsLayer from './PartsLayer.vue';
import ToggleSwitch from './ToggleSwitch.vue';
const props = defineProps<{
  title: string;
  /** A page of the list, or a quick look at the glass before the scan. */
  sheet?: Sheet;
  look?: OpenedFile;
  first?: boolean;
  last?: boolean;
  busy?: boolean;
  canClean?: boolean;
}>();
const emit = defineEmits<{
  close: [];
  go: [number];
  turn: [number];
  upright: [];
  clean: [];
  original: [];
  corners: [Point[]];
  duplicate: [];
  earlier: [];
  whole: [];
  cut: [Point[][]];
  flag: [];
}>();
const canvas = useTemplateRef<HTMLCanvasElement>('canvas'),
  repairRoot = useTemplateRef<HTMLElement>('repair'),
  before = ref(false),
  marking = ref(!!props.look),
  splitting = ref(false),
  repairing = ref(false),
  split = ref(0.5),
  rightFirst = ref(false),
  edge = ref<Point[]>(frame()),
  parts = ref<Point[][]>([]),
  on = ref(0),
  said = ref(''),
  searching = ref(false);
const cornerNames = ['Top left', 'Top right', 'Bottom right', 'Bottom left'];
function frame(): Point[] {
  return [
    { x: 0, y: 0 },
    { x: 1, y: 0 },
    { x: 1, y: 1 },
    { x: 0, y: 1 },
  ];
}
const file = computed(() => props.look ?? (props.sheet && (before.value ? props.sheet.file : shown(props.sheet))) ?? null);
let round = 0;
async function paint() {
  const f = file.value,
    mine = ++round;
  if (!f) return;
  try {
    const p = await draw('thumb', { handle: f.handle, max: 1024 }),
      c = canvas.value;
    if (!c || mine !== round) return;
    c.width = p.width;
    c.height = p.height;
    c.getContext('2d')?.putImageData(new ImageData(p.data, p.width, p.height), 0, 0);
  } catch (e) {
    report(e);
  }
}
onMounted(paint);
watch(
  () => file.value?.handle,
  () => {
    parts.value = [];
    said.value = '';
    void paint();
  },
);
watch(
  () => props.sheet?.id,
  () => {
    before.value = false;
    marking.value = false;
    splitting.value = false;
    repairing.value = false;
  },
);
function startMarking() {
  splitting.value = false;
  repairing.value = false;
  marking.value = true;
}
function startSplitting() {
  marking.value = false;
  repairing.value = false;
  splitting.value = true;
}
function startRepairing() {
  marking.value = false;
  splitting.value = false;
  repairing.value = true;
  said.value = '';
  const own = props.sheet?.edit.corners;
  edge.value = own?.length === 4 ? own.map((p) => ({ ...p })) : frame();
}
function shape(q: Point[]) {
  return q.map((p) => `${p.x * 100},${p.y * 100}`).join(' ');
}
const edgeOk = computed(() => quadValid(edge.value));
const limit = (v: number) => Math.min(1, Math.max(0, v));
function placeCorner(n: number, x: number, y: number) {
  edge.value = edge.value.map((p, i) => (i === n ? { x: limit(x), y: limit(y) } : p));
}
function dragCorner(e: PointerEvent, n: number) {
  if (e.button !== 0) return;
  const el = repairRoot.value;
  if (!el) return;
  el.setPointerCapture(e.pointerId);
  const at = (m: PointerEvent) => {
    const r = el.getBoundingClientRect();
    return { x: (m.clientX - r.left) / r.width, y: (m.clientY - r.top) / r.height };
  };
  const move = (m: PointerEvent) => {
    const p = at(m);
    placeCorner(n, p.x, p.y);
  };
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}
function nudgeCorner(e: KeyboardEvent, n: number) {
  const d = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
  if (!d) return;
  e.preventDefault();
  const k = e.shiftKey ? 0.02 : 0.004,
    p = edge.value[n]!;
  placeCorner(n, p.x + d[0]! * k, p.y + d[1]! * k);
}
function applyCorners() {
  if (!edgeOk.value) {
    said.value = 'Corners cross over. Move them so they form a four-sided shape.';
    return;
  }
  emit(
    'corners',
    edge.value.map((p) => ({ ...p })),
  );
  repairing.value = false;
}
function cutInTwo() {
  emit('cut', splitAt(split.value, rightFirst.value));
  splitting.value = false;
}
async function find() {
  if (!file.value) return;
  searching.value = true;
  said.value = '';
  try {
    const found = await call('findThings', { handle: file.value.handle });
    parts.value = found;
    on.value = 0;
    said.value = found.length
      ? `${plural(found.length, 'part')} found. Check the corners.`
      : 'No separate pictures were found. Draw around each one with the pointer, or add a part.';
  } catch (e) {
    report(e);
  } finally {
    searching.value = false;
  }
}
async function add() {
  // Each new part lies a little lower, so that none hides another.
  const d = (parts.value.length % 6) * 0.04;
  parts.value = [
    ...parts.value,
    [
      { x: 0.2 + d, y: 0.2 + d },
      { x: 0.6 + d, y: 0.2 + d },
      { x: 0.6 + d, y: 0.5 + d },
      { x: 0.2 + d, y: 0.5 + d },
    ],
  ];
  on.value = parts.value.length - 1;
  await nextTick();
}
function drop(i: number) {
  parts.value = parts.value.filter((_, n) => n !== i);
  on.value = Math.max(0, Math.min(on.value, parts.value.length - 1));
}
</script>
<template>
  <ModalDialog :title="title" class="scan-page" @close="emit('close')">
    <div class="body">
      <div class="stage">
        <div v-if="file" class="sheet">
          <canvas ref="canvas" role="img" :aria-label="before ? 'The scan before cleaning' : title" />
          <div v-if="splitting && sheet" class="split-preview" aria-hidden="true">
            <div class="half left" :style="{ width: `${splitPercent(split)}%` }"><span>Left page</span></div>
            <div class="half right" :style="{ left: `${splitPercent(split)}%` }"><span>Right page</span></div>
            <i :style="{ left: `${splitPercent(split)}%` }" />
          </div>
          <div v-if="repairing && !look" ref="repair" class="repair-layer">
            <svg viewBox="0 0 100 100" preserveAspectRatio="none">
              <polygon :points="shape(edge)" :class="{ bad: !edgeOk }" />
            </svg>
            <button
              v-for="(p, n) in edge"
              :key="n"
              type="button"
              :aria-label="`${cornerNames[n]} corner of the page`"
              :style="{ left: `${p.x * 100}%`, top: `${p.y * 100}%` }"
              @pointerdown.stop.prevent="
                ($event.currentTarget as HTMLElement).focus();
                dragCorner($event, n);
              "
              @keydown="nudgeCorner($event, n)"
            />
          </div>
          <PartsLayer v-if="marking" v-model="parts" v-model:on="on" />
        </div>
      </div>
      <div class="side stack scroll">
        <template v-if="repairing && sheet">
          <p class="hint">Drag the four corners onto the edges of the paper. Arrow keys move a chosen corner.</p>
          <p v-if="!edgeOk" class="hint bad-text" role="status">Corners cross over. Move them to form a four-sided shape.</p>
          <button type="button" class="btn primary" :disabled="busy || !edgeOk" @click="applyCorners">Apply corners</button>
          <button type="button" class="btn" :disabled="busy" @click="edge = frame()">Reset corners</button>
          <button type="button" class="btn quiet" @click="repairing = false">Cancel repair</button>
        </template>
        <template v-else-if="splitting && sheet">
          <p class="hint">Move the line to the fold. The preview shows where the two pages will be cut.</p>
          <label class="field"
            ><span class="label">Split line</span
            ><input
              type="range"
              min="5"
              max="95"
              step="1"
              :value="splitPercent(split)"
              aria-label="Split line position"
              @input="split = Number(($event.target as HTMLInputElement).value) / 100"
            /><span class="hint">{{ splitPercent(split) }}% from the left</span></label
          >
          <ToggleSwitch v-model="rightFirst" label="Right page first" />
          <button type="button" class="btn primary" :disabled="busy" @click="cutInTwo">Split into 2 pages</button>
          <button type="button" class="btn quiet" @click="splitting = false">Cancel split</button>
        </template>
        <template v-else-if="marking">
          <p class="hint">Draw around each part you want. Every part becomes a page of its own.</p>
          <button type="button" class="btn" :disabled="searching" @click="find">Find pictures</button>
          <button type="button" class="btn" @click="add">Add a part</button>
          <p v-if="said" role="status" class="hint">{{ said }}</p>
          <ol v-if="parts.length" class="list" aria-label="Parts">
            <li v-for="(_, i) in parts" :key="i">
              <button type="button" class="link grow" :aria-pressed="on === i" @click="on = i">Part {{ i + 1 }}</button>
              <button type="button" class="icon-btn" :aria-label="`Remove part ${i + 1}`" @click="drop(i)">
                <AppIcon name="trash" :size="16" />
              </button>
            </li>
          </ol>
          <button type="button" class="btn primary" :disabled="!parts.length || busy" @click="emit('cut', parts)">
            {{ look ? `Scan ${plural(parts.length, 'part')}` : `Cut out ${plural(parts.length, 'part')}` }}
          </button>
          <button v-if="!look" type="button" class="btn quiet" @click="marking = false">Back to the page</button>
        </template>
        <template v-else-if="sheet">
          <div class="row">
            <button type="button" class="btn" :disabled="busy" @click="emit('turn', -90)">
              <AppIcon name="rotate-left" :size="16" />Left</button
            ><button type="button" class="btn" :disabled="busy" @click="emit('turn', 90)">
              <AppIcon name="rotate" :size="16" />Right
            </button>
          </div>
          <button type="button" class="btn" :aria-pressed="sheet.edit.upright" :disabled="busy" @click="emit('upright')">
            Turn upright
          </button>
          <button type="button" class="btn" :disabled="busy || !canClean" @click="emit('clean')">
            {{ sheet.clean ? 'Clean up this page again' : 'Clean up this page' }}
          </button>
          <button type="button" class="btn" :disabled="busy" @click="startMarking">Cut out parts…</button>
          <button type="button" class="btn" :disabled="busy" @click="startSplitting">Split page…</button>
          <button type="button" class="btn" :disabled="busy" @click="startRepairing">Repair corners…</button>
          <button type="button" class="btn" :disabled="busy" @click="emit('duplicate')">Duplicate page</button>
          <button type="button" class="btn" :aria-pressed="!!sheet.flagged" :disabled="busy" @click="emit('flag')">
            <AppIcon name="warning" :size="16" />{{ sheet.flagged ? 'Clear check flag' : 'Flag for check' }}
          </button>
          <template v-if="sheet.clean">
            <button type="button" class="btn" :aria-pressed="before" @click="before = !before">Show the scan before</button>
            <button
              type="button"
              class="btn"
              title="Reset this page to the original scan"
              :disabled="busy"
              @click="emit('original')"
            >
              Use the original scan
            </button>
            <p v-for="n in sheet.notes" :key="n" class="hint">{{ n }}</p>
          </template>
          <button v-if="sheet.earlier" type="button" class="btn" :disabled="busy" @click="emit('earlier')">
            Bring back the earlier scan
          </button>
          <button v-if="sheet.whole" type="button" class="btn" :disabled="busy" @click="emit('whole')">
            Bring back the whole scan
          </button>
        </template>
      </div>
      <div class="actions">
        <template v-if="sheet">
          <button type="button" class="icon-btn" aria-label="Page before" :disabled="first" @click="emit('go', -1)">
            <AppIcon name="left" :size="18" /></button
          ><button type="button" class="icon-btn" aria-label="Page after" :disabled="last" @click="emit('go', 1)">
            <AppIcon name="chevron" :size="18" />
          </button>
        </template>
        <span class="grow muted" role="status">{{ busy ? 'Working…' : '' }}</span>
        <button type="button" class="btn" @click="emit('close')">{{ look ? 'Cancel' : 'Done' }}</button>
      </div>
    </div>
  </ModalDialog>
</template>
<style scoped>
.scan-page :deep(.dialog) {
  width: min(880px, calc(100vw - 32px));
  max-width: none;
}
.body {
  display: grid;
  grid-template: minmax(0, 1fr) auto / minmax(0, 1fr) 220px;
  gap: 16px 20px;
  height: min(74vh, 680px);
}
.stage {
  container-type: size;
  display: grid;
  place-items: center;
  min-height: 0;
  border-radius: var(--r);
  background: var(--stage);
}
.sheet {
  position: relative;
  display: grid;
}
.repair-layer,
.repair-layer svg {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
}
.repair-layer {
  touch-action: none;
}
.repair-layer svg {
  overflow: visible;
  pointer-events: none;
}
.repair-layer polygon {
  fill: rgb(26 127 212 / 0.12);
  stroke: #1a7fd4;
  stroke-width: 1.5;
  vector-effect: non-scaling-stroke;
}
.repair-layer polygon.bad {
  stroke: var(--warn);
}
.repair-layer button {
  position: absolute;
  width: 28px;
  height: 28px;
  translate: -50% -50%;
  cursor: move;
  touch-action: none;
  border-radius: 50%;
}
.repair-layer button::after {
  content: '';
  position: absolute;
  inset: 8px;
  border-radius: 50%;
  background: #fff;
  border: 2px solid #1a7fd4;
  box-shadow: 0 1px 3px rgb(0 0 0 / 0.4);
}
.bad-text {
  color: var(--warn);
}
.split-preview {
  position: absolute;
  inset: 0;
  pointer-events: none;
  overflow: hidden;
}
.split-preview .half {
  position: absolute;
  top: 0;
  bottom: 0;
  display: grid;
  place-items: center;
  color: #fff;
  font-size: 13px;
  font-weight: 600;
  text-shadow: 0 1px 3px rgb(0 0 0 / 0.8);
  background: rgb(0 0 0 / 0.22);
}
.split-preview .left {
  left: 0;
}
.split-preview .right {
  right: 0;
}
.split-preview i {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 2px;
  translate: -1px 0;
  background: var(--action);
  box-shadow: 0 0 0 1px rgb(255 255 255 / 0.7);
}
canvas {
  max-width: calc(100cqw - 32px);
  max-height: calc(100cqh - 32px);
  box-shadow: var(--shadow-2);
}
.side {
  gap: 10px;
  align-content: start;
  padding: 2px;
}
.row > .btn {
  flex: 1;
}
.list li {
  display: flex;
  align-items: center;
}
.list .link {
  text-align: left;
}
.actions {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  gap: 8px;
}
</style>
