<script setup lang="ts">
/** Marks tables on the page, moves their column and row lines and shows every cell before it is exported. */
import { computed, onUnmounted, reactive, ref, shallowRef, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { FoundTable } from '@/bindings/FoundTable';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { PdfInfo } from '@/bindings/PdfInfo';
import type { Session } from '@/bindings/Session';
import type { TableArea } from '@/bindings/TableArea';
import type { TableCell } from '@/bindings/TableCell';
import AppIcon from '@/components/AppIcon.vue';
import AreaBox from '@/components/AreaBox.vue';
import FileList from '@/components/FileList.vue';
import ResultPanel from '@/components/ResultPanel.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import TileSurface from '@/components/TileSurface.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import ToolField from '@/components/ToolField.vue';
import { call } from '@/lib/bridge';
import { plural } from '@/lib/format';
import { sourceReady } from '@/lib/job';
import { tableFromPdf } from '@/lib/data';
import {
  dropJob,
  ended,
  finished,
  firstValues,
  jobs,
  openReviewedTable,
  report,
  running,
  settings,
  track,
  underWay,
  unsaved,
} from '@/lib/store';
import { addLine, moveLine, putLine, type Lines } from '@/lib/tables';
import { forget } from '@/lib/tiles';
import { tableFields, tableOptions, type Values } from '@/lib/tools';
const props = defineProps<{ id: string; files: OpenedFile[] }>();
const files = ref<OpenedFile[]>(props.files.slice(0, 1)),
  session = shallowRef<Session | null>(null),
  page = ref(0),
  values = reactive<Values>({ ...firstValues(tableFields), values: true, review: true }),
  areas = ref<TableArea[]>([]),
  found = shallowRef<FoundTable[]>([]),
  /** Areas are sent only after somebody changed them, so that nothing is lost by just looking. */
  changed = ref(false),
  chosen = ref(-1),
  /** Which lines can be moved. Both at once would hide the page. */
  lines = ref<Lines>('columns'),
  shown = ref(0),
  busy = ref(''),
  readFailed = ref(false),
  job = ref(''),
  pane = ref<HTMLElement | null>(null);
const file = computed(() => files.value.find((f) => f.handle && !f.error)),
  pages = computed(() => (session.value?.info as PdfInfo | undefined)?.pages ?? []),
  size = computed(() => pages.value[page.value] ?? { width: 600, height: 800 }),
  here = computed(() => areas.value.map((area, i) => ({ area, i })).filter((x) => x.area.page === page.value)),
  table = computed(() => found.value[shown.value]),
  doubts = computed(() => table.value?.cells.filter((c) => c.doubt).length ?? 0);
const saved = computed(() => {
  const s = job.value ? jobs.get(job.value) : undefined;
  return !!s && ended(s.state) && s.items.flatMap((i) => i.outputs).some((o) => o.saved);
});
unsaved.set(props.id, () => changed.value && !saved.value);
running.set(props.id, () => underWay(job.value));
function toStudio() {
  const found = table.value;
  const source = file.value;
  if (!found || !source || busy.value || !sourceReady(source)) return;
  openReviewedTable(tableFromPdf(found, source.name), source);
}
const MOST = 200;
/** Cells by row; those covered by a merged one are not in the list. */
const rows = computed(() => {
  const out: TableCell[][] = Array.from({ length: Math.min(table.value?.rows ?? 0, MOST) }, () => []);
  for (const c of table.value?.cells ?? []) out[c.row]?.push(c);
  return out.map((r) => r.sort((a, b) => a.column - b.column));
});

const room = ref(800),
  zoom = computed(() => Math.min(2, Math.max(0.3, (room.value - 40) / size.value.width)));
const sizes = new ResizeObserver((e) => {
  const w = e[0]?.contentRect.width;
  if (w) room.value = w;
});
// What is changed on the right is always an area of the page that is shown.
watch(page, (p) => {
  if (areas.value[chosen.value]?.page !== p) chosen.value = areas.value.findIndex((a) => a.page === p);
});
watch(pane, (p) => {
  sizes.disconnect();
  if (p) sizes.observe(p);
});

let gone = false,
  turn = 0,
  timer = 0;
const options = () => ({
  ...tableOptions(values),
  areas: changed.value ? [...areas.value].sort((a, b) => a.page - b.page || a.area.y - b.area.y) : [],
});
async function read() {
  if (!file.value) return;
  window.clearTimeout(timer);
  readFailed.value = false;
  const mine = ++turn;
  if (changed.value && !areas.value.length) {
    found.value = [];
    busy.value = '';
    return;
  }
  busy.value = 'Reading the tables';
  try {
    if (!sourceReady(file.value)) {
      found.value = [];
      readFailed.value = true;
      return;
    }
    const t = await call('tables', { handle: file.value.handle, options: options() });
    if (mine !== turn || gone) return;
    found.value = t;
    shown.value = Math.min(shown.value, Math.max(0, t.length - 1));
    if (!changed.value) {
      areas.value = t.flatMap((x) => x.parts);
      chosen.value = areas.value.length ? 0 : -1;
      page.value = areas.value[0]?.page ?? 0;
    } else {
      // Columns and rows that were found in a new area become lines that can be moved.
      for (const p of t.flatMap((x) => x.parts)) {
        const own = areas.value.find((a) => a.page === p.page && over(a.area, p.area));
        if (!own) continue;
        if (!own.columns?.length) own.columns = within(own.area, 'columns', p.columns);
        if (!own.rows?.length) own.rows = within(own.area, 'rows', p.rows);
      }
    }
  } catch (e) {
    if (mine !== turn || gone) return;
    found.value = [];
    readFailed.value = true;
    report(e);
  } finally {
    if (mine === turn) busy.value = '';
  }
}
const within = (a: Area, of: Lines, v: number[] = []) =>
  v.filter((x) => (of === 'columns' ? x > a.x + 2 && x < a.x + a.w - 2 : x > a.y + 2 && x < a.y + a.h - 2));
const over = (a: Area, b: Area) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
const near = (a: Area, b: Area) => Math.abs(a.x - b.x) < 2 && Math.abs(a.y - b.y) < 2 && Math.abs(a.w - b.w) < 2;
// An earlier read can finish before the next one starts or while a line is still moving.
function invalidate() {
  turn++;
  changed.value = true;
  readFailed.value = false;
  busy.value = 'Reading the tables';
  window.clearTimeout(timer);
}
function soon() {
  invalidate();
  timer = window.setTimeout(() => void read(), 350);
}
async function begin() {
  if (!file.value || busy.value || !sourceReady(file.value)) return;
  busy.value = 'Opening';
  try {
    const s = await call('open', { handle: file.value.handle });
    if (gone) {
      void call('close', { session: s.session }).catch(() => undefined);
      return;
    }
    session.value = s;
    await read();
  } catch (e) {
    report(e);
    busy.value = '';
  }
}
watch(
  () => tableFields.map((f) => values[f.key]),
  () => session.value && void read(),
);

function choose(i: number) {
  chosen.value = i;
  const a = areas.value[i];
  const t = a ? found.value.findIndex((f) => f.parts.some((p) => p.page === a.page && near(p.area, a.area))) : -1;
  if (t >= 0) shown.value = t;
}
function show(i: number) {
  shown.value = i;
  const p = found.value[i]?.parts[0];
  if (!p) return;
  page.value = p.page;
  chosen.value = areas.value.findIndex((a) => a.page === p.page && near(a.area, p.area));
}
function resize(i: number, area: Area) {
  const a = areas.value[i];
  if (!a) return;
  const dx = Math.abs(area.w - a.area.w) < 0.01 ? area.x - a.area.x : 0,
    dy = Math.abs(area.h - a.area.h) < 0.01 ? area.y - a.area.y : 0,
    grown = area.h > a.area.h + 0.01;
  // Lines keep their place on the page, unless the whole area was moved. Rows of a higher area are found again.
  a.columns = within(
    area,
    'columns',
    a.columns?.map((x) => x + dx),
  );
  a.rows = grown
    ? []
    : within(
        area,
        'rows',
        a.rows?.map((y) => y + dy),
      );
  a.area = area;
  invalidate();
}
function add(area?: Area) {
  const { width: w, height: h } = size.value;
  areas.value.push({ page: page.value, area: area ?? { x: w * 0.1, y: h * 0.1, w: w * 0.8, h: h * 0.3 }, columns: [], rows: [] });
  chosen.value = areas.value.length - 1;
  soon();
}
function remove(i: number) {
  areas.value.splice(i, 1);
  chosen.value = -1;
  soon();
}
function split() {
  const a = areas.value[chosen.value];
  if (!a) return;
  a[lines.value] = addLine(a, lines.value);
  soon();
}
/** A new line where the page was double-clicked. */
function put(e: MouseEvent, i: number) {
  const a = areas.value[i],
    r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  if (!a) return;
  const of = lines.value;
  const at = of === 'columns' ? a.area.x + (e.clientX - r.left) / zoom.value : a.area.y + (e.clientY - r.top) / zoom.value;
  a[of] = putLine(a, of, at);
  soon();
}
function join(i: number, k: number) {
  areas.value[i]?.[lines.value]?.splice(k, 1);
  soon();
}
function slide(i: number, k: number, to: number) {
  const a = areas.value[i];
  if (!a) return;
  a[lines.value] = moveLine(a, lines.value, k, to);
  invalidate();
}
/** Areas in the order they are read, which is the order they are joined in. */
const first = computed(() => {
  const a = areas.value[chosen.value];
  return !a || !areas.value.some((b) => b.page < a.page || (b.page === a.page && b.area.y < a.area.y));
});
function follow(on: boolean) {
  const a = areas.value[chosen.value];
  if (!a) return;
  a.follows = on;
  soon();
}
function drag(e: PointerEvent, i: number, k: number) {
  if (e.button !== 0) return;
  e.preventDefault();
  e.stopPropagation();
  const el = e.currentTarget as HTMLElement,
    of = lines.value,
    from = areas.value[i]?.[of]?.[k] ?? 0,
    [x, y] = [e.clientX, e.clientY];
  el.focus({ preventScroll: true });
  el.setPointerCapture(e.pointerId);
  const move = (m: PointerEvent) => slide(i, k, from + (of === 'columns' ? m.clientX - x : m.clientY - y) / zoom.value);
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
    soon();
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}
function key(e: KeyboardEvent, i: number, k: number) {
  const of = lines.value;
  const keys = of === 'columns' ? ['ArrowLeft', 'ArrowRight'] : ['ArrowUp', 'ArrowDown'];
  const by = [-1, 1][keys.indexOf(e.key)];
  if (by) slide(i, k, (areas.value[i]?.[of]?.[k] ?? 0) + by * (e.shiftKey ? 10 : 1));
  else if (e.key === 'Delete' || e.key === 'Backspace') {
    join(i, k);
    pane.value?.focus();
  } else return;
  e.preventDefault();
  e.stopPropagation();
  soon();
}
/** A new area drawn on an empty part of the page. */
const drawn = ref<Area | null>(null);
function draw(e: PointerEvent) {
  if (e.button !== 0 || e.target !== e.currentTarget) return;
  const el = e.currentTarget as HTMLElement,
    r = el.getBoundingClientRect(),
    at = (m: PointerEvent) => ({
      x: Math.min(size.value.width, Math.max(0, (m.clientX - r.left) / zoom.value)),
      y: Math.min(size.value.height, Math.max(0, (m.clientY - r.top) / zoom.value)),
    }),
    a = at(e);
  el.setPointerCapture(e.pointerId);
  const move = (m: PointerEvent) => {
    const b = at(m);
    drawn.value = { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y) };
  };
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
    if (drawn.value && drawn.value.w > 12 && drawn.value.h > 8) add(drawn.value);
    else chosen.value = -1;
    drawn.value = null;
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}

async function save(kind: 'xlsx' | 'csv') {
  if (!file.value || busy.value || !found.value.length || !sourceReady(file.value)) return;
  busy.value = 'Starting';
  const tables = options();
  try {
    const id = await call('start', {
      request: {
        schema: 1,
        inputs: [{ handle: file.value.handle, revision: file.value.revision }],
        steps: [kind === 'xlsx' ? { op: 'pdf-to-xlsx', tables } : { op: 'pdf-to-csv', tables: { ...tables, values: false } }],
        pattern: kind === 'xlsx' ? '{stem}.xlsx' : '{stem}-{part}.csv',
        resource: settings.resource,
      },
    });
    await track(id);
    job.value = id;
    void finished(id).catch(report);
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}
function back() {
  if (job.value) void dropJob(job.value);
  job.value = '';
}
onUnmounted(() => {
  gone = true;
  window.clearTimeout(timer);
  sizes.disconnect();
  back();
  const s = session.value;
  if (s) {
    forget(s.session);
    void call('close', { session: s.session }).catch(() => undefined);
  }
});
</script>
<template>
  <div v-if="!session" class="pick">
    <div class="work">
      <header>
        <h1>Choose tables in a PDF</h1>
        <p class="muted">Mark tables, move column and row lines and check the cells before you export them</p>
      </header>
      <FileList v-model="files" :kinds="['pdf']" />
    </div>
    <aside class="inspector scroll" aria-label="Settings">
      <form class="stack form" @submit.prevent="begin">
        <ToolField v-for="f in tableFields" :key="f.key" v-model="values[f.key]!" :field="f" />
        <button type="submit" class="btn primary big wide" :disabled="!file || !!busy">Find tables</button>
        <p class="hint centre">{{ file ? 'Runs on this computer. Your original stays unchanged.' : 'Add a file to begin' }}</p>
      </form>
    </aside>
  </div>
  <div v-else class="tables">
    <div class="main">
      <div ref="pane" class="pane scroll" tabindex="0" role="region" aria-label="Page">
        <TileSurface
          :key="page"
          :session="session.session"
          :version="session.version"
          :page="page"
          :width="size.width"
          :height="size.height"
          :zoom="zoom"
          :root="pane"
          :label="`Page ${page + 1}`"
          ><div class="draw" @pointerdown="draw">
            <AreaBox
              v-for="{ area: a, i } in here"
              :key="i"
              :area="a.area"
              :zoom="zoom"
              :max-w="size.width"
              :max-h="size.height"
              :label="`Table area ${i + 1}`"
              :selected="i === chosen"
              :fixed="i !== chosen"
              :min="12"
              @pick="choose(i)"
              @focusin="choose(i)"
              @change="(n) => resize(i, n)"
              @done="soon"
              @dblclick="i === chosen && put($event, i)"
              ><template v-if="lines === 'rows' && i === chosen"
                ><span
                  v-for="(y, k) in a.rows"
                  :key="k"
                  class="line across"
                  role="slider"
                  tabindex="0"
                  aria-orientation="vertical"
                  :aria-label="`Row line ${k + 1} of table area ${i + 1}. Arrow keys move it, Delete removes it`"
                  :aria-valuenow="Math.round(y)"
                  :aria-valuemin="Math.round(a.area.y)"
                  :aria-valuemax="Math.round(a.area.y + a.area.h)"
                  :style="{ top: `${(y - a.area.y) * zoom}px` }"
                  @pointerdown="drag($event, i, k)"
                  @keydown="key($event, i, k)"
                  @dblclick.stop="join(i, k)" /></template
              ><span
                v-for="(x, k) in lines === 'columns' ? a.columns : []"
                :key="k"
                class="line"
                role="slider"
                tabindex="0"
                aria-orientation="horizontal"
                :aria-label="`Column line ${k + 1} of table area ${i + 1}. Arrow keys move it, Delete removes it`"
                :aria-valuenow="Math.round(x)"
                :aria-valuemin="Math.round(a.area.x)"
                :aria-valuemax="Math.round(a.area.x + a.area.w)"
                :style="{ left: `${(x - a.area.x) * zoom}px` }"
                @pointerdown="drag($event, i, k)"
                @keydown="key($event, i, k)"
                @dblclick.stop="join(i, k)"
            /></AreaBox>
            <i
              v-if="drawn"
              class="new"
              :style="{
                left: `${drawn.x * zoom}px`,
                top: `${drawn.y * zoom}px`,
                width: `${drawn.w * zoom}px`,
                height: `${drawn.h * zoom}px`,
              }"
            /></div
        ></TileSurface>
      </div>
      <section class="preview scroll" tabindex="0" aria-label="Cells of the table">
        <div v-if="readFailed" class="none">
          <p role="status">Could not read the tables. Check the marked areas and try again.</p>
          <button type="button" class="btn" @click="read">Read tables again</button>
        </div>
        <p v-else-if="!table" class="muted none">
          {{ busy ? `${busy}…` : 'No table was found. Draw a frame around one on the page, or use Mark a table.' }}
        </p>
        <table v-else>
          <tbody>
            <tr v-for="(r, i) in rows" :key="i">
              <th scope="row">{{ i + 1 }}</th>
              <td
                v-for="c in r"
                :key="c.column"
                :rowspan="c.down"
                :colspan="c.across"
                :class="{ value: c.value !== null, doubt: c.doubt }"
                :title="c.doubt || undefined"
              >
                {{ c.text }}<AppIcon v-if="c.doubt" name="warning" :size="14" /><span v-if="c.doubt" class="sr"
                  >Check: {{ c.doubt }}</span
                >
              </td>
            </tr>
          </tbody>
        </table>
        <p v-if="(table?.rows ?? 0) > MOST" class="hint none">{{ table!.rows - MOST }} more rows are exported but not shown.</p>
      </section>
    </div>
    <aside class="inspector scroll" aria-label="Tables">
      <ResultPanel v-if="job" :job="job" @again="back" />
      <div v-else class="stack form">
        <div class="row pager">
          <button
            type="button"
            class="icon-btn"
            aria-label="Previous page"
            title="Previous page"
            :disabled="page === 0"
            @click="page--"
          >
            <AppIcon name="left" /></button
          ><strong class="num grow">Page {{ page + 1 }} of {{ pages.length }}</strong
          ><button
            type="button"
            class="icon-btn"
            aria-label="Next page"
            title="Next page"
            :disabled="page + 1 >= pages.length"
            @click="page++"
          >
            <AppIcon name="chevron" />
          </button>
        </div>
        <SegmentedControl
          v-model="lines"
          label="Lines to change"
          :options="[
            { value: 'columns', label: 'Columns' },
            { value: 'rows', label: 'Rows' },
          ]"
        />
        <div class="acts">
          <button type="button" class="btn" @click="add()"><AppIcon name="plus" :size="18" />Mark a table</button>
          <button type="button" class="btn" :disabled="chosen < 0" @click="split">
            <AppIcon :name="lines === 'columns' ? 'spread-x' : 'spread-y'" :size="18" />{{
              lines === 'columns' ? 'Add a column line' : 'Add a row line'
            }}
          </button>
          <button type="button" class="btn" :disabled="chosen < 0" @click="remove(chosen)">
            <AppIcon name="trash" :size="18" />Remove this area
          </button>
        </div>
        <ToggleSwitch
          v-if="!first"
          :model-value="areas[chosen]?.follows === true"
          label="Goes on with the table before it"
          hint="For the chosen area"
          @update:model-value="follow"
        />
        <p class="hint">
          Drag on the page to mark a table. Drag a line to move it. Double-click a line to remove it, or a free place in the area
          to add one.
        </p>
        <label v-if="found.length" class="field"
          ><span class="label">Table shown below</span
          ><select class="select" :value="shown" @change="show(Number(($event.target as HTMLSelectElement).value))">
            <option v-for="(t, i) in found" :key="i" :value="i">
              {{ t.name }}, {{ plural(t.rows, 'row') }}{{ t.parts.length > 1 ? `, over ${t.parts.length} parts` : '' }}
            </option>
          </select></label
        >
        <p role="status" class="muted">
          {{ busy ? `${busy}…` : table ? (doubts ? `${plural(doubts, 'cell')} to check` : 'No unclear cells') : '' }}
        </p>
        <div v-for="t in table?.notes ?? []" :key="t" class="note warn"><AppIcon name="warning" :size="18" />{{ t }}</div>
        <ToolField v-for="f in tableFields" :key="f.key" v-model="values[f.key]!" :field="f" />
        <button type="button" class="btn primary big wide" :disabled="!!busy || !found.length" @click="save('xlsx')">
          Create Excel file
        </button>
        <button type="button" class="btn wide" :disabled="!!busy || !found.length" @click="save('csv')">Create CSV</button>
        <button type="button" class="btn wide" :disabled="!!busy || !table" @click="toStudio">Open in Data Studio</button>
      </div>
    </aside>
  </div>
</template>
<style scoped>
.pick,
.tables {
  height: 100%;
  display: grid;
  grid-template-columns: minmax(0, 1fr) 320px;
}
.work {
  display: flex;
  flex-direction: column;
  gap: 20px;
  min-height: 0;
  padding: 28px 32px 32px;
}
header {
  display: grid;
  gap: 4px;
}
.inspector {
  padding: 28px 20px;
  background: var(--panel);
  border-left: 1px solid var(--line);
}
.form {
  gap: 18px;
}
.centre,
.pager {
  text-align: center;
}
.main {
  display: grid;
  grid-template-rows: minmax(0, 3fr) minmax(0, 2fr);
  min-height: 0;
}
.pane {
  padding: 20px;
  background: var(--stage);
}
.draw {
  position: absolute;
  inset: 0;
  cursor: crosshair;
  touch-action: none;
}
.line {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 13px;
  translate: -50% 0;
  cursor: ew-resize;
  touch-action: none;
}
.line::before {
  content: '';
  position: absolute;
  inset: 0 5.5px;
  background: #1a7fd4;
}
.line:hover::before,
.line:focus-visible::before {
  inset: 0 4.5px;
}
.line.across {
  inset: auto 0;
  width: auto;
  height: 9px;
  translate: 0 -50%;
  cursor: ns-resize;
}
.line.across::before {
  inset: 3.5px 0;
}
.line.across:hover::before,
.line.across:focus-visible::before {
  inset: 2.5px 0;
}
.new {
  position: absolute;
  border: 1.5px dashed #1a7fd4;
  background: rgb(26 127 212 / 0.12);
  pointer-events: none;
}
.preview {
  border-top: 1px solid var(--line);
  background: var(--panel);
}
.none {
  padding: 16px 20px;
}
table {
  border-collapse: collapse;
  font-size: 13px;
}
td,
th {
  padding: 4px 8px;
  border: 1px solid var(--line);
  vertical-align: top;
  max-width: 280px;
}
th {
  color: var(--muted);
  font-weight: 400;
  text-align: right;
}
.value {
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.doubt {
  background: rgb(255 160 40 / 0.22);
}
.doubt :deep(svg) {
  display: inline;
  margin-left: 4px;
  vertical-align: -2px;
}
.acts {
  display: grid;
  gap: 8px;
}
.sr {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip-path: inset(50%);
}
@media (max-width: 1100px) {
  .pick,
  .tables {
    grid-template-columns: minmax(0, 1fr) 288px;
  }
  .work {
    padding: 20px;
  }
  .inspector {
    padding: 20px 16px;
  }
}
</style>
