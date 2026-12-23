<script setup lang="ts">
/** One page with whatever the current mode lets you select, type or draw on it. */
import { computed, inject, nextTick, onMounted, onUnmounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { FormField } from '@/bindings/FormField';
import type { Point } from '@/bindings/Point';
import type { TextRun } from '@/bindings/TextRun';
import type { TextBlock } from '@/bindings/TextBlock';
import AreaBox from '@/components/AreaBox.vue';
import TileSurface from '@/components/TileSurface.vue';
import ArrangeLayer from './ArrangeLayer.vue';
import OriginalView from './OriginalView.vue';
import PageRulers from './PageRulers.vue';
import TextEditor from './TextEditor.vue';
import { notify, settings } from '@/lib/store';
import { areasOf, calloutPlacement, editorKey, fromDisplayPoint, measureLabel, NOTE_LINE, NOTE_TEXT, wordAt } from '@/lib/editor';
const props = defineProps<{ page: number; zoom: number; root: HTMLElement | null }>();
const ed = inject(editorKey)!;
const size = computed(() => ed.info.value.pages[props.page] ?? { width: 1, height: 1 }),
  display = computed(() => ed.viewSize(props.page)),
  turn = computed(() => ed.turnOf(props.page)),
  rotor = computed(() => ({
    transform: `translate(-50%, -50%) rotate(${turn.value}deg)`,
  }));
const sheet = useTemplateRef<HTMLElement>('sheet');
const content = computed(() => ed.contents.get(props.page)),
  mode = ed.mode;
const speech = computed(() => {
  const m = ed.speechMark.value;
  return m?.page === props.page ? m.area : null;
});
watch(
  () => [props.page, ed.tab.session.version],
  () => void ed.load(props.page),
  { immediate: true },
);
const at = (a: Area) => ({
  left: `${a.x * props.zoom}px`,
  top: `${a.y * props.zoom}px`,
  width: `${a.w * props.zoom}px`,
  height: `${a.h * props.zoom}px`,
});
const mine = computed(() => {
  const s = ed.selection.value,
    c = content.value;
  return s?.page === props.page && c ? areasOf(c.words, s.from, s.to) : [];
});
const found = computed(() =>
  ed.hits.value.flatMap((h, i) => (h.page === props.page ? h.areas.map((area) => ({ area, on: i === ed.hit.value })) : [])),
);
const marks = computed(() => ed.marks.value.map((m, i) => ({ m, i })).filter((x) => x.m.page === props.page));
const draft = computed(() => (ed.draft.value?.page === props.page ? ed.draft.value : null));

/** What dragging on the empty page does now. */
const gesture = computed<'words' | 'box' | 'stroke' | 'point' | 'none'>(() => {
  if (ed.copying.value) return 'box';
  if (ed.zooming.value) return 'box';
  if (mode.value === 'view') return 'words';
  if (mode.value === 'annotate') {
    const mark = ed.review.value;
    if (mark?.tool === 'measure') return 'stroke';
    if (mark?.tool === 'stamp' || mark?.tool === 'callout') return 'box';
    return ed.noteTool.value === 'ink'
      ? 'stroke'
      : ed.noteTool.value === 'note'
        ? 'point'
        : ed.noteTool.value === 'free-text'
          ? 'box'
          : ed.noteTool.value === 'select'
            ? 'none'
            : 'words';
  }
  if (mode.value === 'add')
    return ed.addTool.value === 'signature'
      ? 'box'
      : ed.addTool.value === 'line' || ed.addTool.value === 'arrow'
        ? 'stroke'
        : 'box';
  if (mode.value === 'form') return ed.formTool.value === 'fill' ? 'none' : 'box';
  return mode.value === 'redact' ? 'box' : 'none';
});
const live = ref<Area | null>(null),
  trace = ref<Point[]>([]);
function down(e: PointerEvent) {
  if (e.button !== 0 || e.target !== e.currentTarget) return;
  const el = e.currentTarget as HTMLElement,
    r = (sheet.value ?? el).getBoundingClientRect(),
    g = gesture.value,
    { width: W, height: H } = size.value,
    t = turn.value;
  const spot = (m: PointerEvent): Point => {
      const p = fromDisplayPoint((m.clientX - r.left) / props.zoom, (m.clientY - r.top) / props.zoom, W, H, t);
      return { x: Math.min(W, Math.max(0, p.x)), y: Math.min(H, Math.max(0, p.y)) };
    },
    p0 = spot(e);
  ed.picked.value = null;
  if (paragraph.value) void ed.pendingText.value?.();
  if (g === 'none') return;
  if (g === 'point') {
    ed.draft.value = {
      page: props.page,
      area: { x: Math.min(W - 24, p0.x), y: Math.min(H - 24, p0.y), w: 20, h: 20 },
      points: [],
      breaks: [],
    };
    return;
  }
  const words = content.value?.words ?? [];
  let from = -1;
  if (g === 'words') {
    from = wordAt(words, p0.x, p0.y);
    ed.selection.value = null;
    if (from < 0) return;
    if (e.detail === 2) {
      ed.selection.value = { page: props.page, from, to: from };
      return;
    }
    if (e.detail >= 3) {
      const line = words[from]!.line;
      ed.selection.value = {
        page: props.page,
        from: words.findIndex((w) => w.line === line),
        to: words.findLastIndex((w) => w.line === line),
      };
      return;
    }
  }
  e.preventDefault();
  el.closest<HTMLElement>('[tabindex]')?.focus({ preventScroll: true });
  el.setPointerCapture(e.pointerId);
  const straight = mode.value === 'add' || (mode.value === 'annotate' && ed.review.value?.tool === 'measure'),
    points: Point[] = [p0];
  const move = (m: PointerEvent) => {
    const p = spot(m);
    if (g === 'words') ed.selection.value = { page: props.page, from, to: wordAt(words, p.x, p.y, true) };
    else if (g === 'box')
      live.value = { x: Math.min(p.x, p0.x), y: Math.min(p.y, p0.y), w: Math.abs(p.x - p0.x), h: Math.abs(p.y - p0.y) };
    else {
      if (straight) points[1] = p;
      else if (Math.hypot(p.x - points.at(-1)!.x, p.y - points.at(-1)!.y) > 1.2) points.push(p);
      trace.value = [...points];
    }
  };
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
    const b = live.value;
    live.value = null;
    trace.value = [];
    if (g === 'box') {
      if (ed.copying.value) {
        if (b && b.w > 2 && b.h > 2) ed.copyRegion.value = { page: props.page, area: b };
        return;
      }
      if (ed.zooming.value) {
        ed.zooming.value = false;
        if (b && b.w > 4 && b.h > 4) ed.zoomTo(props.page, b);
        return;
      }
      if (mode.value === 'redact') {
        if (b && b.w > 2 && b.h > 2) ed.marks.value = [...ed.marks.value, { page: props.page, area: b }];
        return;
      }
      const mark = mode.value === 'annotate' ? ed.review.value : null;
      if (mark && (mark.tool === 'stamp' || mark.tool === 'callout')) {
        const area = b && b.w > 4 && b.h > 4 ? b : { x: Math.min(W - 150, p0.x), y: Math.min(H - 34, p0.y), w: 150, h: 34 };
        void placeReview(area, mark);
        return;
      }
      // A plain click places a sensible default size.
      const shape = ed.addTool.value,
        big = b && b.w > 5 && b.h > 5,
        w = mode.value === 'add' && shape === 'text' ? 220 : 160,
        h = mode.value === 'form' ? (ed.formTool.value === 'checkbox' ? 14 : 22) : shape === 'text' ? 40 : 90;
      const W2 = mode.value === 'form' && ed.formTool.value === 'checkbox' ? 14 : w;
      ed.draft.value = {
        page: props.page,
        area: big ? b : { x: Math.min(W - W2, p0.x), y: Math.min(H - h, p0.y), w: W2, h },
        points: [],
        breaks: [],
      };
    } else if (g === 'stroke' && points.length > 1) {
      if (mode.value === 'annotate' && ed.review.value?.tool === 'measure') {
        const a = points[0]!,
          c = points.at(-1)!;
        if (Math.hypot(c.x - a.x, c.y - a.y) > 2) void placeMeasure(a, c);
        return;
      }
      const old = !straight ? draft.value : null,
        all = [...(old?.points ?? []), ...points],
        xs = all.map((p) => p.x),
        ys = all.map((p) => p.y),
        x = Math.min(...xs),
        y = Math.min(...ys);
      ed.draft.value = {
        page: props.page,
        points: all,
        breaks: old ? [...old.breaks, old.points.length] : [],
        area: { x, y, w: Math.max(1, Math.max(...xs) - x), h: Math.max(1, Math.max(...ys) - y) },
      };
    }
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}
const line = (pts: Point[], breaks: number[] = []) =>
  pts.map((p, i) => `${i === 0 || breaks.includes(i) ? 'M' : 'L'}${p.x.toFixed(1)} ${p.y.toFixed(1)}`).join('');
function reviewColour() {
  return ed.style.mark === '#ffd84d' ? '#1b4f8f' : ed.style.mark;
}
async function placeReview(area: Area, mark: NonNullable<typeof ed.review.value>) {
  if (mark.tool === 'stamp') {
    await ed.edit({
      op: 'annotate',
      page: props.page,
      kind: 'free-text',
      areas: [area],
      points: [],
      breaks: [],
      colour: mark.colour ?? reviewColour(),
      contents: mark.text,
      author: ed.author(),
    });
  } else if (mark.tool === 'callout') {
    const page = ed.info.value.pages[props.page];
    if (!page) return;
    const place = calloutPlacement(area, page.width, page.height),
      colour = reviewColour(),
      ok = await ed.edit({
        op: 'annotate',
        page: props.page,
        kind: 'free-text',
        areas: [place.label],
        points: [],
        breaks: [],
        colour,
        contents: mark.text,
        author: ed.author(),
      });
    if (ok)
      await ed.edit({
        op: 'add-shape',
        page: props.page,
        kind: 'arrow',
        points: place.arrow,
        stroke: colour,
        width: 1.2,
      });
  }
}
async function placeMeasure(a: Point, b: Point) {
  const page = ed.info.value.pages[props.page];
  if (!page) return;
  const colour = reviewColour(),
    x = Math.min(a.x, b.x),
    y = Math.min(a.y, b.y);
  const ok = await ed.edit({
    op: 'annotate',
    page: props.page,
    kind: 'ink',
    areas: [{ x, y, w: Math.max(1, Math.abs(b.x - a.x)), h: Math.max(1, Math.abs(b.y - a.y)) }],
    points: [a, b],
    breaks: [],
    colour,
    contents: '',
    author: ed.author(),
  });
  if (!ok) return;
  const mid = { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 },
    box = {
      x: Math.min(Math.max(2, mid.x - 42), Math.max(2, page.width - 86)),
      y: Math.min(Math.max(2, mid.y - 26), Math.max(2, page.height - 20)),
      w: 84,
      h: 18,
    };
  await ed.edit({
    op: 'annotate',
    page: props.page,
    kind: 'free-text',
    areas: [box],
    points: [],
    breaks: [],
    colour,
    contents: measureLabel(a, b, settings.units),
    author: ed.author(),
  });
}

// Paragraphs of the document
/** Whether typing has changed this part of the page, so its frame no longer shows where the text is. */
const stale = (b: TextBlock) => {
  const a = state.value?.area;
  return (
    !!paragraph.value &&
    !!a &&
    (b.index === paragraph.value.index ||
      (a.x < b.area.x + b.area.w && a.x + a.w > b.area.x && a.y < b.area.y + b.area.h && a.y + a.h > b.area.y))
  );
};
const paragraph = ref<TextBlock | null>(null),
  /** Where the caret goes first; without a point the whole text is selected. */
  aim = ref<Point | null>(null),
  /** The page as it looks while a paragraph is typed. */
  state = shallowRef<{ n: number; area: Area } | null>(null),
  painted = ref(0);
let home = ed.editTool.value;
/** Typing that began with a double-click ends where it began. */
function leave() {
  if (!paragraph.value) return;
  paragraph.value = null;
  if (home === 'arrange' && ed.editTool.value === 'text') ed.editTool.value = home;
}
async function open(b: TextBlock, e?: MouseEvent) {
  const layer = (e?.currentTarget as HTMLElement | null)?.closest('.layer')?.getBoundingClientRect();
  // A key press has no place on the page.
  const point =
    layer && e!.detail ? { x: (e!.clientX - layer.left) / props.zoom, y: (e!.clientY - layer.top) / props.zoom } : null;
  const wanted = b.index;
  if (ed.pendingText.value) {
    if (!(await ed.pendingText.value())) return;
    // The change may have moved or renumbered what follows.
    const same = (await ed.load(props.page))?.blocks.find((x) => x.text === b.text && Math.abs(x.index - wanted) < 2);
    if (!same) return;
    b = same;
  }
  const from = ed.editTool.value;
  ed.editTool.value = 'text';
  await nextTick();
  ed.failure.value = null;
  ed.picked.value = null;
  if (b.blocked) notify('This text can’t be rewritten', `${b.blocked}. It can still be moved or deleted under Arrange.`, 'error');
  else {
    aim.value = point;
    home = from;
    paragraph.value = b;
  }
}
watch(() => ed.tab.session.version, leave);
watch(ed.typeIn, (t) => {
  if (t?.page !== props.page) return;
  ed.typeIn.value = null;
  void open(t.block);
});

// Scanned text
function pickPart(i: number) {
  const s = ed.scan.value;
  if (s) s.chosen = s.chosen.includes(i) ? s.chosen.filter((x) => x !== i) : [...s.chosen, i];
}

// Single lines
const typing = ref<{ run: TextRun; text: string } | null>(null),
  box = ref<HTMLInputElement[]>([]);
async function write(run: TextRun) {
  if (ed.pendingText.value) {
    // The change moves positions on, so the next line is chosen again afterwards.
    if (!(await ed.pendingText.value())) return;
    const same = (await ed.load(props.page))?.runs.find((r) => r.index === run.index && r.text === run.text);
    if (!same) return;
    run = same;
  }
  ed.picked.value = { page: props.page, type: 'run', index: run.index };
  if (run.blocked && !ed.style.substitute) return;
  if (run.hidden) return;
  typing.value = { run, text: run.text };
  await nextTick();
  box.value[0]?.select();
}
async function commit(): Promise<boolean> {
  const t = typing.value;
  if (!t) return true;
  if (t.text === t.run.text) {
    typing.value = null;
    return true;
  }
  const ok = await ed.edit({
    op: 'replace-text',
    page: props.page,
    run: t.run.index,
    old: t.run.text,
    text: t.text,
    allowSubstitute: ed.style.substitute,
    fitWidth: ed.style.fit,
  });
  if (ok && typing.value === t) typing.value = null;
  return ok;
}
const changed = computed(() => !!typing.value && typing.value.text !== typing.value.run.text);
watch(changed, (on) => {
  if (on) ed.pendingText.value = commit;
  else if (ed.pendingText.value === commit) ed.pendingText.value = null;
});
onUnmounted(() => {
  if (ed.pendingText.value !== commit) return;
  // Scrolling far away removes the page, not what was typed on it.
  ed.pendingText.value = null;
  if (ed.open.value) void commit();
});
watch([mode, ed.editTool], async () => {
  if (paragraph.value && !(await ed.pendingText.value?.())) paragraph.value = null;
  if (await commit()) return;
  typing.value = null;
});

// Forms
const value = (f: FormField) => ed.entries[f.name] ?? f.value;
const ticked = (f: FormField) => !['', 'off', 'false'].includes(value(f).toLowerCase());
const listed = (f: FormField) => value(f).split('\n').filter(Boolean);
type EntryEl = HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement;
const active = ref<{ name: string; el: EntryEl } | null>(null),
  composing = ref(false);
function readEntry(f: FormField, el: EntryEl): string {
  if (el instanceof HTMLSelectElement) {
    if (f.typeName === 'multi-list')
      return Array.from(el.selectedOptions)
        .map((o) => o.value)
        .join('\n');
    return el.value;
  }
  return el.value;
}
function setEntry(f: FormField, v: string) {
  if (f.readOnly) return;
  if (v === f.value) delete ed.entries[f.name];
  else ed.entries[f.name] = v;
}
function writeEntry(f: FormField, el: EntryEl) {
  setEntry(f, readEntry(f, el));
}
async function commitEntry(): Promise<boolean> {
  const a = active.value;
  if (!a || composing.value) return true;
  const f = content.value?.fields.find((x) => x.name === a.name);
  if (f) writeEntry(f, a.el);
  return true;
}
function focusEntry(f: FormField, e: FocusEvent) {
  if (f.readOnly) return;
  active.value = { name: f.name, el: e.target as EntryEl };
  if (!ed.pendingText.value) ed.pendingText.value = commitEntry;
}
function blurEntry(f: FormField, e: FocusEvent) {
  const el = e.target as EntryEl;
  writeEntry(f, el);
  if (active.value?.el === el) active.value = null;
  composing.value = false;
  if (ed.pendingText.value === commitEntry) ed.pendingText.value = null;
}
function composeStart() {
  composing.value = true;
}
function composeEnd(f: FormField, e: CompositionEvent) {
  composing.value = false;
  writeEntry(f, e.target as EntryEl);
}
function stopSecret(f: FormField, e: Event) {
  if (f.typeName === 'password') e.preventDefault();
}
function leaveEntry() {
  if (!active.value) return;
  const a = active.value,
    f = content.value?.fields.find((x) => x.name === a.name);
  if (f) writeEntry(f, a.el);
  active.value = null;
  if (ed.pendingText.value === commitEntry) ed.pendingText.value = null;
}
function focusEntryByName(name: string) {
  const nodes = [...(sheet.value?.querySelectorAll<HTMLElement>('[data-field]') ?? [])].filter((el) => el.dataset.field === name);
  const el = nodes.find((n) => !('disabled' in n && (n as HTMLInputElement).disabled)) ?? nodes[0];
  if (!el) return;
  el.scrollIntoView?.({ block: 'center', inline: 'nearest' });
  el.focus({ preventScroll: true });
}
function onFocusEntry(e: Event) {
  const detail = (e as CustomEvent).detail;
  if (typeof detail === 'string') focusEntryByName(detail);
}
function keyEntry(f: FormField, e: KeyboardEvent) {
  if (e.altKey && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
    e.preventDefault();
    e.stopPropagation();
    window.dispatchEvent(
      new CustomEvent('quirehut-field-step', { detail: { name: f.name, dir: e.key === 'ArrowDown' ? 1 : -1 } }),
    );
    return;
  }
  const button = e.target instanceof HTMLButtonElement;
  if (e.key === 'Enter' && !button && (f.kind !== 'multiline' || e.ctrlKey || e.metaKey)) {
    e.preventDefault();
    e.stopPropagation();
    window.dispatchEvent(new CustomEvent('quirehut-field-step', { detail: { name: f.name, dir: e.shiftKey ? -1 : 1 } }));
  }
}
onMounted(() => window.addEventListener('quirehut-field', onFocusEntry));
onUnmounted(() => {
  window.removeEventListener('quirehut-field', onFocusEntry);
  leaveEntry();
});
watch([() => props.page, mode, () => ed.formTool.value], leaveEntry);
function remark(page: number, index: number, kind: string) {
  if (ed.eraser.value && kind === 'Ink') {
    void ed.edit({ op: 'delete-annotation', page, index });
    return;
  }
  ed.picked.value = { page, type: 'annotation', index };
}
</script>
<template>
  <div
    ref="sheet"
    class="sheet"
    :data-page="page"
    :style="{ width: `${display.width * zoom}px`, height: `${display.height * zoom}px` }"
  >
    <div class="rotor" :style="rotor">
      <TileSurface
        class="page"
        :session="ed.id"
        :version="ed.tab.session.version"
        :draft="state ?? (ed.onward.value?.page === page ? ed.onward.value : null)"
        :page="page"
        :width="size.width"
        :height="size.height"
        :zoom="zoom"
        :root="root"
        :label="`Page ${page + 1}`"
        @painted="painted = $event"
      >
        <div class="layer" :class="[gesture, mode, { copying: ed.copying.value }]" @pointerdown="down">
          <i v-for="(h, i) in found" :key="`h${i}`" class="hit" :class="{ on: h.on }" :style="at(h.area)" />
          <i v-if="speech" class="speech" :style="at(speech)" />
          <i
            v-for="(a, i) in mine"
            :key="`s${i}`"
            class="sel"
            :class="[mode === 'annotate' ? ed.noteTool.value : '']"
            :style="[at(a), mode === 'annotate' ? { '--mark': `${ed.style.mark}80` } : {}]"
          />
          <PageRulers
            v-if="mode === 'edit' && ed.style.rulers"
            :page="page"
            :zoom="zoom"
            :width="size.width"
            :height="size.height"
          />
          <template v-if="mode === 'edit' && content">
            <template v-if="ed.scan.value?.page === page">
              <button
                v-for="(s, i) in ed.scan.value.parts"
                :key="`c${i}`"
                type="button"
                class="spot run found"
                :class="{ on: ed.scan.value.chosen.includes(i) }"
                :style="at(s.area)"
                :aria-pressed="ed.scan.value.chosen.includes(i)"
                :aria-label="`Scanned text: ${s.text.slice(0, 80)}`"
                @click="pickPart(i)"
              />
            </template>
            <ArrangeLayer
              v-else-if="ed.editTool.value === 'arrange'"
              :page="page"
              :zoom="zoom"
              :width="size.width"
              :height="size.height"
              @write="
                (i, e) =>
                  open(
                    content!.blocks.find((b) => b.index === i)!,
                    e,
                  )
              "
            />
            <template v-else-if="ed.editTool.value === 'text'">
              <button
                v-for="b in content.blocks"
                :key="`b${b.index}`"
                type="button"
                class="spot run"
                :class="{ blocked: b.blocked, stale: stale(b) }"
                :style="at(b.area)"
                :title="b.blocked && `This text can’t be rewritten: ${b.blocked}`"
                :aria-label="`Edit paragraph: ${b.text}`"
                @click="open(b, $event)"
              />
              <TextEditor
                v-if="paragraph"
                :key="paragraph.index"
                :page="page"
                :block="paragraph"
                :zoom="zoom"
                :width="size.width"
                :height="size.height"
                :at="aim"
                :painted="painted"
                @drawn="state = $event"
                @close="leave"
              />
            </template>
            <button
              v-for="r in ed.editTool.value === 'lines' ? content.runs.filter((x) => !x.hidden && x.text.trim()) : []"
              :key="`r${r.index}`"
              type="button"
              class="spot run"
              :class="{
                blocked: r.blocked,
                on: ed.picked.value?.type === 'run' && ed.picked.value.index === r.index && ed.picked.value.page === page,
              }"
              :style="at(r.area)"
              :aria-label="`Edit text: ${r.text}`"
              @click="write(r)"
            />
            <input
              v-for="t in typing ? [typing] : []"
              :key="t.run.index"
              ref="box"
              v-model="t.text"
              class="typing"
              :aria-label="`Replace “${t.run.text}”`"
              :style="{
                ...at(t.run.area),
                width: `${Math.max(t.run.area.w * zoom + 14, t.text.length * t.run.size * zoom * 0.52 + 20)}px`,
                fontSize: `${t.run.size * zoom}px`,
                fontWeight: /bold/i.test(t.run.font) ? 700 : 400,
                fontFamily:
                  /times|serif|roman|georgia/i.test(t.run.font) && !/sans/i.test(t.run.font)
                    ? 'Liberation Serif, Times New Roman, serif'
                    : 'Liberation Sans, Arial, sans-serif',
              }"
              @keydown.enter.prevent="commit"
              @keydown.esc.stop="typing = null"
            />
          </template>
          <template v-if="mode === 'annotate' && content"
            ><button
              v-for="a in content.annotations"
              :key="`a${a.index}`"
              type="button"
              class="spot remark"
              :class="{
                on: ed.picked.value?.type === 'annotation' && ed.picked.value.index === a.index && ed.picked.value.page === page,
                erase: ed.eraser.value && a.kind === 'Ink',
              }"
              :style="at(a.area)"
              :aria-label="`${a.kind} comment: ${a.contents}`"
              @click="remark(page, a.index, a.kind)"
          /></template>
          <template v-if="mode === 'form' && content && ed.formTool.value === 'fill'">
            <template v-for="(f, i) in content.fields" :key="`${f.name}-${f.typeName}-${f.area.x}-${f.area.y}-${i}`">
              <textarea
                v-if="f.kind === 'multiline'"
                class="entry"
                :data-field="f.name"
                :style="[at(f.area), { fontSize: `${11 * zoom}px` }]"
                :value="value(f)"
                :disabled="f.readOnly"
                :aria-label="f.label || f.name"
                :required="f.required"
                @keydown="keyEntry(f, $event)"
                @input="writeEntry(f, $event.target as EntryEl)"
                @focus="focusEntry(f, $event)"
                @blur="blurEntry(f, $event)"
                @compositionstart="composeStart"
                @compositionend="composeEnd(f, $event)"
              />
              <select
                v-else-if="f.typeName === 'multi-list'"
                class="entry listbox"
                multiple
                :data-field="f.name"
                :size="Math.max(2, f.options.length)"
                :style="[at(f.area), { fontSize: `${11 * zoom}px` }]"
                :disabled="f.readOnly"
                :aria-label="f.label || f.name"
                @keydown="keyEntry(f, $event)"
                @change="writeEntry(f, $event.target as EntryEl)"
                @focus="focusEntry(f, $event)"
                @blur="blurEntry(f, $event)"
              >
                <option v-for="o in f.options" :key="o" :value="o" :selected="listed(f).includes(o)">
                  {{ o }}
                </option>
              </select>
              <select
                v-else-if="f.kind === 'list'"
                class="entry listbox"
                :data-field="f.name"
                :size="Math.max(2, Math.min(8, f.options.length + 1))"
                :style="[at(f.area), { fontSize: `${11 * zoom}px` }]"
                :value="value(f)"
                :disabled="f.readOnly"
                :aria-label="f.label || f.name"
                @keydown="keyEntry(f, $event)"
                @change="writeEntry(f, $event.target as EntryEl)"
                @focus="focusEntry(f, $event)"
                @blur="blurEntry(f, $event)"
              >
                <option value="" />
                <option v-for="o in f.options" :key="o" :value="o">{{ o }}</option>
              </select>
              <template v-else-if="f.kind === 'dropdown'">
                <input
                  v-if="f.typeName === 'editable-dropdown'"
                  class="entry"
                  :data-field="f.name"
                  :list="`${f.name}-choices-${i}`"
                  :style="[at(f.area), { fontSize: `${Math.min(12, f.area.h * 0.62) * zoom}px` }]"
                  :value="value(f)"
                  :disabled="f.readOnly"
                  :aria-label="f.label || f.name"
                  @keydown="keyEntry(f, $event)"
                  @input="writeEntry(f, $event.target as EntryEl)"
                  @focus="focusEntry(f, $event)"
                  @blur="blurEntry(f, $event)"
                  @compositionstart="composeStart"
                  @compositionend="composeEnd(f, $event)"
                />
                <datalist v-if="f.typeName === 'editable-dropdown'" :id="`${f.name}-choices-${i}`">
                  <option v-for="o in f.options" :key="o" :value="o" />
                </datalist>
                <select
                  v-else
                  class="entry"
                  :data-field="f.name"
                  :style="[at(f.area), { fontSize: `${11 * zoom}px` }]"
                  :value="value(f)"
                  :disabled="f.readOnly"
                  :aria-label="f.label || f.name"
                  @keydown="keyEntry(f, $event)"
                  @change="writeEntry(f, $event.target as EntryEl)"
                  @focus="focusEntry(f, $event)"
                  @blur="blurEntry(f, $event)"
                >
                  <option value="" />
                  <option v-for="o in f.options" :key="o" :value="o">{{ o }}</option>
                </select>
              </template>
              <input
                v-else-if="f.kind === 'text' || f.kind === 'date'"
                class="entry"
                :data-field="f.name"
                :type="f.typeName === 'password' ? 'password' : 'text'"
                :style="[at(f.area), { fontSize: `${Math.min(12, f.area.h * 0.62) * zoom}px` }]"
                :value="value(f)"
                :disabled="f.readOnly"
                :aria-label="f.label || f.name"
                :required="f.required"
                :maxlength="f.rule?.longest ?? undefined"
                :placeholder="f.typeName === 'date' ? (f.rule?.date ?? '') : undefined"
                :spellcheck="f.typeName === 'password' ? false : undefined"
                :autocomplete="f.typeName === 'password' ? 'off' : undefined"
                @keydown="keyEntry(f, $event)"
                @input="writeEntry(f, $event.target as EntryEl)"
                @focus="focusEntry(f, $event)"
                @blur="blurEntry(f, $event)"
                @compositionstart="composeStart"
                @compositionend="composeEnd(f, $event)"
                @copy="stopSecret(f, $event)"
                @cut="stopSecret(f, $event)"
              />
              <button
                v-else-if="f.typeName === 'radio'"
                type="button"
                role="radio"
                class="entry tick radio"
                :data-field="f.name"
                :aria-checked="value(f) === (f.options[0] ?? '')"
                :style="at(f.area)"
                :disabled="f.readOnly"
                :aria-label="`${f.label || f.name}: ${f.options[0] ?? ''}`"
                @keydown="keyEntry(f, $event)"
                @click="setEntry(f, f.options[0] ?? '')"
              >
                <svg v-if="value(f) === f.options[0] && f.options[0]" viewBox="0 0 24 24">
                  <circle cx="12" cy="12" r="5" />
                </svg>
              </button>
              <button
                v-else-if="f.kind === 'checkbox'"
                type="button"
                role="checkbox"
                class="entry tick"
                :data-field="f.name"
                :aria-checked="ticked(f)"
                :style="at(f.area)"
                :disabled="f.readOnly"
                :aria-label="f.label || f.name"
                @keydown="keyEntry(f, $event)"
                @click="setEntry(f, ticked(f) ? 'Off' : (f.options[0] ?? 'Yes'))"
              >
                <svg v-if="ticked(f)" viewBox="0 0 24 24"><path d="M5 12.5 10 17.5 19 7" /></svg>
              </button>
              <div
                v-else-if="f.typeName === 'signature'"
                class="entry signature"
                :style="at(f.area)"
                role="note"
                :aria-label="`Signature field: ${f.label || f.name}. Use Sign PDF to add a signature`"
                title="Use Sign PDF to add a signature"
              >
                Signature
              </div>
            </template>
          </template>
          <template v-if="mode === 'redact'"
            ><AreaBox
              v-for="x in marks"
              :key="x.i"
              class="mark"
              :area="x.m.area"
              :zoom="zoom"
              :max-w="size.width"
              :max-h="size.height"
              :label="`Redaction ${x.i + 1}`"
              @change="ed.marks.value[x.i] = { page, area: $event }"
          /></template>
          <template v-if="draft">
            <svg v-if="draft.points.length" class="ink" :viewBox="`0 0 ${size.width} ${size.height}`">
              <path
                :d="line(draft.points, draft.breaks)"
                :stroke="mode === 'annotate' ? ed.style.mark : ed.style.colour"
                :stroke-width="mode === 'annotate' ? NOTE_LINE : ed.style.width"
              />
            </svg>
            <AreaBox
              v-else
              :area="draft.area"
              :zoom="zoom"
              :max-w="size.width"
              :max-h="size.height"
              :fixed="mode === 'annotate' && ed.noteTool.value === 'note'"
              label="New item"
              @change="ed.draft.value = { ...draft!, area: $event }"
            >
              <div
                v-if="
                  (mode === 'add' && ed.addTool.value === 'text') || (mode === 'annotate' && ed.noteTool.value === 'free-text')
                "
                class="ghost"
                :style="
                  mode === 'annotate'
                    ? { fontSize: `${NOTE_TEXT * zoom}px`, color: ed.style.mark }
                    : { fontSize: `${ed.style.size * zoom}px`, color: ed.style.colour, fontWeight: ed.style.bold ? 700 : 400 }
                "
              >
                {{ ed.style.text || 'Type in the panel' }}
              </div>
              <svg
                v-else-if="mode === 'add' && (ed.addTool.value === 'rectangle' || ed.addTool.value === 'ellipse')"
                class="shape"
              >
                <component
                  :is="ed.addTool.value === 'ellipse' ? 'ellipse' : 'rect'"
                  v-bind="
                    ed.addTool.value === 'ellipse'
                      ? { cx: '50%', cy: '50%', rx: '50%', ry: '50%' }
                      : { width: '100%', height: '100%' }
                  "
                  :fill="ed.style.fill || 'none'"
                  :stroke="ed.style.colour"
                  :stroke-width="ed.style.width * zoom"
                  :opacity="ed.style.opacity"
                />
              </svg>
            </AreaBox>
          </template>
          <i v-if="live" class="live" :class="{ black: mode === 'redact' }" :style="at(live)" />
          <svg v-if="trace.length" class="ink" :viewBox="`0 0 ${size.width} ${size.height}`">
            <path
              :d="line(trace)"
              :stroke="mode === 'annotate' ? ed.style.mark : ed.style.colour"
              :stroke-width="mode === 'annotate' ? NOTE_LINE : ed.style.width"
            />
          </svg>
        </div>
        <OriginalView
          v-if="ed.comparing.value !== null"
          :page="page"
          :zoom="zoom"
          :width="size.width"
          :height="size.height"
          :root="root"
        />
      </TileSurface>
    </div>
  </div>
</template>
<style scoped>
.sheet {
  position: relative;
  flex: none;
}
.rotor {
  position: absolute;
  left: 50%;
  top: 50%;
  transform-origin: center;
}
.page {
  box-shadow: var(--shadow-2);
}
.layer {
  position: absolute;
  inset: 0;
}
.layer.copying {
  cursor: crosshair;
}
.words {
  cursor: text;
}
.box,
.stroke,
.point {
  cursor: crosshair;
}
.box,
.stroke {
  touch-action: none;
}
.hit,
.sel,
.live {
  position: absolute;
  pointer-events: none;
}
.hit {
  background: rgb(255 208 60 / 0.45);
  mix-blend-mode: multiply;
}
.hit.on {
  background: rgb(255 140 30 / 0.6);
  outline: 2px solid #c05a00;
}
.speech {
  position: absolute;
  pointer-events: none;
  background: rgb(255 216 77 / 0.35);
  mix-blend-mode: multiply;
  outline: 2px solid rgb(160 106 0 / 0.55);
  border-radius: 2px;
}
.sel {
  background: rgb(26 127 212 / 0.28);
  mix-blend-mode: multiply;
}
.sel.highlight {
  background: var(--mark);
}
.sel.underline,
.sel.squiggly {
  background: none;
  border-bottom: 2px solid var(--mark);
}
.live {
  outline: 1.5px dashed #1a7fd4;
  background: rgb(26 127 212 / 0.12);
}
.live.black {
  background: rgb(0 0 0 / 0.55);
  outline-color: #000;
}
.spot {
  position: absolute;
  border-radius: 2px;
}
.run.stale {
  visibility: hidden;
}
.run {
  cursor: text;
  box-shadow: 0 0 0 1px rgb(26 127 212 / 0.28);
}
.run:hover {
  background: rgb(26 127 212 / 0.12);
  box-shadow: 0 0 0 1.5px #1a7fd4;
}
.run.blocked {
  box-shadow: 0 0 0 1px rgb(150 110 40 / 0.35);
}
.run.on,
.remark.on {
  box-shadow: 0 0 0 2px #1a7fd4;
}
.remark:hover {
  box-shadow: 0 0 0 2px rgb(26 127 212 / 0.6);
}
.remark.erase {
  cursor: crosshair;
  box-shadow: 0 0 0 2px var(--danger);
}
.typing {
  position: absolute;
  padding: 0;
  margin: 0;
  border: 0;
  background: #fff;
  color: #111;
  line-height: 1;
  box-shadow:
    0 0 0 2px #1a7fd4,
    0 4px 14px rgb(0 0 0 / 0.2);
  z-index: 3;
  outline: none;
}
.entry {
  position: absolute;
  padding: 0 4px;
  margin: 0;
  border: 1px solid #1a7fd4;
  background: #eef5fc;
  color: #111;
  border-radius: 2px;
  resize: none;
}
.entry:disabled {
  background: #eee;
  border-color: #aaa;
}
.entry.listbox {
  padding: 0;
}
.entry.radio {
  border-radius: 50%;
}
.entry.signature {
  display: grid;
  place-items: center;
  background: #f3f4f6;
  border-style: dashed;
  color: #555;
  font-size: 11px;
}
.tick {
  padding: 0;
}
.tick svg {
  width: 100%;
  height: 100%;
}
.tick path {
  fill: none;
  stroke: #111;
  stroke-width: 3.5;
}
.tick circle {
  fill: #111;
  stroke: none;
}
.mark {
  background: rgb(0 0 0 / 0.72);
  outline-color: #000;
}
.mark :deep(.h) {
  opacity: 0;
}
.mark:hover :deep(.h),
.mark:focus-within :deep(.h) {
  opacity: 1;
}
.ink {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  pointer-events: none;
}
.ink path {
  fill: none;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.ghost {
  overflow: hidden;
  height: 100%;
  line-height: 1.2;
  white-space: pre-wrap;
  font-family: 'Liberation Sans', Arial, sans-serif;
  pointer-events: none;
}
.shape {
  width: 100%;
  height: 100%;
  overflow: visible;
  pointer-events: none;
}
</style>
