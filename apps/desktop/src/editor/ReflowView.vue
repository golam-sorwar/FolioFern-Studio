<script setup lang="ts">
/** Accessible flowing text for reading only. It never changes the document, saving or printing. */
import { computed, inject, nextTick, onMounted, onUnmounted, reactive, ref, shallowReactive, useTemplateRef } from 'vue';
import type { PageContent } from '@/bindings/PageContent';
import AppIcon from '@/components/AppIcon.vue';
import TileSurface from '@/components/TileSurface.vue';
import { editorKey, reflowBlocks, reflowRisks, type ReadingOrder, type ReflowRisk } from '@/lib/editor';
import { plural } from '@/lib/format';
const props = defineProps<{ startPage: number; startY: number }>();
const emit = defineEmits<{ leave: [page: number, y: number] }>();
const ed = inject(editorKey)!;

const fontSize = ref(18),
  lineHeight = ref(1.6),
  order = ref<ReadingOrder>('auto'),
  contrast = ref<'light' | 'sepia' | 'dark' | 'high'>('light'),
  content = shallowReactive(new Map<number, PageContent | null>()),
  loading = new Set<number>(),
  originals = reactive(new Set<number>()),
  touched = ref(false),
  current = ref({ page: props.startPage, y: props.startY }),
  room = ref(700),
  scroll = useTemplateRef<HTMLElement>('scroll');
const cards = new Map<number, HTMLElement>();
let observer: IntersectionObserver | null = null,
  resizer: ResizeObserver | null = null,
  frame = 0,
  alive = true;

const pages = computed(() => ed.info.value.pages),
  list = computed(() => Array.from({ length: pages.value.length }, (_, i) => i)),
  label = (page: number) => pages.value[page]?.label ?? String(page + 1),
  zoomFor = (page: number) => {
    const p = pages.value[page];
    return p ? Math.min(1.5, Math.max(0.25, (room.value - 36) / p.width)) : 1;
  };
const reasons: Record<ReflowRisk, string> = {
  empty: 'no words to reflow',
  forms: 'it has form fields',
  table: 'it has a table or grid',
  columns: 'its columns cross or overlap',
  formula: 'it may have formulas or stacked notation',
  overlap: 'its text overlaps',
};
function riskOf(page: number): ReflowRisk[] {
  const c = content.get(page);
  return c ? reflowRisks({ kind: c.kind, blocks: c.blocks, fields: c.fields }) : [];
}
function riskText(page: number): string {
  const found = riskOf(page);
  return found.length ? found.map((r) => reasons[r]).join(', ') : '';
}
function showOriginal(page: number): boolean {
  return originals.has(page) || riskOf(page).length > 0;
}
function toggleOriginal(page: number) {
  if (riskOf(page).length) return;
  if (originals.has(page)) originals.delete(page);
  else originals.add(page);
}
function blocksOf(page: number) {
  const c = content.get(page);
  return c ? reflowBlocks(c.blocks, order.value) : [];
}
function ensure(page: number): Promise<void> {
  if (content.has(page) || loading.has(page)) return Promise.resolve();
  loading.add(page);
  return ed
    .load(page)
    .then((c) => {
      if (alive) content.set(page, c ?? null);
    })
    .finally(() => {
      loading.delete(page);
    });
}
function setCard(page: number, el: Element | null) {
  if (el instanceof HTMLElement) {
    cards.set(page, el);
    observer?.observe(el);
  } else {
    const old = cards.get(page);
    if (old) observer?.unobserve(old);
    cards.delete(page);
  }
}
function cardOf(page: number): HTMLElement | null {
  return cards.get(page) ?? null;
}
function readPosition() {
  const el = scroll.value;
  if (!el) return;
  const top = el.scrollTop + 24;
  let page = props.startPage,
    y = props.startY,
    bestTop = -Infinity;
  for (const p of list.value) {
    const card = cards.get(p);
    if (!card || card.offsetTop > top) continue;
    if (card.offsetTop >= bestTop) {
      bestTop = card.offsetTop;
      page = p;
      y = 0;
      const blocks = content.get(p)?.blocks ?? [],
        els = [...card.querySelectorAll<HTMLElement>('.block')];
      for (const b of els) {
        const index = Number(b.dataset.block);
        const block = blocks.find((x) => x.index === index);
        if (block && card.offsetTop + b.offsetTop <= top) y = Math.max(0, block.area.y - 12);
      }
    }
  }
  if (page !== current.value.page || Math.abs(y - current.value.y) > 1) {
    touched.value = true;
    current.value = { page, y };
  }
}
function moved() {
  if (frame) return;
  frame = requestAnimationFrame(() => {
    frame = 0;
    readPosition();
  });
}
function leave() {
  emit('leave', current.value.page, current.value.y);
}
async function goToStart() {
  await ensure(props.startPage);
  if (!alive) return;
  await nextTick();
  const el = scroll.value,
    card = cardOf(props.startPage);
  if (!el || !card) return;
  let within = 0;
  if (props.startY > 0) {
    const blocks = content.get(props.startPage)?.blocks ?? [];
    for (const b of card.querySelectorAll<HTMLElement>('.block')) {
      const block = blocks.find((x) => x.index === Number(b.dataset.block));
      if (block && block.area.y <= props.startY + 4) within = b.offsetTop;
    }
  }
  el.scrollTop = Math.max(0, card.offsetTop + within - 12);
  current.value = { page: props.startPage, y: props.startY };
}
onMounted(async () => {
  await goToStart();
  if (!alive) return;
  if (typeof IntersectionObserver !== 'undefined' && scroll.value) {
    observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries)
          if (entry.isIntersecting) {
            const page = Number((entry.target as HTMLElement).dataset.page);
            if (Number.isInteger(page)) void ensure(page);
          }
      },
      { root: scroll.value, rootMargin: '600px 0px' },
    );
    for (const card of cards.values()) observer.observe(card);
  }
  void ensure(props.startPage);
  for (const page of [props.startPage - 1, props.startPage + 1]) if (page >= 0 && page < pages.value.length) void ensure(page);
  if (typeof ResizeObserver !== 'undefined' && scroll.value) {
    resizer = new ResizeObserver((entries) => {
      const width = entries[0]?.contentRect.width;
      if (width && width > 120) room.value = width;
    });
    resizer.observe(scroll.value);
  }
  await nextTick();
  scroll.value?.focus({ preventScroll: true });
});
onUnmounted(() => {
  alive = false;
  observer?.disconnect();
  resizer?.disconnect();
  cancelAnimationFrame(frame);
});
</script>
<template>
  <section class="reflow" :class="`theme-${contrast}`" aria-label="Reflowed reading" @keydown.esc.stop="leave">
    <header class="bar fit-900" role="toolbar" aria-label="Reflow settings">
      <button
        type="button"
        class="btn"
        :aria-label="`Return to page ${label(current.page)}`"
        :title="`Return to page ${label(current.page)}`"
        @click="leave"
      >
        <AppIcon name="left" :size="15" /><span class="bar-word">Return to page {{ label(current.page) }}</span>
      </button>
      <label class="setting">
        <span>Type size</span>
        <input v-model.number="fontSize" type="range" min="14" max="34" step="1" aria-label="Type size" />
        <output class="num">{{ fontSize }} px</output>
      </label>
      <label class="setting">
        <span>Line spacing</span>
        <input v-model.number="lineHeight" type="range" min="1.2" max="2.6" step="0.1" aria-label="Line spacing" />
        <output class="num">{{ lineHeight.toFixed(1) }}</output>
      </label>
      <label class="setting">
        <span>Contrast</span>
        <select v-model="contrast" class="select" aria-label="Contrast">
          <option value="light">Light</option>
          <option value="sepia">Sepia</option>
          <option value="dark">Dark</option>
          <option value="high">High contrast</option>
        </select>
      </label>
      <label class="setting">
        <span>Reading order</span>
        <select v-model="order" class="select" aria-label="Reading order">
          <option value="auto">Columns, then rows</option>
          <option value="top-bottom">Top to bottom</option>
        </select>
      </label>
    </header>
    <p class="note read-note" role="note">
      Reflow only changes how the text looks while reading here. Saving, exporting and printing keep the document layout.
    </p>
    <div ref="scroll" class="text scroll" tabindex="0" aria-label="Reflowed document text" @scroll.passive="moved">
      <article
        v-for="page in list"
        :key="page"
        :ref="(el) => setCard(page, el as Element | null)"
        class="page-card"
        :data-page="page"
      >
        <header class="page-head">
          <h2 class="grow">Page {{ label(page) }}</h2>
          <button
            v-if="!riskOf(page).length"
            type="button"
            class="btn small"
            :aria-pressed="originals.has(page)"
            @click="toggleOriginal(page)"
          >
            {{ originals.has(page) ? 'Show text' : 'Show original' }}
          </button>
        </header>
        <template v-if="showOriginal(page)">
          <p class="why">Shown as the original page: {{ riskText(page) || 'this layout is hard to reflow' }}.</p>
          <div class="original">
            <TileSurface
              v-if="pages[page]"
              :session="ed.id"
              :version="ed.tab.session.version"
              :page="page"
              :width="pages[page]!.width"
              :height="pages[page]!.height"
              :zoom="zoomFor(page)"
              :root="scroll"
              :label="`Page ${label(page)} original`"
            />
          </div>
        </template>
        <template v-else-if="content.has(page) && content.get(page)">
          <div class="flow" :style="{ fontSize: `${fontSize}px`, lineHeight }">
            <p
              v-for="block in blocksOf(page)"
              :key="block.index"
              class="block"
              :data-block="block.index"
              :class="{
                heading: block.lines <= 2 && (block.spans.some((s) => s.bold) || block.spans.every((s) => s.size >= 15)),
              }"
            >
              {{ block.text }}
            </p>
          </div>
        </template>
        <p v-else-if="content.get(page) === null" class="muted">This page couldn’t be read. Try returning to the page.</p>
        <p v-else class="muted" role="status">Loading page {{ label(page) }}…</p>
      </article>
      <p class="hint end">{{ plural(pages.length, 'page') }} in this document.</p>
    </div>
  </section>
</template>
<style scoped>
.reflow {
  position: absolute;
  inset: 0;
  z-index: 2;
  display: grid;
  grid-template-rows: auto auto minmax(0, 1fr);
  background: var(--stage);
}
.bar {
  display: flex;
  flex-wrap: wrap;
  align-items: end;
  gap: 10px 14px;
  padding: 8px 12px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
}
.setting {
  display: grid;
  gap: 2px;
  font-size: 12px;
  color: var(--muted);
  min-width: 98px;
}
.setting input[type='range'] {
  width: 110px;
  accent-color: var(--action);
}
.setting .select {
  height: 26px;
  padding: 0 6px;
  font-size: 12.5px;
}
.setting output {
  justify-self: end;
  color: var(--ink);
  font-size: 12px;
}
.read-note {
  margin: 8px 12px 0;
  font-size: 12.5px;
}
.text {
  position: relative;
  min-height: 0;
  overflow: auto;
  padding: 12px 12px 48px;
  background: var(--rf-bg);
  color: var(--rf-ink);
  color-scheme: light;
}
.theme-light {
  --rf-bg: #ffffff;
  --rf-ink: #111111;
  --rf-muted: #4d4d4d;
  --rf-line: #d8d8d8;
}
.theme-sepia {
  --rf-bg: #f4ecd8;
  --rf-ink: #2b2114;
  --rf-muted: #5b4a36;
  --rf-line: #d4c4a8;
}
.theme-dark {
  --rf-bg: #101413;
  --rf-ink: #f2f6f4;
  --rf-muted: #b8c4be;
  --rf-line: #39433f;
  color-scheme: dark;
}
.theme-high {
  --rf-bg: #000000;
  --rf-ink: #ffffff;
  --rf-muted: #ffffff;
  --rf-line: #ffffff;
}
.page-card {
  position: relative;
  max-width: 780px;
  margin: 0 auto 16px;
  padding: 16px 22px 18px;
  border: 1px solid var(--rf-line);
  border-radius: 12px;
  background: var(--rf-bg);
  color: var(--rf-ink);
}
.page-head {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 10px;
}
.page-head h2 {
  font-size: 14px;
  color: var(--rf-muted);
  font-weight: 600;
  letter-spacing: 0.02em;
}
.small {
  min-height: 26px;
  padding: 0 8px;
  font-size: 12px;
}
.why,
.page-card .muted {
  color: var(--rf-muted);
  font-size: 12.5px;
  margin-bottom: 8px;
}
.original {
  display: grid;
  justify-items: center;
  overflow: auto;
  padding: 4px 0;
}
.original :deep(.surface) {
  box-shadow: var(--shadow-1);
}
.flow {
  display: grid;
  gap: 0.65em;
  user-select: text;
  cursor: text;
}
.block {
  margin: 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.block.heading {
  font-weight: 650;
  margin-top: 0.35em;
}
.end {
  max-width: 780px;
  margin: 8px auto 0;
  color: var(--rf-muted);
  font-size: 12.5px;
}
</style>
