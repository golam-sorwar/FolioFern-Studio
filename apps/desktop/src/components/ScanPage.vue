<script setup lang="ts">
/** One scanned page, large: compare it with the scan, turn it, and mark the parts that are wanted. */
import { computed, nextTick, onMounted, ref, useTemplateRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Point } from '@/bindings/Point';
import { call, draw } from '@/lib/bridge';
import { plural } from '@/lib/format';
import { shown, type Sheet } from '@/lib/scan';
import { report } from '@/lib/store';
import AppIcon from './AppIcon.vue';
import ModalDialog from './ModalDialog.vue';
import PartsLayer from './PartsLayer.vue';
const props = defineProps<{
  title: string;
  /** A page of the list, or a quick look at the glass before the scan. */
  sheet?: Sheet;
  look?: OpenedFile;
  first?: boolean;
  last?: boolean;
  busy?: boolean;
}>();
const emit = defineEmits<{
  close: [];
  go: [number];
  turn: [number];
  original: [];
  earlier: [];
  whole: [];
  cut: [Point[][]];
}>();
const canvas = useTemplateRef<HTMLCanvasElement>('canvas'),
  before = ref(false),
  marking = ref(!!props.look),
  parts = ref<Point[][]>([]),
  on = ref(0),
  said = ref(''),
  searching = ref(false);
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
  },
);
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
          <PartsLayer v-if="marking" v-model="parts" v-model:on="on" />
        </div>
      </div>
      <div class="side stack scroll">
        <template v-if="marking">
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
          <button type="button" class="btn" :disabled="busy" @click="marking = true">Cut out parts…</button>
          <template v-if="sheet.clean">
            <button type="button" class="btn" :aria-pressed="before" @click="before = !before">Show the scan before</button>
            <button type="button" class="btn" :disabled="busy" @click="emit('original')">Use the original scan</button>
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
