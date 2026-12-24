<script setup lang="ts">
/**
 * Types into a paragraph where it stands. What is seen is always the page as the engine lays it out;
 * a hidden text field only takes the keys, and the caret and selection are drawn from the engine's positions.
 */
import { computed, inject, nextTick, onBeforeUnmount, onMounted, reactive, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { Operation } from '@/bindings/Operation';
import type { Point } from '@/bindings/Point';
import type { TextBlock } from '@/bindings/TextBlock';
import type { TextDraft } from '@/bindings/TextDraft';
import { asError, call } from '@/lib/bridge';
import { clip, editorKey, type TextControl } from '@/lib/editor';
import { changes, joined, lookOf, pieceAt, restyle, split, type Look, type Piece } from '@/lib/richtext';
import {
  covered,
  difference,
  endOf,
  fromHtml,
  hit,
  onPage,
  slice,
  splice,
  spotOf,
  typedPiece,
  vertical,
  wordAround,
} from '@/lib/typing';
import TextBar from './TextBar.vue';
const props = defineProps<{
  page: number;
  block: TextBlock;
  zoom: number;
  width: number;
  height: number;
  at: Point | null;
  painted: number;
}>();
const emit = defineEmits<{ close: []; drawn: [{ n: number; area: Area } | null] }>();
const ed = inject(editorKey)!,
  field = useTemplateRef<HTMLTextAreaElement>('field'),
  block = props.block,
  spans = block.spans;

interface State {
  list: Piece[];
  from: number;
  to: number;
  align: TextControl['state']['align'];
  leading: number;
  fit: TextControl['state']['fit'];
  next: TextControl['state']['next'];
  area: Area | null;
}
const list = shallowRef(split(block.text, spans)),
  text = computed(() => joined(list.value));
const from = ref(0),
  to = ref(0),
  /** The end that moves while selecting. */
  back = ref(false),
  focused = ref(false),
  /** What the next typed characters look like, when it was changed without a selection. */
  next = shallowRef<Look | null>(null),
  area = ref<Area | null>(null),
  drawn = shallowRef<TextDraft | null>(null);
const state = reactive<TextControl['state']>({
  look: lookOf(list.value[0], spans),
  align: block.align,
  leading: Math.round(block.leading * 10) / 10,
  fit: 'wrap',
  dirty: false,
  missing: [],
  problem: '',
  meets: '',
  over: 0,
  next: null,
  undo: false,
  redo: false,
  selected: 0,
});
const head = computed(() => (back.value ? from.value : to.value));

// Undo inside the paragraph
const past: State[] = [],
  future: State[] = [];
let kind = '',
  when = 0;
const now = (): State => ({
  list: list.value,
  from: from.value,
  to: to.value,
  align: state.align,
  leading: state.leading,
  fit: state.fit,
  next: state.next,
  area: area.value,
});
/** Remembers the state before a change; letters typed in one go become one step. */
function keep(what: string) {
  const t = performance.now();
  if (what !== 'type' || kind !== 'type' || t - when > 1200) past.push(now());
  if (past.length > 300) past.shift();
  future.length = 0;
  kind = what;
  when = t;
}
function restore(s: State) {
  list.value = s.list;
  Object.assign(state, { align: s.align, leading: s.leading, fit: s.fit, next: s.next });
  area.value = s.area;
  kind = '';
  next.value = null;
  select(s.from, s.to);
  changed();
}
function step(a: State[], b: State[]) {
  const s = a.pop();
  if (!s) return;
  b.push(now());
  restore(s);
}
const undo = () => step(past, future),
  redo = () => step(future, past);

// Selection
function select(a: number, b: number, toward = false) {
  const n = text.value.length,
    clamp = (v: number) => Math.max(0, Math.min(n, v));
  [from.value, to.value] = [Math.min(clamp(a), clamp(b)), Math.max(clamp(a), clamp(b))];
  back.value = toward && from.value !== to.value;
  const f = field.value;
  if (f) {
    if (f.value !== text.value) f.value = text.value;
    f.setSelectionRange(from.value, to.value, back.value ? 'backward' : 'forward');
  }
  look();
}
function look() {
  state.look = { ...lookOf(pieceAt(list.value, from.value, to.value), spans), ...next.value };
  state.selected = to.value - from.value;
}
function follow() {
  const f = field.value;
  if (!f || document.activeElement !== f || f.value !== text.value) return;
  const [a, b, d] = [f.selectionStart, f.selectionEnd, f.selectionDirection === 'backward'];
  if (a === from.value && b === to.value && d === back.value) return;
  [from.value, to.value, back.value] = [a, b, d];
  next.value = null;
  goal = null;
  kind = '';
  look();
}

// Changes
function typed(e: Event) {
  const f = field.value!,
    d = difference(text.value, f.value, f.selectionStart);
  if (!d.text && d.from === d.to) return;
  keep((e as InputEvent).inputType?.startsWith('insertFromPaste') ? 'paste' : 'type');
  list.value = splice(list.value, d.from, d.to, d.text ? [typedPiece(list.value, d.from, d.to, d.text, next.value)] : []);
  next.value = null;
  [from.value, to.value, back.value] = [f.selectionStart, f.selectionEnd, false];
  look();
  changed();
}
function put(add: Piece[]) {
  keep('paste');
  const at = from.value + joined(add).length;
  list.value = splice(list.value, from.value, to.value, add);
  select(at, at);
  changed();
}
function set(change: Look) {
  if (from.value === to.value) {
    // Counts for what is typed next.
    next.value = { ...next.value, ...change };
    look();
    if (!text.value) return;
    field.value?.focus({ preventScroll: true });
    return;
  }
  keep('look');
  list.value = restyle(list.value, from.value, to.value, change, spans);
  look();
  changed();
}
function shape(change: Partial<Pick<TextControl['state'], 'align' | 'leading' | 'fit'>>) {
  keep('shape');
  Object.assign(state, change);
  changed();
}
const original = JSON.stringify(what(true));
function what(plain = false): Operation {
  const a = area.value;
  return {
    op: 'edit-text',
    page: props.page,
    block: block.index,
    linked: block.linked.length ? block.linked : undefined,
    old: block.text,
    text: text.value,
    styles: changes(list.value, spans),
    align: state.align === block.align ? undefined : state.align,
    leading: Math.abs(state.leading - block.leading) < 0.06 ? undefined : state.leading,
    area: a ?? undefined,
    allowSubstitute: !plain && waiting.value.length === 0,
    push: plain || ed.style.push,
    fit: state.fit,
    next: state.next ?? undefined,
  };
}
const edited = () => JSON.stringify({ ...what(true) }) !== original;

// What the page looks like with the change
const waiting = computed(() => state.missing.filter((m) => !ed.style.substitute && !ed.approved.has(m.font)));
let asking = false,
  again = false,
  count = 0,
  alive = true;
function changed() {
  state.dirty = edited();
  state.undo = past.length > 0;
  state.redo = future.length > 0;
  void draw();
}
const settled = (n: number) =>
  new Promise<void>((done) => {
    const stop = watch(
      () => props.painted,
      (p) => p >= n && end(),
    );
    const timer = setTimeout(end, 400);
    function end() {
      stop();
      clearTimeout(timer);
      done();
    }
    if (props.painted >= n) end();
  });
/** One request at a time; whatever was typed meanwhile goes into the next. */
async function draw() {
  if (asking) {
    again = true;
    return;
  }
  asking = true;
  try {
    do {
      again = false;
      const said = text.value;
      if (!said.trim()) break;
      try {
        const d = await call('draft', { session: ed.id, op: what() });
        if (!alive || !d) return;
        state.problem = '';
        state.missing = d.missing;
        drawn.value = d;
        state.over = d.over;
        state.meets = d.warnings.find((w) => w.code === 'text-overflow')?.detail ?? '';
        const n = state.dirty ? ++count + base : 0;
        ed.onward.value = n && d.carried ? { page: d.carried.page, n, area: d.carried.changed } : null;
        emit('drawn', n ? { n, area: d.changed } : null);
        if (n) await settled(n);
      } catch (e) {
        if (!alive) return;
        const x = asError(e);
        if (x.code !== 'unsupportedFont' && x.code !== 'unsupportedEdit') {
          ed.failure.value = x;
          return;
        }
        ed.onward.value = null;
        state.problem =
          x.code === 'unsupportedFont'
            ? `No font here has ${/“.*”/.exec(x.detail)?.[0] ?? 'these characters'}. You can add a font file under Font.`
            : x.detail;
      }
    } while (again && alive && !applying);
  } finally {
    asking = false;
  }
}
/** Numbers never repeat, so a picture of an earlier paragraph is not taken for this one. */
const base = Math.floor(performance.now()) * 1000;

/** Set while the change is being made, so that closing the page does not make it a second time. */
let applying = false;
let discarded = false;
function cancel() {
  discarded = true;
  emit('close');
}
async function apply(): Promise<boolean> {
  if (!edited()) {
    emit('close');
    return true;
  }
  if (waiting.value.length) {
    state.problem = '';
    await nextTick();
    document.querySelector<HTMLElement>('.textbar .ask button')?.focus();
    return false;
  }
  applying = true;
  const ok = await ed.edit(what());
  applying = ok;
  if (ok) emit('close');
  else field.value?.focus({ preventScroll: true });
  return ok;
}
function approve(font: string, use?: string) {
  if (!use) {
    ed.approved.add(font);
    changed();
    return;
  }
  // Another font for just the words that need one.
  const m = state.missing.find((x) => x.font === font);
  if (!m) return;
  keep('look');
  let at = 0;
  let out = list.value;
  for (const p of list.value) {
    if (lookOf(p, spans).font === font)
      for (let i = 0; i < p.text.length; i++)
        if (m.text.includes(p.text[i]!)) {
          const [a, b] = wordAround(text.value, at + i);
          out = restyle(out, Math.max(a, at), Math.min(b, at + p.text.length), { font: use }, spans);
        }
    at += p.text.length;
  }
  list.value = out;
  look();
  changed();
}
function onward(to: TextControl['state']['next']) {
  keep('onward');
  state.next = to;
  field.value?.focus({ preventScroll: true });
  changed();
}
const control: TextControl = {
  page: props.page,
  onward,
  block,
  state,
  set,
  shape,
  apply,
  cancel,
  undo,
  redo,
  approve,
  waiting,
  paint,
};
/** Takes the look of the selection along, or puts it down on another one. */
function paint() {
  ed.painter.value = ed.painter.value ? null : { ...state.look };
  field.value?.focus({ preventScroll: true });
}
function brush() {
  const p = ed.painter.value;
  if (!p) return;
  if (from.value === to.value) select(...wordAround(text.value, head.value));
  ed.painter.value = null;
  set(p);
}

// Keys
let goal: number | null = null;
let interacted = false;
function key(e: KeyboardEvent) {
  interacted = true;
  const mod = e.ctrlKey || e.metaKey,
    k = e.key.toLowerCase(),
    lines = drawn.value?.lines ?? [],
    angle = drawn.value?.angle ?? 0;
  const done = () => {
    e.preventDefault();
    e.stopPropagation();
  };
  const go = (at: number) => {
    const fixed = back.value ? to.value : from.value;
    if (e.shiftKey) select(fixed, at, at < fixed);
    else select(at, at);
    next.value = null;
    kind = '';
    done();
  };
  if (e.isComposing) return;
  if (e.key === 'Escape') {
    done();
    if (ed.painter.value) ed.painter.value = null;
    else cancel();
  } else if (mod && e.key === 'Enter') {
    done();
    void apply();
  } else if (mod && !e.altKey && k === 'z') {
    done();
    if (e.shiftKey) redo();
    else undo();
  } else if (mod && !e.altKey && k === 'y') {
    done();
    redo();
  } else if (mod && !e.altKey && !e.shiftKey && (k === 'b' || k === 'i' || k === 'u')) {
    done();
    if (k === 'b') set({ bold: !state.look.bold });
    else if (k === 'i') set({ italic: !state.look.italic });
    else set({ underline: !state.look.underline });
  } else if (mod && !e.altKey && (e.key === '=' || e.key === '+')) {
    done();
    const s = e.shiftKey || e.key === '+' ? 'raised' : 'lowered';
    set({ script: state.look.script === s ? 'normal' : s });
  } else if (lines.length && !e.altKey && !mod && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
    const v = vertical(lines, angle, head.value, e.key === 'ArrowUp' ? -1 : 1, goal, text.value);
    go(v.at);
    goal = v.goal;
  } else if ((mod || !lines.length) && !e.altKey && (e.key === 'Home' || e.key === 'End')) {
    // Before the first layout macOS can scroll the paragraph right off the page.
    go(e.key === 'Home' ? 0 : text.value.length);
  } else if (lines.length && !mod && !e.altKey && (e.key === 'Home' || e.key === 'End')) {
    const i = spotOf(lines, head.value).line;
    go(e.key === 'Home' ? lines[i]!.from : endOf(lines, i, text.value));
  } else if (e.key === 'Tab') {
    // A paragraph has no tabs of its own; the key moves on as elsewhere.
    void apply();
  } else goal = null;
}
function copy(e: ClipboardEvent) {
  if (from.value === to.value || !e.clipboardData) return;
  const part = slice(list.value, from.value, to.value);
  clip.value = { text: joined(part), parts: part.map((p) => ({ text: p.text, look: lookOf(p, spans) })) };
  e.clipboardData.setData('text/plain', clip.value.text);
  e.preventDefault();
  if (e.type === 'cut') {
    keep('cut');
    const at = from.value;
    list.value = splice(list.value, from.value, to.value, []);
    select(at, at);
    changed();
  }
}
let plain = false;
function paste(e: ClipboardEvent) {
  const t = e.clipboardData?.getData('text/plain').replace(/\r\n?/g, '\n') ?? '',
    html = e.clipboardData?.getData('text/html') ?? '';
  const only = plain;
  plain = false;
  if (only || !e.clipboardData) return;
  const like = typedPiece(list.value, from.value, to.value, ''),
    was = lookOf(like, spans);
  const pieces = (parts: { text: string; set: Look }[]) =>
    parts.map(({ text: s, set: l }) => {
      const p: Piece = { ...like, text: s, set: { ...like.set }, typed: true };
      for (const [k, v] of Object.entries(l) as [keyof Look, never][]) if (v !== undefined && was[k] !== v) p.set[k] = v;
      return p;
    });
  if (clip.value && clip.value.text === t) {
    e.preventDefault();
    put(pieces(clip.value.parts.map((p) => ({ text: p.text, set: p.look }))));
  } else if (html) {
    const parts = fromHtml(html);
    if (!parts.length) return;
    e.preventDefault();
    put(pieces(parts));
  }
}
function pastePlain(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key.toLowerCase() === 'v') plain = true;
}

// Pointer
function press(e: PointerEvent) {
  interacted = true;
  if (e.button !== 0) return;
  const lines = drawn.value?.lines;
  e.preventDefault();
  e.stopPropagation();
  field.value?.focus({ preventScroll: true });
  if (!lines) return;
  const el = e.currentTarget as HTMLElement,
    page = el.parentElement!.getBoundingClientRect(),
    angle = drawn.value!.angle;
  const spot = (m: PointerEvent) =>
    hit(lines, angle, (m.clientX - page.left) / props.zoom, (m.clientY - page.top) / props.zoom, text.value);
  const p = spot(e),
    unit = (at: number): [number, number] => {
      if (e.detail === 2) return wordAround(text.value, at);
      if (e.detail === 3) {
        const l = lines[spotOf(lines, at).line]!;
        return [l.from, l.to];
      }
      return e.detail > 3 ? [0, text.value.length] : [at, at];
    };
  const fixed = back.value ? to.value : from.value,
    start: [number, number] = e.shiftKey ? [fixed, fixed] : unit(p);
  const drag = (at: number) => {
    const [a, b] = unit(at);
    if (a < start[0]) select(start[1], a, true);
    else select(start[0], b);
  };
  drag(p);
  next.value = null;
  goal = null;
  kind = '';
  el.setPointerCapture(e.pointerId);
  const move = (m: PointerEvent) => drag(spot(m));
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('lostpointercapture', up);
    brush();
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('lostpointercapture', up);
}
/** Drags a side of the text box; the words wrap again as it moves. */
function widen(e: PointerEvent, side: 'left' | 'right') {
  const el = e.currentTarget as HTMLElement,
    a = frame.value,
    x = e.clientX;
  e.preventDefault();
  e.stopPropagation();
  el.setPointerCapture(e.pointerId);
  let first = true;
  const move = (m: PointerEvent) => {
    const d = (m.clientX - x) / props.zoom;
    if (first && Math.abs(d) < 1) return;
    if (first) keep('box');
    first = false;
    const l = side === 'left' ? Math.max(0, Math.min(a.x + a.w - 18, a.x + d)) : a.x,
      r = side === 'right' ? Math.min(props.width, Math.max(a.x + 18, a.x + a.w + d)) : a.x + a.w;
    area.value = { ...block.area, x: l, w: r - l };
    changed();
  };
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('lostpointercapture', up);
    field.value?.focus({ preventScroll: true });
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('lostpointercapture', up);
}

onMounted(async () => {
  ed.text.value = control;
  ed.pendingText.value = apply;
  document.addEventListener('selectionchange', follow);
  field.value?.focus({ preventScroll: true });
  select(0, block.text.length);
  await draw();
  const d = drawn.value;
  if (!alive || !d) return;
  if (props.at && !state.dirty && !interacted) {
    const p = hit(d.lines, d.angle, props.at.x, props.at.y, text.value);
    select(p, p);
    brush();
  }
});
onBeforeUnmount(() => {
  document.removeEventListener('selectionchange', follow);
  if (ed.text.value === control) ed.text.value = null;
  emit('drawn', null);
  ed.onward.value = null;
  if (ed.pendingText.value === apply) {
    ed.pendingText.value = null;
    // Scrolling far away removes the page, not what was typed on it.
    if (ed.open.value && !discarded && !applying && edited() && !waiting.value.length) void ed.edit(what());
  }
  alive = false;
  if (ed.open.value) void call('draft', { session: ed.id }).catch(() => null);
});
watch(
  () => ed.style.push,
  () => state.dirty && changed(),
);

// Drawing
const px = (v: number) => `${v * props.zoom}px`;
const frame = computed<Area>(() => {
  const a = drawn.value?.area ?? block.area,
    b = area.value;
  return b ? { ...a, x: b.x, w: b.w } : a;
});
const boxes = computed(() => {
  const d = drawn.value;
  if (!d) return [];
  return covered(d.lines, from.value, to.value).map((c) => {
    const l = d.lines[c.line]!,
      p = onPage(l, d.angle, c.a, -l.up);
    return {
      left: px(p.x),
      top: px(p.y),
      width: px(Math.max(0.6, c.b - c.a)),
      height: px(l.up + l.down),
      rotate: `${d.angle}deg`,
    };
  });
});
const caret = computed(() => {
  const d = drawn.value;
  if (!d?.lines.length || from.value !== to.value) return null;
  const s = spotOf(d.lines, head.value),
    l = d.lines[s.line]!,
    p = onPage(l, d.angle, s.u, -l.up);
  return { left: px(p.x), top: px(p.y), height: px(l.up + l.down), rotate: `${d.angle}deg` };
});
/** The key field sits at the caret, so that input windows of the system open there. */
const spot = computed(() => {
  const d = drawn.value;
  if (!d?.lines.length) return { left: px(block.area.x), top: px(block.area.y) };
  const s = spotOf(d.lines, head.value),
    p = onPage(d.lines[s.line]!, d.angle, s.u);
  return { left: px(p.x), top: px(p.y) };
});
const upright = computed(() => Math.abs((drawn.value?.angle ?? block.angle) % 360) < 0.5);
</script>
<template>
  <div class="edit">
    <div
      class="hold"
      :class="{ brush: ed.painter.value }"
      :style="{ left: px(frame.x - 3), top: px(frame.y - 2), width: px(frame.w + 6), height: px(frame.h + 4) }"
      @pointerdown="press"
    />
    <i v-for="(b, i) in boxes" :key="i" class="sel" :class="{ away: !focused }" :style="b" />
    <i v-if="caret && focused" :key="`${from}.${text.length}`" class="caret" :style="caret" />
    <textarea
      ref="field"
      class="keys"
      :style="spot"
      :aria-label="`Paragraph text: ${block.text.slice(0, 60)}`"
      autocomplete="off"
      autocorrect="off"
      autocapitalize="off"
      spellcheck="false"
      wrap="off"
      @input="typed"
      @keydown="(pastePlain($event), key($event))"
      @copy="copy"
      @cut="copy"
      @paste="paste"
      @focus="focused = true"
      @blur="focused = false"
    />
    <template v-if="upright && !block.linked.length">
      <span
        class="side"
        title="Drag to change the text width"
        :style="{ left: px(frame.x - 3), top: px(frame.y + frame.h / 2) }"
        @pointerdown="widen($event, 'left')"
      />
      <span
        class="side"
        title="Drag to change the text width"
        :style="{ left: px(frame.x + frame.w + 3), top: px(frame.y + frame.h / 2) }"
        @pointerdown="widen($event, 'right')"
      />
    </template>
    <TextBar :control="control" :area="frame" :zoom="zoom" :width="width" />
  </div>
</template>
<style scoped>
.edit {
  position: absolute;
  inset: 0;
  z-index: 3;
  pointer-events: none;
}
.hold {
  position: absolute;
  cursor: text;
  pointer-events: auto;
  border-radius: 2px;
  outline: 1px solid #1a7fd4;
  touch-action: none;
}
.brush {
  cursor: copy;
}
.sel,
.caret {
  position: absolute;
  transform-origin: 0 0;
}
.sel {
  background: rgb(26 127 212 / 0.3);
  mix-blend-mode: multiply;
}
.sel.away {
  background: rgb(110 120 130 / 0.25);
}
.caret {
  width: 0;
  border-left: 1.5px solid #000;
  box-shadow: 0 0 0 0.5px rgb(255 255 255 / 0.8);
  margin-left: -0.75px;
  animation: blink 1.06s steps(1) infinite;
}
@keyframes blink {
  50% {
    opacity: 0;
  }
}
@media (prefers-reduced-motion: reduce) {
  .caret {
    animation: none;
  }
}
.keys {
  position: absolute;
  width: 2px;
  height: 1em;
  padding: 0;
  margin: 0;
  border: 0;
  outline: none;
  opacity: 0;
  resize: none;
  overflow: hidden;
  white-space: pre;
}
.side {
  position: absolute;
  width: 9px;
  height: 22px;
  translate: -50% -50%;
  border-radius: 5px;
  background: #fff;
  border: 1.5px solid #1a7fd4;
  cursor: ew-resize;
  pointer-events: auto;
  touch-action: none;
}
</style>
