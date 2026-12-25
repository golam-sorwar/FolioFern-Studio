<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import AppIcon from '../AppIcon.vue';
import { parse, path, type Branch } from '@/lib/studio/document';
const props = defineProps<{ rows: Branch[]; source: string; graph: boolean }>();
const emit = defineEmits<{
  reveal: [row: Branch];
  copy: [text: string];
  edit: [text: string];
  scope: [id: number, mode: 'Generate Code' | 'Compare'];
}>();
const selected = ref(0),
  search = ref(''),
  kind = ref('All'),
  depth = ref(2),
  page = ref(0),
  zoom = ref(1),
  canvas = ref<HTMLElement>();
const changes = ref(new Set<number>()),
  editing = ref(false),
  draft = ref(''),
  key = ref(''),
  error = ref('');
const row = computed(() => props.rows[selected.value] ?? props.rows[0]);
const value = computed(() => (row.value ? props.source.slice(row.value.start, row.value.end) : ''));
const crumbs = computed(() => {
  const list: Branch[] = [];
  let node = row.value;
  while (node) {
    list.unshift(node);
    node = props.rows[node.parent];
  }
  return list;
});
const pointer = computed(() => (row.value ? path(props.rows, row.value) : ''));
const open = (r: Branch) => r.depth < depth.value !== changes.value.has(r.id);
const needle = computed(() => search.value.toLowerCase());
const matches = (r: Branch) =>
  (kind.value === 'All' || r.kind === kind.value) &&
  (!search.value ||
    r.key.toLowerCase().includes(needle.value) ||
    (!r.count && props.source.slice(r.start, r.end).toLowerCase().includes(needle.value)));
const filtered = computed(() => {
  const list: Branch[] = [];
  const filter = search.value || kind.value !== 'All';
  for (let i = 0; i < props.rows.length; i++) {
    const r = props.rows[i]!;
    if (!filter || matches(r)) list.push(r);
    if (!filter && !open(r)) i = r.last;
  }
  return list;
});
const size = computed(() => (props.graph ? 60 : 180));
const visible = computed(() => filtered.value.slice(page.value * size.value, (page.value + 1) * size.value));
const graphNodes = computed(() => {
  const nodes = new Map<number, Branch>();
  for (let item of visible.value) {
    nodes.set(item.id, item);
    while (item.parent >= 0 && !nodes.has(item.parent)) {
      item = props.rows[item.parent]!;
      nodes.set(item.id, item);
    }
  }
  return [...nodes.values()].sort((a, b) => a.id - b.id).slice(0, 320);
});
const glyph = { object: '{ }', array: '[ ]', string: 'Aa', number: '12', boolean: '✓', null: '–' };
const card = 176,
  column = 216,
  line = 50;
const places = computed(() => new Map(graphNodes.value.map((r, i) => [r.id, { x: r.depth * column + 12, y: i * line + 12 }])));
const width = computed(() => Math.max(1, ...graphNodes.value.map((r) => r.depth + 1)) * column);
const height = computed(() => graphNodes.value.length * line + 16);
const pos = (r: Branch) => places.value.get(r.id)!;
/** From the right edge of a parent to the left edge of its child, which is always further down. */
function edge(r: Branch) {
  const from = pos(props.rows[r.parent]!),
    to = pos(r);
  return `M${from.x + card} ${from.y + 18}h12q8 0 8 8V${to.y + 10}q0 8 8 8h${column - card - 28}`;
}
function fit() {
  if (canvas.value)
    zoom.value = Math.max(0.08, Math.min(1, canvas.value.clientWidth / width.value, canvas.value.clientHeight / height.value));
}
let drag: { x: number; y: number } | undefined;
function start(e: PointerEvent) {
  if ((e.target as Element).closest('button')) return;
  drag = { x: e.clientX + canvas.value!.scrollLeft, y: e.clientY + canvas.value!.scrollTop };
  canvas.value!.setPointerCapture(e.pointerId);
}
function pan(e: PointerEvent) {
  if (drag) canvas.value?.scrollTo(drag.x - e.clientX, drag.y - e.clientY);
}
function select(r: Branch) {
  selected.value = r.id;
  editing.value = false;
  emit('reveal', r);
}
function copySelection(event: Event) {
  const select = event.target as HTMLSelectElement;
  const item = row.value;
  if (!item) return;
  const selected = [item.key, value.value, pointer.value, path(props.rows, item, true)][select.selectedIndex - 1];
  if (selected !== undefined) emit('copy', selected);
  select.selectedIndex = 0;
}
function toggle(r: Branch) {
  if (!changes.value.delete(r.id)) changes.value.add(r.id);
}
function edit() {
  const r = row.value;
  if (!r) return;
  key.value = r.key;
  draft.value = value.value;
  editing.value = true;
  error.value = '';
}
function apply() {
  const r = row.value;
  if (!r) return;
  try {
    parse(draft.value);
    const text =
      (r.keyStart >= 0 && key.value !== r.key
        ? props.source.slice(0, r.keyStart) + JSON.stringify(key.value) + ': '
        : props.source.slice(0, r.start)) +
      draft.value +
      props.source.slice(r.end);
    parse(text);
    emit('edit', text);
    editing.value = false;
  } catch (e) {
    error.value = String(e);
  }
}
watch(
  () => props.source,
  () => {
    selected.value = 0;
    changes.value.clear();
    editing.value = false;
    page.value = 0;
  },
);
watch([search, kind, depth, () => props.graph], () => {
  page.value = 0;
  changes.value.clear();
});
watch(filtered, () => {
  if (page.value * size.value >= filtered.value.length) page.value = 0;
});
</script>
<template>
  <div class="explore">
    <div class="bar">
      <input v-model="search" class="wide" type="search" aria-label="Search keys and values" placeholder="Find key or value" />
      <select v-model="kind" aria-label="Filter by type">
        <option v-for="k in ['All', 'object', 'array', 'number', 'string', 'boolean', 'null']" :key="k">{{ k }}</option>
      </select>
      <select v-model.number="depth" aria-label="Expand to depth">
        <option :value="0">Collapse all</option>
        <option v-for="d in 6" :key="d" :value="d">Depth {{ d }}</option>
        <option :value="257">Expand all</option>
      </select>
      <div v-if="graph" class="seg">
        <button aria-label="Zoom out" title="Zoom out" @click="zoom = Math.max(0.08, zoom / 1.2)">
          <AppIcon name="minus" :size="14" /></button
        ><button :title="Math.round(zoom * 100) + '%'" @click="fit">Fit</button
        ><button aria-label="Zoom in" title="Zoom in" @click="zoom = Math.min(3, zoom * 1.2)">
          <AppIcon name="plus" :size="14" />
        </button>
      </div>
    </div>
    <div class="crumb">
      <button v-for="item in crumbs" :key="item.id" @click="select(item)">{{ item.key || '""' }}</button>
    </div>
    <div v-if="!filtered.length" class="bar none">No matching values</div>
    <div
      v-if="graph"
      ref="canvas"
      class="surface graph"
      @pointerdown="start"
      @pointermove="pan"
      @lostpointercapture="drag = undefined"
    >
      <div :style="{ width: width * zoom + 'px', height: height * zoom + 'px', overflow: 'hidden' }">
        <div
          :style="{
            width: width + 'px',
            height: height + 'px',
            position: 'relative',
            transform: 'scale(' + zoom + ')',
            transformOrigin: '0 0',
          }"
        >
          <svg :width="width" :height="height" aria-hidden="true">
            <template v-for="item in graphNodes" :key="item.id">
              <path v-if="item.parent >= 0" :d="edge(item)" :class="{ lit: item.id === selected }" fill="none" />
            </template>
          </svg>
          <div
            v-for="item in graphNodes"
            :key="item.id"
            class="node"
            :class="{ chosen: item.id === selected, hit: search && matches(item) }"
            :style="{ left: pos(item).x + 'px', top: pos(item).y + 'px' }"
          >
            <button :aria-pressed="item.id === selected" :title="item.key + ' · ' + item.preview" @click="select(item)">
              <i :class="item.kind" aria-hidden="true">{{ glyph[item.kind] }}</i><span
                ><b>{{ item.key }}</b> · {{ item.preview }}</span
              >
            </button>
            <button
              v-if="item.count"
              class="fold"
              :aria-expanded="open(item)"
              :aria-label="'Toggle ' + item.key"
              @click="toggle(item)"
            >
              <AppIcon :name="open(item) ? 'minus' : 'plus'" :size="13" />
            </button>
          </div>
        </div>
      </div>
    </div>
    <div v-else class="surface">
      <div
        v-for="item in visible"
        :key="item.id"
        class="twig"
        :class="{ hit: search && matches(item) }"
        :style="{ '--deep': Math.min(item.depth, 10) }"
      >
        <button
          v-if="item.count"
          class="fold"
          :aria-expanded="open(item)"
          :aria-label="'Toggle ' + item.key"
          @click="toggle(item)"
        >
          <AppIcon name="chevron" :size="13" /></button
        ><span v-else class="spacer" />
        <button :aria-pressed="item.id === selected" @click="select(item)">
          <i :class="item.kind" aria-hidden="true">{{ glyph[item.kind] }}</i>
          <b>{{ item.key || '""' }}</b>
          <span :class="item.kind">{{ item.count ? item.kind + ' · ' + item.count : item.preview }}</span><small
            v-if="item.duplicate"
            >Repeated</small
          >
        </button>
      </div>
    </div>
    <div v-if="filtered.length > size" class="bar">
      <button :disabled="!page" @click="page--">Previous</button>{{ page + 1 }} / {{ Math.ceil(filtered.length / size)
      }}<button :disabled="(page + 1) * size >= filtered.length" @click="page++">Next</button>
    </div>
    <div v-if="graph && graphNodes.length === 320" class="bar">Showing 320 nodes and ancestors. Narrow the search.</div>
    <div v-if="row" class="bar tools">
      <template v-if="editing">
        <input v-if="row.keyStart >= 0" v-model="key" aria-label="Property name" />
        <textarea v-model="draft" aria-label="JSON value" rows="3" />
        <button class="accent" @click="apply">Apply edit</button><button @click="editing = false">Cancel</button
        ><span role="alert">{{ error }}</span>
      </template>
      <template v-else>
        <i :class="row.kind" aria-hidden="true">{{ glyph[row.kind] }}</i><span>{{ row.kind }}</span
        ><button @click="select(row)"><AppIcon name="search" :size="14" />Reveal</button
        ><button @click="edit"><AppIcon name="pen" :size="14" />Edit</button>
        <select aria-label="Copy selected data" @change="copySelection">
          <option disabled selected>Copy…</option>
          <option>Key</option>
          <option>Value / subtree</option>
          <option>JSON Pointer</option>
          <option>JSONPath</option>
        </select>
        <button @click="emit('scope', row.id, 'Compare')"><AppIcon name="compare" :size="14" />Compare selection</button>
        <button @click="emit('scope', row.id, 'Generate Code')"><AppIcon name="code" :size="14" />Generate from selection</button>
      </template>
    </div>
  </div>
</template>
<style scoped>
.explore {
  display: flex;
  flex-direction: column;
  min-height: 0;
  flex: 1;
}
.wide {
  flex: 1 1 130px;
}
.surface {
  flex: 1;
  overflow: auto;
  min-height: 120px;
  padding: 6px;
}
.none {
  color: var(--muted);
  padding: 12px;
}
.crumb {
  display: flex;
  align-items: center;
  overflow: auto;
  flex: none;
  color: var(--muted);
  border-block: 1px solid var(--line);
  padding: 2px 6px;
}
.crumb button {
  max-width: 14em;
  flex: none;
  min-height: 24px;
  padding: 2px 6px;
}
.crumb button:last-child {
  color: var(--ink);
}
.crumb button + button::before {
  content: '›';
  margin-right: 7px;
  color: var(--faint);
}
.node button,
.twig button,
.crumb button {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  min-width: 0;
}
/* The kind of a value, as a small sign with its own colour. */
i {
  --kind: var(--muted);
  flex: none;
  display: inline-grid;
  place-items: center;
  width: 24px;
  height: 18px;
  border-radius: 5px;
  font:
    600 10px/1 ui-monospace,
    monospace;
  color: var(--kind);
  background: color-mix(in srgb, var(--kind) 13%, transparent);
}
i.object {
  --kind: light-dark(#255995, #96c8ff);
}
i.array {
  --kind: light-dark(#0f6e78, #7fdbe6);
}
i.string {
  --kind: var(--action);
}
i.number {
  --kind: var(--warn);
}
i.boolean {
  --kind: light-dark(#7934a2, #d2acff);
}
.fold {
  flex: none;
  color: var(--muted);
}
.twig {
  --step: 18px;
  display: flex;
  align-items: center;
  border-radius: 7px;
  padding-left: calc(var(--deep) * var(--step));
  background: repeating-linear-gradient(to right, transparent 0 11px, var(--line) 11px 12px, transparent 12px var(--step)) 0 0 /
    calc(var(--deep) * var(--step)) 100% no-repeat;
  font:
    12.5px ui-monospace,
    SFMono-Regular,
    Menlo,
    monospace;
}
.twig button {
  min-height: 27px;
}
.twig .fold {
  padding: 4px 5px;
}
.twig .fold svg {
  transition: transform var(--fast) var(--ease);
}
.twig .fold[aria-expanded='true'] svg {
  transform: rotate(90deg);
}
.twig button:last-child {
  flex: 1;
  justify-content: flex-start;
  gap: 8px;
  padding-inline: 5px 10px;
}
.twig b,
.node b {
  font-weight: 600;
}
.twig button span {
  overflow: hidden;
  text-overflow: ellipsis;
  color: var(--muted);
}
.twig button .string {
  color: var(--action);
}
.twig button .number {
  color: var(--warn);
}
.twig button .boolean {
  color: light-dark(#7934a2, #d2acff);
}
.twig small {
  color: var(--warn);
}
.spacer {
  width: 24px;
  flex: none;
}
.graph {
  cursor: grab;
  padding: 0;
  background: radial-gradient(color-mix(in srgb, var(--line-strong) 32%, transparent) 1px, transparent 1px) 0 0/18px 18px
    color-mix(in srgb, var(--canvas) 60%, var(--panel));
  touch-action: none;
}
.graph:active {
  cursor: grabbing;
}
path {
  stroke: color-mix(in srgb, var(--line-strong) 65%, transparent);
  stroke-width: 1.4;
}
path.lit {
  stroke: var(--action);
  stroke-width: 2;
}
.node {
  position: absolute;
  width: 176px;
  height: 36px;
  display: flex;
  align-items: center;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 10px;
  box-shadow: var(--shadow-1);
  padding: 2px;
}
.node:hover {
  border-color: var(--line-strong);
}
.node button {
  background: transparent;
}
.node button:first-child {
  flex: 1;
  justify-content: flex-start;
  gap: 7px;
  padding-inline: 5px;
}
.node button span {
  overflow: hidden;
  text-overflow: ellipsis;
  color: var(--muted);
}
.node b {
  color: var(--ink);
}
.node .fold {
  min-height: 22px;
  width: 22px;
  padding: 0;
  margin-right: 3px;
}
.node.chosen,
.node.chosen button[aria-pressed='true']:first-child {
  background: var(--tint);
}
.node.chosen {
  border-color: var(--action);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--action) 16%, transparent);
}
.tools {
  border-top: 1px solid var(--line);
  max-height: 160px;
  overflow: auto;
  flex: none;
}
.hit {
  background-color: var(--warn-tint);
}
.tools textarea {
  flex: 1 1 200px;
}
</style>
