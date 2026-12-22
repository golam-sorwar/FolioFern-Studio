<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, onUnmounted, provide, reactive, ref, useTemplateRef, watch } from 'vue';
import type { OutlineItem } from '@/bindings/OutlineItem';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import TileSurface from '@/components/TileSurface.vue';
import PageView from '@/editor/PageView.vue';
import PagesGrid from '@/editor/PagesGrid.vue';
import PdfInspector from '@/editor/PdfInspector.vue';
import PresentView from '@/editor/PresentView.vue';
import { createEditor, duplicate, editorKey } from '@/lib/editor';
import { plural } from '@/lib/format';
import type { IconName } from '@/lib/icons';
import { pageList, printPages } from '@/lib/print';
import { hint, typing, useShortcuts, useVisible } from '@/lib/shortcuts';
import { report, unsaved, type Tab } from '@/lib/store';
import type { Mode } from '@/lib/tools';
const props = defineProps<{ tab: Extract<Tab, { kind: 'document' }> }>();
const modes: { id: Mode; label: string; icon: IconName }[] = [
  { id: 'view', label: 'Read', icon: 'book' },
  { id: 'edit', label: 'Edit original', icon: 'pen' },
  { id: 'add', label: 'Add', icon: 'text' },
  { id: 'annotate', label: 'Comment', icon: 'highlight' },
  { id: 'form', label: 'Form', icon: 'form' },
  { id: 'redact', label: 'Redact', icon: 'redact' },
  { id: 'pages', label: 'Pages', icon: 'grid' },
];
const ed = createEditor(props.tab, modes.find((m) => m.id === props.tab.mode)?.id ?? 'view');
provide(editorKey, ed);
unsaved.set(props.tab.id, () => ed.pending.value);
const visible = useVisible(),
  root = useTemplateRef<HTMLElement>('root'),
  rail = useTemplateRef<HTMLElement>('rail');
const GAP = 18,
  PX = 96 / 72,
  zoom = ref(PX),
  fitted = ref<'width' | 'page' | null>('width'),
  view = reactive({ top: 0, h: 800, w: 900 });
const pages = computed(() => ed.info.value.pages),
  facing = ref(false),
  presenting = ref(false);
/** Pages side by side: one, or a facing pair with the cover on its own. */
const rows = computed(() => {
  const n = pages.value.length;
  if (!facing.value) return pages.value.map((_, i) => [i]);
  const out = n ? [[0]] : [];
  for (let i = 1; i < n; i += 2) out.push(i + 1 < n ? [i, i + 1] : [i]);
  return out;
});
const widest = computed(() =>
  Math.max(1, ...rows.value.map((r) => r.reduce((w, i) => w + pages.value[i]!.width, 0) + (r.length - 1) * 6)),
);
/** Place of every page, so only the pages near the window need to exist. */
const places = computed(() => {
  let y = GAP;
  return rows.value.flatMap((r) => {
    const top = y;
    y += Math.max(...r.map((i) => pages.value[i]!.height)) * zoom.value + GAP;
    const [a, b] = r.map((i) => pages.value[i]!.width);
    return b === undefined
      ? [{ top, shift: 0 }]
      : [
          { top, shift: -(a! / 2 + 3) * zoom.value },
          { top, shift: (b / 2 + 3) * zoom.value },
        ];
  });
});
const tops = computed(() => places.value.map((p) => p.top));
const total = computed(
  () => (tops.value.at(-1) ?? 0) + Math.max(0, ...pages.value.slice(-2).map((p) => p.height)) * zoom.value + GAP + 40,
);
/** The left page of a row. */
const head = (i: number) => (i > 0 && tops.value[i] === tops.value[i - 1] ? i - 1 : i);
/** The first page of the row before or after. */
function row(by: 1 | -1) {
  let i = head(ed.current.value) + by;
  while (by > 0 && i < pages.value.length && head(i) !== i) i++;
  return Math.min(pages.value.length - 1, Math.max(0, head(Math.max(0, i))));
}
const seen = computed(() => {
  const out: number[] = [],
    lo = view.top - 500,
    hi = view.top + view.h + 500;
  for (let i = head(find(lo)); i < pages.value.length && tops.value[i]! < hi; i++) out.push(i);
  return out;
});
/** Last page starting at or above a position, by halving. */
function find(y: number) {
  let a = 0,
    b = tops.value.length - 1;
  while (a < b) {
    const m = (a + b + 1) >> 1;
    if (tops.value[m]! <= y) a = m;
    else b = m - 1;
  }
  return a;
}
function scrolled() {
  const r = root.value;
  if (!r) return;
  view.top = r.scrollTop;
  ed.current.value = head(find(r.scrollTop + r.clientHeight * 0.35));
}
function goTo(i: number, y = 0) {
  if (ed.mode.value === 'pages') ed.mode.value = 'view';
  void nextTick(() => root.value?.scrollTo({ top: (tops.value[i] ?? 0) - 12 + y * zoom.value }));
}
ed.goTo = goTo;
function setZoom(z: number) {
  const r = root.value,
    next = Math.min(8, Math.max(0.1, z));
  if (!r) return;
  const i = find(r.scrollTop + r.clientHeight / 2),
    k = (r.scrollTop + r.clientHeight / 2 - tops.value[i]!) / zoom.value;
  zoom.value = next;
  void nextTick(() => {
    r.scrollTop = tops.value[i]! + k * next - r.clientHeight / 2;
  });
}
function fit(how: 'width' | 'page') {
  fitted.value = how;
  const p = pages.value[ed.current.value];
  if (!p) return;
  const w = (view.w - 56) / widest.value;
  setZoom(
    how === 'width'
      ? Math.min(w, PX * 1.6)
      : Math.min((view.w - 56) / (facing.value ? widest.value : p.width), (view.h - 2 * GAP) / p.height),
  );
}
function manual(z: number) {
  fitted.value = null;
  setZoom(z);
}
function wheel(e: WheelEvent) {
  if (!e.ctrlKey && !e.metaKey) return;
  e.preventDefault();
  manual(zoom.value * Math.exp(-e.deltaY * (e.deltaMode ? 0.05 : 0.0025)));
}
let size: ResizeObserver | null = null;
onMounted(() => {
  size = new ResizeObserver(() => {
    const r = root.value;
    if (!r?.clientWidth) return;
    view.w = r.clientWidth;
    view.h = r.clientHeight;
    if (fitted.value) fit(fitted.value);
  });
  if (root.value) size.observe(root.value);
  document.addEventListener('copy', copy);
});
onBeforeUnmount(() => {
  ed.open.value = false;
});
onUnmounted(() => {
  size?.disconnect();
  document.removeEventListener('copy', copy);
});
function copy(e: ClipboardEvent) {
  const s = ed.selected.value;
  if (!visible.value || !s?.text || typing(e.target)) return;
  e.clipboardData?.setData('text/plain', s.text);
  e.preventDefault();
}

// Rail
const railOpen = ref(true),
  side = ref<'pages' | 'outline'>('pages');
const flat = (o: OutlineItem[], depth = 0): { item: OutlineItem; depth: number }[] =>
  o.flatMap((item) => [{ item, depth }, ...flat(item.children, depth + 1)]);
const outline = computed(() => flat(ed.info.value.outline)),
  naming = ref('');
const plainOutline = () => JSON.parse(JSON.stringify(ed.info.value.outline)) as OutlineItem[];
async function bookmark() {
  const t = naming.value.trim();
  if (!t) return;
  if (await ed.edit({ op: 'set-outline', items: [...plainOutline(), { title: t, page: ed.current.value, children: [] }] }))
    naming.value = '';
}
function unmark(at: number) {
  let n = -1;
  const cut = (l: OutlineItem[]): OutlineItem[] =>
    l.flatMap((o) => {
      n++;
      const gone = n === at,
        children = cut(o.children);
      return gone ? children : [{ ...o, children }];
    });
  void ed.edit({ op: 'set-outline', items: cut(plainOutline()) });
}
watch(ed.current, (i) => {
  const el = rail.value?.children[i] as HTMLElement | undefined;
  el?.scrollIntoView({ block: 'nearest' });
});

// Search
const searching = ref(false),
  query = ref(''),
  matchCase = ref(false),
  whole = ref(false),
  box = useTemplateRef<HTMLInputElement>('box');
let wait = 0;
function lookup() {
  clearTimeout(wait);
  wait = window.setTimeout(
    () => void ed.search(query.value, matchCase.value, whole.value).then((fresh) => fresh && showHit()),
    220,
  );
}
watch([query, matchCase, whole], lookup);
// An edit moves or removes matches, so they are found again without moving the page.
watch(
  () => props.tab.session.version,
  () => {
    if (searching.value && query.value) void ed.search(query.value, matchCase.value, whole.value);
  },
);
function showHit() {
  const h = ed.hits.value[ed.hit.value];
  if (h) goTo(h.page, Math.max(0, (h.areas[0]?.y ?? 0) - 120));
}
function next(by: number) {
  const n = ed.hits.value.length;
  if (!n) {
    if (query.value) lookup();
    return;
  }
  ed.hit.value = (ed.hit.value + by + n) % n;
  showHit();
}
function openSearch() {
  searching.value = true;
  void nextTick(() => box.value?.select());
}
function closeSearch() {
  searching.value = false;
  query.value = '';
  void ed.search('', false, false);
  root.value?.focus();
}

// Printing and saving
const printing = ref(false),
  range = ref('all'),
  printed = ref(-1),
  list = computed(() => pageList(range.value, pages.value.length));
async function print() {
  const l = list.value;
  if (!l) return;
  printed.value = 0;
  try {
    if (!(await ed.settle())) {
      printing.value = false;
      return;
    }
    await printPages(ed.id, pages.value, l, props.tab.title, (n) => {
      printed.value = n;
      return printing.value;
    });
    printing.value = false;
  } catch (e) {
    report(e);
  } finally {
    printed.value = -1;
  }
}
async function present() {
  if (await ed.settle()) presenting.value = true;
}
function pair() {
  const at = ed.current.value;
  facing.value = !facing.value;
  void nextTick(() => {
    fit(fitted.value ?? 'page');
    goTo(head(at));
  });
}
const menu = ref(false),
  replacing = ref(false),
  gate = ed.pending;
async function save() {
  menu.value = false;
  await ed.save();
}
function keys(e: KeyboardEvent) {
  if (e.key === 'Escape') {
    ed.draft.value = ed.selection.value = ed.picked.value = ed.things.value = null;
  }
  if (ed.things.value && !typing(e.target) && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'd') {
    e.preventDefault();
    void duplicate(ed);
  }
  // The page grid scrolls by itself.
  if (ed.mode.value === 'pages') return;
  if (e.key === 'PageDown' && !typing(e.target)) {
    e.preventDefault();
    goTo(row(1));
  }
  if (e.key === 'PageUp' && !typing(e.target)) {
    e.preventDefault();
    goTo(row(-1));
  }
}
function remove() {
  if (ed.mode.value === 'pages' && ed.chosen.value.size && ed.chosen.value.size < pages.value.length)
    void ed.edit({ op: 'delete-pages', pages: [...ed.chosen.value].map((i) => i + 1).join(',') });
  else {
    const p = ed.picked.value;
    if (p?.type === 'annotation') void ed.edit({ op: 'delete-annotation', page: p.page, index: p.index });
    else if (ed.things.value && ed.mode.value === 'edit') void ed.removeThings();
  }
}
useShortcuts({
  save: () => void save(),
  'save-as': () => void save(),
  print: () => {
    printing.value = true;
  },
  find: openSearch,
  undo: () => void ed.step('undo'),
  redo: () => void ed.step('redo'),
  delete: remove,
  'zoom-in': () => manual(zoom.value * 1.2),
  'zoom-out': () => manual(zoom.value / 1.2),
  'zoom-fit': () => fit('page'),
  present: () => void present(),
});
</script>
<template>
  <div class="editor" :class="{ norail: !railOpen || ed.mode.value === 'pages' }" @keydown="keys">
    <div class="strip" role="toolbar" aria-label="PDF tools">
      <button
        type="button"
        class="icon-btn"
        :aria-pressed="railOpen"
        aria-label="Show pages and bookmarks"
        title="Pages and bookmarks"
        @click="railOpen = !railOpen"
      >
        <AppIcon name="sidebar" />
      </button>
      <div class="seg" role="tablist" aria-label="Mode">
        <button
          v-for="m in modes"
          :key="m.id"
          type="button"
          role="tab"
          :class="`m-${m.id}`"
          :aria-selected="ed.mode.value === m.id"
          :title="m.label"
          @click="ed.mode.value = m.id"
        >
          <AppIcon :name="m.icon" :size="18" /><span>{{ m.label }}</span>
        </button>
      </div>
      <span class="grow" />
      <button type="button" class="icon-btn" aria-label="Find" :title="hint('find')" @click="openSearch">
        <AppIcon name="search" />
      </button>
      <button
        type="button"
        class="icon-btn"
        aria-label="Undo"
        :disabled="!props.tab.session.undo || ed.busy.value"
        :title="hint('undo')"
        @click="ed.step('undo')"
      >
        <AppIcon name="undo" />
      </button>
      <button
        type="button"
        class="icon-btn"
        aria-label="Redo"
        :disabled="!props.tab.session.redo || ed.busy.value"
        :title="hint('redo')"
        @click="ed.step('redo')"
      >
        <AppIcon name="redo" />
      </button>
      <button
        type="button"
        class="icon-btn"
        aria-label="Compare with the original"
        :aria-pressed="ed.comparing.value !== null"
        :disabled="!props.tab.session.undo || !props.tab.session.samePages"
        :title="
          props.tab.session.samePages
            ? 'Compare with the original'
            : 'Pages were moved, added or removed, so they can’t be laid over the original'
        "
        @click="ed.comparing.value = ed.comparing.value === null ? 0.5 : null"
      >
        <AppIcon name="compare" />
      </button>
      <button type="button" class="icon-btn" aria-label="Print" :title="hint('print')" @click="printing = true">
        <AppIcon name="print" />
      </button>
      <div class="save">
        <button type="button" class="btn primary" :title="hint('save')" @click="save">
          <AppIcon name="save" :size="18" /><span>Save a copy</span></button
        ><button
          type="button"
          class="btn primary arrow"
          aria-label="More save options"
          :aria-expanded="menu"
          @click="menu = !menu"
        >
          <AppIcon name="chevron-down" :size="16" />
        </button>
        <div v-if="menu" class="menu" role="menu" @keydown.esc.stop="menu = false">
          <button type="button" role="menuitem" @click="save">Save a copy…</button
          ><button
            type="button"
            role="menuitem"
            :disabled="!gate || ed.info.value.signed"
            @click="
              menu = false;
              replacing = true;
            "
          >
            Replace original…
          </button>
        </div>
      </div>
    </div>
    <nav v-if="railOpen && ed.mode.value !== 'pages'" class="rail" aria-label="Pages and bookmarks">
      <div class="seg" role="tablist">
        <button type="button" role="tab" :aria-selected="side === 'pages'" @click="side = 'pages'">Pages</button
        ><button type="button" role="tab" :aria-selected="side === 'outline'" @click="side = 'outline'">Bookmarks</button>
      </div>
      <div v-show="side === 'pages'" ref="rail" class="thumbs scroll">
        <button
          v-for="(p, i) in pages"
          :key="i"
          type="button"
          :class="{ on: ed.current.value === i }"
          :aria-label="`Page ${i + 1}`"
          :aria-current="ed.current.value === i || undefined"
          @click="goTo(i)"
        >
          <span
            class="mini"
            :style="{
              width: `${p.width * Math.min(118 / p.width, 150 / p.height)}px`,
              height: `${p.height * Math.min(118 / p.width, 150 / p.height)}px`,
            }"
            ><TileSurface
              :session="ed.id"
              :version="props.tab.session.version"
              :page="i"
              :width="p.width"
              :height="p.height"
              :zoom="Math.min(118 / p.width, 150 / p.height)"
              :root="rail"
              :label="`Page ${i + 1}`" /></span
          ><span class="num">{{ p.label ?? i + 1 }}</span>
        </button>
      </div>
      <div v-show="side === 'outline'" class="outline scroll">
        <p v-if="!outline.length" class="muted">No bookmarks yet.</p>
        <div v-for="(o, i) in outline" :key="i" class="mark" :style="{ paddingLeft: `${o.depth * 14}px` }">
          <button
            type="button"
            class="grow clip"
            :title="o.item.title"
            :disabled="o.item.page === null"
            @click="o.item.page !== null && goTo(o.item.page)"
          >
            {{ o.item.title }}</button><button
            type="button"
            class="icon-btn"
            :aria-label="`Remove bookmark ${o.item.title}`"
            @click="unmark(i)"
          >
            <AppIcon name="close" :size="14" />
          </button>
        </div>
        <form class="stack" @submit.prevent="bookmark">
          <input
            v-model="naming"
            class="input"
            :placeholder="`Name for page ${ed.current.value + 1}`"
            aria-label="New bookmark name"
          /><button type="submit" class="btn" :disabled="!naming.trim() || ed.busy.value">Add bookmark</button>
        </form>
      </div>
    </nav>
    <div class="centre">
      <PagesGrid v-if="ed.mode.value === 'pages'" />
      <div
        v-show="ed.mode.value !== 'pages'"
        ref="root"
        class="pages scroll"
        tabindex="0"
        aria-label="Document"
        @scroll.passive="scrolled"
        @wheel="wheel"
      >
        <div class="all" :style="{ height: `${total}px`, minWidth: `${widest * zoom + 40}px` }">
          <div
            v-for="i in seen"
            :key="i"
            class="slot"
            :style="{ top: `${tops[i]}px`, transform: `translateX(${places[i]?.shift ?? 0}px)` }"
          >
            <PageView :page="i" :zoom="zoom" :root="root" />
          </div>
        </div>
      </div>
      <form v-if="searching" class="finder" role="search" @submit.prevent="next(1)" @keydown.esc.stop="closeSearch">
        <input
          ref="box"
          v-model="query"
          class="input"
          aria-label="Find in document"
          placeholder="Find in document"
          @keydown.enter.shift.prevent="next(-1)"
        /><span class="muted num" role="status">{{
          query
            ? ed.searching.value && !ed.hits.value.length
              ? 'Searching…'
              : ed.hits.value.length
                ? `${ed.hit.value + 1} of ${ed.hits.value.length}`
                : 'No matches'
            : ''
        }}</span
        ><button type="button" class="chip" :aria-pressed="matchCase" title="Match case" @click="matchCase = !matchCase">
          Aa</button
        ><button type="button" class="chip" :aria-pressed="whole" title="Whole words" @click="whole = !whole">Word</button
        ><button type="button" class="icon-btn" aria-label="Previous match" @click="next(-1)">
          <AppIcon name="up" :size="16" /></button
        ><button type="submit" class="icon-btn" aria-label="Next match"><AppIcon name="down" :size="16" /></button
        ><button type="button" class="icon-btn" aria-label="Close search" @click="closeSearch">
          <AppIcon name="close" :size="16" />
        </button>
      </form>
      <div v-if="ed.busy.value" class="busy">
        <div class="progress unknown"><i /></div>
      </div>
    </div>
    <PdfInspector />
    <div class="status num" role="status">
      <span>Page {{ ed.current.value + 1 }} of {{ pages.length }}</span
      ><span v-if="ed.selected.value">{{ plural(ed.selected.value.text.split(/\s+/).length, 'word') }} selected</span
      ><span class="grow" /><span>{{ gate ? 'Unsaved changes' : 'No changes' }}</span>
      <div class="zoom">
        <button type="button" aria-label="Zoom out" @click="manual(zoom / 1.2)"><AppIcon name="minus" :size="14" /></button
        ><button type="button" title="Actual size" @click="manual(PX)">{{ Math.round((zoom / PX) * 100) }}%</button
        ><button type="button" aria-label="Zoom in" @click="manual(zoom * 1.2)"><AppIcon name="plus" :size="14" /></button
        ><button type="button" :aria-pressed="fitted === 'width'" @click="fit('width')">Width</button
        ><button type="button" :aria-pressed="fitted === 'page'" @click="fit('page')">Page</button
        ><button type="button" :aria-pressed="facing" title="Two pages side by side" @click="pair">Two pages</button
        ><button type="button" :title="hint('present')" @click="present">Full screen</button>
      </div>
    </div>
    <PresentView
      v-if="presenting"
      :session="ed.id"
      :version="props.tab.session.version"
      :pages="pages"
      :from="ed.current.value"
      @close="
        presenting = false;
        goTo($event);
      "
    />
    <ModalDialog v-if="printing" title="Print" @close="printing = false"
      ><form class="stack" @submit.prevent="print">
        <label class="field"
          ><span class="label">Pages</span
          ><input v-model="range" class="input" autofocus :aria-invalid="!list || undefined" /><span
            :class="list ? 'hint' : 'bad'"
            >{{
              list
                ? `${plural(list.length, 'page')}. For example 1-3, 7 or all.`
                : `Use numbers from 1 to ${pages.length}, such as 1-3, 7.`
            }}</span
          ></label
        >
        <p v-if="printed >= 0" class="muted" role="status">Preparing page {{ printed + 1 }} of {{ list?.length }}</p>
        <p class="hint">Printer, copies and two-sided options are in the next step.</p>
        <div class="actions">
          <button type="button" class="btn" @click="printing = false">Cancel</button
          ><button type="submit" class="btn primary" :disabled="!list || printed >= 0">Continue</button>
        </div>
      </form></ModalDialog
    >
    <ModalDialog v-if="replacing" title="Replace the original file?" @close="replacing = false"
      ><p class="muted">
        The version of <strong>{{ props.tab.title }}</strong> on disk will be overwritten and can’t be brought back. Choose the
        same file in the next step to confirm.
      </p>
      <div class="actions">
        <button
          type="button"
          class="btn danger"
          @click="
            replacing = false;
            ed.save(true);
          "
        >
          Replace original…</button
        ><button
          type="button"
          class="btn primary"
          autofocus
          @click="
            replacing = false;
            save();
          "
        >
          Save a copy instead
        </button>
      </div></ModalDialog
    >
  </div>
</template>
<style scoped>
.editor {
  height: 100%;
  display: grid;
  grid-template: 48px minmax(0, 1fr) 30px / 176px minmax(0, 1fr) 296px;
}
.norail {
  grid-template-columns: minmax(0, 1fr) 296px;
}
.strip {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 0 12px 0 8px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
  position: relative;
  z-index: 6;
}
.strip .seg button {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 0 9px;
}
.strip .seg .m-redact[aria-selected='true'] {
  background: var(--redact);
  color: #fff;
}
.save {
  position: relative;
  display: flex;
  margin-left: 8px;
}
.save .btn:first-child {
  border-radius: var(--r) 0 0 var(--r);
}
.arrow {
  padding: 0 7px;
  border-radius: 0 var(--r) var(--r) 0;
  border-left: 1px solid color-mix(in srgb, var(--on-action) 25%, transparent);
}
.menu {
  position: absolute;
  right: 0;
  top: 40px;
  z-index: 20;
  display: grid;
  width: 190px;
  padding: 5px;
  border-radius: 12px;
  background: var(--raised);
  box-shadow: var(--shadow-3);
  border: 1px solid var(--line);
}
.menu button {
  text-align: left;
  min-height: 34px;
  padding: 0 10px;
  border-radius: 8px;
}
.menu button:hover:not(:disabled) {
  background: var(--sunken);
}
.menu button:disabled {
  opacity: 0.5;
}
.rail {
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--panel);
  border-right: 1px solid var(--line);
}
.rail > .seg {
  margin: 10px 10px 6px;
}
.rail .seg button {
  padding: 0 4px;
  font-size: 13px;
}
.thumbs {
  flex: 1;
  padding: 6px 10px 14px;
  display: grid;
  gap: 4px;
  align-content: start;
}
.thumbs button {
  display: grid;
  justify-items: center;
  gap: 6px;
  padding: 9px 0 5px;
  border-radius: 10px;
  font-size: 12.5px;
  color: var(--muted);
}
.thumbs button:hover {
  background: var(--sunken);
}
.thumbs .on {
  background: var(--tint);
  color: var(--tint-ink);
  font-weight: 600;
}
.mini {
  display: block;
  box-shadow:
    0 0 0 1px rgb(0 0 0 / 0.12),
    var(--shadow-1);
  pointer-events: none;
}
.outline {
  flex: 1;
  padding: 6px 10px 14px;
  font-size: 13px;
}
.outline .stack {
  margin-top: 12px;
  gap: 8px;
}
.mark {
  display: flex;
  align-items: center;
  border-radius: 8px;
}
.mark:hover {
  background: var(--sunken);
}
.mark .grow {
  text-align: left;
  min-height: 32px;
  padding-left: 6px;
}
.mark .icon-btn {
  width: 26px;
  height: 26px;
  opacity: 0;
}
.mark:hover .icon-btn,
.mark .icon-btn:focus-visible {
  opacity: 1;
}
.centre {
  position: relative;
  min-width: 0;
  min-height: 0;
  background: var(--stage);
}
.pages {
  position: absolute;
  inset: 0;
}
.pages:focus-visible {
  outline-offset: -3px;
}
.all {
  position: relative;
}
.slot {
  position: absolute;
  left: 0;
  right: 0;
  display: grid;
  justify-content: center;
}
.finder {
  position: absolute;
  right: 18px;
  top: 12px;
  z-index: 5;
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 6px;
  border-radius: 12px;
  background: var(--raised);
  box-shadow: var(--shadow-2);
  border: 1px solid var(--line);
  max-width: calc(100% - 24px);
}
.finder .input {
  width: 210px;
  min-width: 80px;
}
.finder .muted {
  min-width: 74px;
  text-align: center;
  font-size: 13px;
}
.chip {
  height: 28px;
  padding: 0 8px;
  border-radius: 7px;
  font-size: 12.5px;
  color: var(--muted);
}
.chip[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.busy {
  position: absolute;
  left: 0;
  right: 0;
  top: 0;
  z-index: 6;
}
.busy .progress {
  height: 3px;
  border-radius: 0;
}
.status {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  gap: 16px;
  padding: 0 8px 0 14px;
  background: var(--panel);
  border-top: 1px solid var(--line);
  color: var(--muted);
  font-size: 12.5px;
  white-space: nowrap;
}
.zoom {
  display: flex;
  align-items: center;
}
.zoom button {
  height: 24px;
  min-width: 26px;
  display: grid;
  place-items: center;
  padding: 0 7px;
  border-radius: 6px;
}
.zoom button:hover {
  background: var(--sunken);
  color: var(--ink);
}
.zoom [aria-pressed='true'] {
  color: var(--tint-ink);
  background: var(--tint);
}
@media (max-width: 1360px) {
  .strip .seg button:not([aria-selected='true']) span {
    display: none;
  }
}
@media (max-width: 1100px) {
  .editor {
    grid-template-columns: 148px minmax(0, 1fr) 264px;
  }
  .norail {
    grid-template-columns: minmax(0, 1fr) 264px;
  }
  .save .btn span {
    display: none;
  }
}
</style>
