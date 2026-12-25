<script setup lang="ts">
/** Two PDFs side by side in step or laid over each other, with changed words, numbers, dates and drawings. */
import { computed, nextTick, onUnmounted, reactive, ref, shallowRef, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { ChangeKind } from '@/bindings/ChangeKind';
import type { CompareOptions } from '@/bindings/CompareOptions';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { PageDifference } from '@/bindings/PageDifference';
import type { PdfInfo } from '@/bindings/PdfInfo';
import type { ReportFormat } from '@/bindings/ReportFormat';
import type { Session } from '@/bindings/Session';
import AppIcon from '@/components/AppIcon.vue';
import FileList from '@/components/FileList.vue';
import NumberInput from '@/components/NumberInput.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import SliderField from '@/components/SliderField.vue';
import TileSurface from '@/components/TileSurface.vue';
import { call } from '@/lib/bridge';
import { exportOnce } from '@/lib/candidate';
import { plural, stem } from '@/lib/format';
import { report } from '@/lib/store';
import { forget } from '@/lib/tiles';
const props = defineProps<{ files: OpenedFile[] }>();
const files = ref<OpenedFile[]>(props.files.slice(0, 2)),
  busy = ref(false),
  left = shallowRef<Session | null>(null),
  right = shallowRef<Session | null>(null),
  rows = shallowRef<PageDifference[] | null>(null),
  only = ref(true),
  how = ref<'side' | 'over'>('side'),
  fade = ref(50);
const at = ref(0),
  pane = ref<HTMLElement | null>(null);
const differs = (d: PageDifference) => d.left === null || d.right === null || d.regions.length > 0 || d.changes.length > 0;
const changed = computed(() => rows.value?.filter(differs) ?? []),
  shown = computed(() => (only.value ? changed.value : (rows.value ?? []))),
  now = computed(() => shown.value[at.value]);
const pages = (s: Session | null) => (s?.info as PdfInfo | undefined)?.pages ?? [];

// Size on screen
const room = ref(900),
  grown = ref<number | null>(null),
  fitted = computed(() => {
    const p = pages(left.value)[now.value?.left ?? 0] ?? pages(right.value)[now.value?.right ?? 0];
    return p ? Math.min(1.5, Math.max(0.35, (room.value - 62) / (how.value === 'side' ? 2 : 1) / p.width)) : 1;
  }),
  zoom = computed(() => grown.value ?? fitted.value);
const grow = (k: number) => {
  grown.value = Math.min(6, Math.max(0.2, zoom.value * k));
};
const sizes = new ResizeObserver((e) => {
  const w = e[0]?.contentRect.width;
  if (w) room.value = w + 40;
});
watch(pane, (p) => {
  sizes.disconnect();
  if (p) sizes.observe(p);
});

// What counts as a change
const set = reactive({ tolerance: 24 as number | null, shift: 0.75 as number | null }),
  zones = ref<Area[]>([]),
  drawing = ref(false),
  live = ref<Area | null>(null),
  used = ref('');
const options = (): CompareOptions => ({
  tolerance: Math.min(255, Math.max(0, Math.round(set.tolerance ?? 24))),
  shift: Math.max(0, set.shift ?? 0),
  ignore: zones.value,
});
const stale = computed(() => used.value !== JSON.stringify(options()));
function draw(e: PointerEvent) {
  if (!drawing.value || e.button !== 0) return;
  const el = e.currentTarget as HTMLElement,
    r = el.getBoundingClientRect(),
    spot = (m: PointerEvent) => ({
      x: Math.min(r.width, Math.max(0, m.clientX - r.left)) / zoom.value,
      y: Math.min(r.height, Math.max(0, m.clientY - r.top)) / zoom.value,
    }),
    a = spot(e);
  e.preventDefault();
  el.setPointerCapture(e.pointerId);
  const move = (m: PointerEvent) => {
    const b = spot(m);
    live.value = { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(b.x - a.x), h: Math.abs(b.y - a.y) };
  };
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
    if (live.value && live.value.w > 3 && live.value.h > 3) zones.value = [...zones.value, live.value];
    live.value = null;
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}
/** For the keyboard: the place of the chosen change becomes a zone. */
const spare = (a: Area[]) => {
  zones.value = [...zones.value, ...a.map((r) => ({ x: r.x - 2, y: r.y - 2, w: r.w + 4, h: r.h + 4 }))];
};

let gone = false;
async function run() {
  const [a, b] = files.value;
  if (!a || !b) return;
  busy.value = true;
  try {
    left.value ??= await call('open', { handle: a.handle });
    if (gone) return close();
    right.value ??= await call('open', { handle: b.handle });
    if (gone) return close();
    const o = options(),
      list = await call('compare', { left: a.handle, right: b.handle, options: o });
    used.value = JSON.stringify(o);
    rows.value = list;
    at.value = 0;
    only.value = changed.value.length > 0;
  } catch (e) {
    report(e);
    if (!rows.value) close();
  } finally {
    busy.value = false;
  }
}
function close() {
  for (const s of [left.value, right.value])
    if (s) {
      forget(s.session);
      void call('close', { session: s.session }).catch(() => undefined);
    }
  left.value = right.value = rows.value = null;
  zones.value = [];
}
onUnmounted(() => {
  gone = true;
  sizes.disconnect();
  close();
});
async function save(e: Event) {
  const box = e.target as HTMLSelectElement,
    format = box.value as ReportFormat | '',
    [a, b] = files.value;
  box.value = '';
  if (format && a && b)
    await exportOnce(
      a.handle,
      [{ op: 'compare-report', input: 1, format, options: options() }],
      `${stem(a.name)}-differences.${format}`,
      [b.handle],
    );
}

// Changes on the present page
const words: Record<ChangeKind, string> = { text: 'Text', number: 'Number', date: 'Date' };
const kind = ref<ChangeKind | ''>(''),
  chosen = ref(-1),
  list = computed(() =>
    (now.value?.changes ?? []).map((c, i) => ({ c, i })).filter((x) => !kind.value || x.c.kind === kind.value),
  );
watch(now, () => {
  chosen.value = -1;
});
async function look(i: number) {
  chosen.value = i;
  await nextTick();
  pane.value?.querySelector('.mark.on')?.scrollIntoView({ block: 'center', inline: 'nearest' });
}
const place = (r: Area, pad = 3) => ({
  left: `${r.x * zoom.value - pad}px`,
  top: `${r.y * zoom.value - pad}px`,
  width: `${r.w * zoom.value + pad * 2}px`,
  height: `${r.h * zoom.value + pad * 2}px`,
});
const views = computed(() => {
  const n = now.value;
  if (!n) return [];
  return [
    { s: left.value, p: n.left, name: files.value[0]?.name ?? '', side: 'left' as const },
    { s: right.value, p: n.right, name: files.value[1]?.name ?? '', side: 'right' as const },
  ];
});
/** Both versions of the page exist, so one can lie over the other. */
const both = computed(() => now.value?.left != null && now.value.right != null);
const label = (d: PageDifference) =>
  d.left === null
    ? 'Added'
    : d.right === null
      ? 'Removed'
      : !differs(d)
        ? 'Same'
        : d.changes.length
          ? plural(d.changes.length, 'text change')
          : 'Appearance changed';
</script>
<template>
  <div v-if="!rows" class="pick">
    <header>
      <h1>Compare documents</h1>
      <p class="muted">Add the earlier version first, then the later one.</p>
    </header>
    <FileList v-model="files" :kinds="['pdf']" many ordered title="Add two PDFs" /><button
      type="button"
      class="btn primary big"
      :disabled="busy || files.filter((f) => !f.error).length !== 2"
      @click="run"
    >
      {{ busy ? 'Comparing…' : files.length > 2 ? 'Keep just two files' : 'Compare' }}
    </button>
  </div>
  <div v-else class="compare">
    <aside class="list scroll">
      <div class="stack">
        <h2>{{ changed.length ? `${plural(changed.length, 'page')} changed` : 'No differences found' }}</h2>
        <p v-if="!changed.length" class="muted">Text and appearance match on every page.</p>
        <label v-if="changed.length" class="row"
          ><input v-model="only" type="checkbox" @change="at = 0" />Changed pages only</label
        >
      </div>
      <button v-for="(d, i) in shown" :key="i" type="button" :class="{ on: at === i }" @click="at = i">
        <strong>{{ d.left !== null ? `Page ${d.left + 1}` : `New page ${d.right! + 1}` }}</strong><span class="muted">{{
          label(d)
        }}</span>
      </button>
      <button type="button" class="link" @click="close">Compare other files</button>
    </aside>
    <div class="middle">
      <div class="bar fit-560" role="toolbar" aria-label="View">
        <SegmentedControl
          v-model="how"
          label="View"
          named
          :options="[
            { value: 'side', label: 'Side by side', icon: 'compare' },
            { value: 'over', label: 'Overlay', icon: 'layers' },
          ]"
        />
        <SliderField v-if="how === 'over'" v-model="fade" class="fade" label="Later version" unit="%" />
        <span class="grow" />
        <button type="button" class="icon-btn" aria-label="Zoom out" title="Zoom out" @click="grow(1 / 1.25)">
          <AppIcon name="minus" :size="16" /></button
        ><button type="button" class="link num" title="Fit the window" @click="grown = null">{{ Math.round(zoom * 75) }}%</button
        ><button type="button" class="icon-btn" aria-label="Zoom in" title="Zoom in" @click="grow(1.25)">
          <AppIcon name="plus" :size="16" />
        </button>
      </div>
      <div ref="pane" class="pane scroll" tabindex="0" aria-label="Pages">
        <template v-if="how === 'side' || !both">
          <figure v-for="v in views" :key="v.side">
            <figcaption class="clip" :style="{ maxWidth: `${Math.max(200, 595 * zoom)}px` }">{{ v.name }}</figcaption>
            <TileSurface
              v-if="v.s && v.p !== null"
              :session="v.s.session"
              :version="v.s.version"
              :page="v.p"
              :width="pages(v.s)[v.p]!.width"
              :height="pages(v.s)[v.p]!.height"
              :zoom="zoom"
              :root="pane"
              :label="`${v.name}, page ${v.p + 1}`"
              ><div class="over" :class="{ drawing }" @pointerdown="draw">
                <i v-for="(r, k) in now?.graphics" :key="`g${k}`" class="region" :style="place(r)" />
                <template v-for="{ c, i } in list" :key="`c${i}`"
                  ><i
                    v-for="(r, k) in c[v.side]"
                    :key="k"
                    class="mark"
                    :class="[v.side, { on: chosen === i }]"
                    :style="place(r, 1)"
                /></template>
                <i v-for="(z, k) in zones" :key="`z${k}`" class="zone" :style="place(z, 0)" />
                <i v-if="live" class="zone" :style="place(live, 0)" /></div
            ></TileSurface>
            <div v-else class="none">This page isn’t in this version</div>
          </figure>
        </template>
        <figure v-else class="pile">
          <figcaption>Drag the slider to fade between the versions</figcaption>
          <div>
            <TileSurface
              v-for="v in views"
              :key="v.side"
              :class="v.side"
              :style="v.side === 'right' ? { opacity: fade / 100 } : {}"
              :session="v.s!.session"
              :version="v.s!.version"
              :page="v.p!"
              :width="pages(v.s)[v.p!]!.width"
              :height="pages(v.s)[v.p!]!.height"
              :zoom="zoom"
              :root="pane"
              :label="`${v.name}, page ${v.p! + 1}`"
            />
          </div>
        </figure>
      </div>
    </div>
    <aside class="words scroll stack">
      <h3>Changes on this page</h3>
      <select v-if="now?.changes.length" v-model="kind" class="select" aria-label="Kind of change">
        <option value="">Every kind</option>
        <option v-for="(name, k) in words" :key="k" :value="k">{{ name }}</option>
      </select>
      <ul v-if="list.length">
        <li v-for="{ c, i } in list" :key="i">
          <button type="button" class="change" :class="{ on: chosen === i }" @click="look(i)">
            <span class="hint">{{ words[c.kind] }}</span>
            <del v-if="c.before">{{ c.before }}</del><ins v-if="c.after">{{ c.after }}</ins></button
          ><button v-if="chosen === i" type="button" class="link ignore" @click="spare([...c.left, ...c.right])">
            Ignore this place on all pages
          </button>
        </li>
      </ul>
      <p v-else class="muted">No words changed on this page.</p>
      <p v-if="now?.graphics.length" class="muted">
        {{ plural(now.graphics.length, 'other area') }} {{ now.graphics.length === 1 ? 'looks' : 'look' }} different.
      </p>
      <hr class="rule" />
      <h3>What counts</h3>
      <label class="field"
        ><span class="label">Ignore shifts up to</span><NumberInput v-model="set.shift" unit="pt" :min="0" :max="12" :step="0.25"
      /></label>
      <label class="field"
        ><span class="label">Ignore colour differences up to</span
        ><NumberInput v-model="set.tolerance" :min="0" :max="255" :step="4"
      /></label>
      <button type="button" class="btn" :aria-pressed="drawing" @click="drawing = !drawing">
        {{ drawing ? 'Done with areas' : 'Draw areas to ignore' }}
      </button>
      <p v-if="drawing" class="hint">Drag on a page. An area counts on every page.</p>
      <div v-if="zones.length" class="row">
        <span class="muted grow">{{ plural(zones.length, 'area') }} ignored</span
        ><button type="button" class="link" @click="zones = []">Clear</button>
      </div>
      <button v-if="stale" type="button" class="btn primary" :disabled="busy" @click="run">
        {{ busy ? 'Comparing…' : 'Compare again' }}
      </button>
      <hr class="rule" />
      <select class="select" aria-label="Save a report" @change="save">
        <option value="">Save a report…</option>
        <option value="pdf">PDF with marked pages</option>
        <option value="csv">CSV list</option>
      </select>
      <p class="hint">Always read important documents yourself.</p>
    </aside>
  </div>
</template>
<style scoped>
.pick {
  height: 100%;
  display: flex;
  flex-direction: column;
  gap: 18px;
  padding: 28px 32px;
}
.pick > .btn {
  align-self: flex-end;
}
.compare {
  height: 100%;
  display: grid;
  grid-template-columns: 180px minmax(0, 1fr) 256px;
}
aside {
  padding: 20px 14px;
  background: var(--panel);
}
.list {
  border-right: 1px solid var(--line);
  display: grid;
  gap: 3px;
  align-content: start;
}
.words {
  border-left: 1px solid var(--line);
  padding: 20px;
  gap: 12px;
}
.list > button:not(.link) {
  display: grid;
  text-align: left;
  padding: 8px 10px;
  border-radius: var(--r);
  font-size: 13px;
}
.list > button:not(.link):hover {
  background: var(--sunken);
}
.list .on {
  background: var(--tint) !important;
  color: var(--tint-ink);
}
.list .link {
  margin-top: 14px;
  justify-self: start;
  padding: 0 10px;
}
.list .stack {
  padding: 0 10px 10px;
  gap: 8px;
}
.middle {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  min-width: 0;
}
.bar {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 52px;
  padding: 6px 14px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
}
.fade {
  width: 220px;
}
.pane {
  display: flex;
  gap: 20px;
  padding: 20px;
  background: var(--stage);
  justify-content: safe center;
  align-items: flex-start;
}
.pane:focus-visible {
  outline-offset: -3px;
}
figure {
  display: grid;
  gap: 8px;
  flex: none;
}
figcaption {
  font-size: 13px;
  font-weight: 550;
}
.over {
  position: absolute;
  inset: 0;
}
.over.drawing {
  cursor: crosshair;
  touch-action: none;
}
.over i {
  position: absolute;
  pointer-events: none;
  border-radius: 3px;
}
.region {
  border: 2px solid #d9730d;
  background: rgb(255 160 40 / 0.18);
}
.mark.left {
  background: rgb(214 48 49 / 0.22);
  box-shadow: 0 0 0 1px rgb(180 30 30 / 0.7);
}
.mark.right {
  background: rgb(24 140 90 / 0.22);
  box-shadow: 0 0 0 1px rgb(14 110 70 / 0.7);
}
.mark.on {
  box-shadow: 0 0 0 3px var(--focus);
}
.zone {
  border: 1.5px dashed #555;
  background: repeating-linear-gradient(45deg, rgb(110 110 110 / 0.35) 0 4px, rgb(110 110 110 / 0.12) 4px 9px);
}
.pile > div {
  display: grid;
}
.pile > div > * {
  grid-area: 1 / 1;
}
.none {
  display: grid;
  place-items: center;
  width: 320px;
  height: 420px;
  border: 1.5px dashed var(--line-strong);
  color: var(--muted);
  border-radius: var(--r);
}
.words ul {
  display: grid;
  gap: 6px;
}
.change {
  display: grid;
  gap: 3px;
  width: 100%;
  padding: 8px 10px;
  text-align: left;
  font-size: 13px;
  border-radius: var(--r);
  background: var(--sunken);
  overflow-wrap: anywhere;
}
.ignore {
  margin-top: 6px;
}
.change.on {
  box-shadow: 0 0 0 2px var(--action);
}
del,
ins {
  text-decoration: none;
  max-height: 120px;
  overflow: hidden;
  padding: 1px 5px;
  border-radius: 4px;
}
del {
  background: var(--danger-tint);
  text-decoration: line-through;
}
ins {
  background: var(--tint);
}
</style>
