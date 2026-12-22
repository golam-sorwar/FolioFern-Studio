<script setup lang="ts">
/** Types into a paragraph of the document, where it stands. The page is laid out again by the engine. */
import { computed, inject, nextTick, onBeforeUnmount, onMounted, reactive, ref, useTemplateRef } from 'vue';
import type { TextBlock } from '@/bindings/TextBlock';
import { editorKey, type TextControl } from '@/lib/editor';
import {
  behind,
  changes,
  joined,
  lookOf,
  pieceAt,
  restyle,
  screenFont,
  split,
  tidy,
  type Look,
  type Piece,
} from '@/lib/richtext';
const props = defineProps<{ page: number; block: TextBlock; zoom: number; max: number }>();
const emit = defineEmits<{ close: [] }>();
const ed = inject(editorKey)!,
  box = useTemplateRef<HTMLDivElement>('box'),
  block = props.block,
  spans = block.spans;
const turned = Math.abs(block.angle % 360) > 0.5,
  /** Room for a few more words; a single line may use what is left of the page. */
  long = turned ? Math.max(block.area.w, block.area.h) : block.area.w,
  width = ref(long);
const start = split(block.text, spans);
const state = reactive({
  look: lookOf(start[0], spans),
  align: block.align,
  leading: Math.round(block.leading * 10) / 10,
  dirty: false,
});
const paper = behind(spans[0]?.colour || '#000000');

// The browser edits the text; the pieces are read back from it.
function show(list: Piece[]) {
  const el = box.value;
  if (!el) return;
  el.replaceChildren(
    ...list.map((p) => {
      const l = lookOf(p, spans),
        s = document.createElement('span');
      s.dataset.p = JSON.stringify({ span: p.span, set: p.set });
      s.textContent = p.text;
      s.style.fontFamily = screenFont(l.font);
      s.style.fontSize = `${l.size * props.zoom}px`;
      s.style.color = l.colour || '#000000';
      s.style.fontWeight = l.bold ? '700' : '400';
      s.style.fontStyle = l.italic ? 'italic' : 'normal';
      s.style.textDecoration = [l.underline && 'underline', l.strike && 'line-through'].filter(Boolean).join(' ') || 'none';
      return s;
    }),
  );
}
function read(): Piece[] {
  const out: Piece[] = [];
  const add = (text: string, n: Node) => {
    const from = (n.parentElement?.closest('[data-p]') as HTMLElement | null)?.dataset.p;
    const last = out.at(-1);
    out.push({ text, ...(from ? JSON.parse(from) : { span: last?.span ?? 0, set: last?.set ?? {} }) });
  };
  const visit = (n: Node) => {
    if (n.nodeType === Node.TEXT_NODE) add(n.textContent ?? '', n);
    else if (n.nodeName === 'BR') add('\n', n);
    else n.childNodes.forEach(visit);
  };
  if (box.value) visit(box.value);
  return tidy(out);
}
/** Position of a selection end, counted in characters. */
function offset(node: Node, at: number): number {
  const r = document.createRange();
  r.selectNodeContents(box.value!);
  r.setEnd(node, at);
  let n = 0;
  const f = r.cloneContents(),
    walk = document.createTreeWalker(f, NodeFilter.SHOW_ALL);
  while (walk.nextNode()) {
    const c = walk.currentNode;
    n += c.nodeType === Node.TEXT_NODE ? (c.textContent ?? '').length : c.nodeName === 'BR' ? 1 : 0;
  }
  return n;
}
function place(from: number, to: number) {
  const el = box.value;
  if (!el) return;
  const spot = (n: number): [Node, number] => {
    const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    let last: Node = el;
    while (walk.nextNode()) {
      last = walk.currentNode;
      const l = (last.textContent ?? '').length;
      if (n <= l) return [last, n];
      n -= l;
    }
    return [last, (last.textContent ?? '').length];
  };
  const s = getSelection();
  s?.setBaseAndExtent(...spot(from), ...spot(to));
}
let range: [number, number] = [0, block.text.length];
function follow() {
  const s = getSelection();
  if (!s?.anchorNode || !s.focusNode || !box.value?.contains(s.anchorNode) || !box.value.contains(s.focusNode)) return;
  const a = offset(s.anchorNode, s.anchorOffset),
    b = offset(s.focusNode, s.focusOffset);
  range = [Math.min(a, b), Math.max(a, b)];
  state.look = lookOf(pieceAt(read(), ...range), spans);
}
function typed() {
  state.dirty = true;
}
function set(change: Look) {
  const now = read(),
    all = joined(now).length,
    [from, to] = range[0] === range[1] ? [0, all] : range;
  const next = restyle(now, from, to, change, spans);
  show(next);
  state.dirty = true;
  state.look = lookOf(pieceAt(next, from, to), spans);
  const keep: [number, number] = [...range];
  if (document.activeElement === box.value) place(...keep);
  range = keep;
}
const text = () => joined(read()).replace(/\n+$/, '');
const plain = (l: Piece[]) => JSON.stringify([text(), changes(l), state.align, state.leading, width.value]);
let first = '';
async function apply(): Promise<boolean> {
  const now = read();
  if (plain(now) === first) {
    emit('close');
    return true;
  }
  const { area } = block;
  const ok = await ed.edit({
    op: 'edit-text',
    page: props.page,
    block: block.index,
    old: block.text,
    text: text(),
    styles: changes(now),
    align: state.align === block.align ? undefined : state.align,
    leading: Math.abs(state.leading - block.leading) < 0.06 ? undefined : state.leading,
    area: Math.abs(width.value - long) < 0.5 ? undefined : { ...area, w: width.value },
    allowSubstitute: ed.style.substitute,
    push: ed.style.push,
  });
  if (ok) emit('close');
  else await nextTick(() => box.value?.focus({ preventScroll: true }));
  return ok;
}
const control: TextControl = {
  block,
  state,
  set,
  shape(change) {
    Object.assign(state, change);
    state.dirty = true;
  },
  apply,
  cancel: () => emit('close'),
};
function key(e: KeyboardEvent) {
  const mod = e.ctrlKey || e.metaKey,
    k = e.key.toLowerCase();
  if (e.key === 'Escape') {
    e.stopPropagation();
    emit('close');
  } else if (mod && e.key === 'Enter') {
    e.preventDefault();
    void apply();
  } else if (mod && !e.altKey && !e.shiftKey && (k === 'b' || k === 'i' || k === 'u')) {
    e.preventDefault();
    e.stopPropagation();
    if (k === 'b') set({ bold: !state.look.bold });
    else if (k === 'i') set({ italic: !state.look.italic });
    else set({ underline: !state.look.underline });
  }
}
function widen(e: PointerEvent) {
  const el = e.currentTarget as HTMLElement,
    x = e.clientX,
    w = width.value;
  e.preventDefault();
  e.stopPropagation();
  el.setPointerCapture(e.pointerId);
  const move = (m: PointerEvent) => {
    width.value = Math.min(props.max - block.area.x, Math.max(24, w + (m.clientX - x) / props.zoom));
    state.dirty = true;
  };
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('lostpointercapture', up);
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('lostpointercapture', up);
}
onMounted(() => {
  show(start);
  first = plain(read());
  ed.text.value = control;
  ed.pendingText.value = apply;
  document.addEventListener('selectionchange', follow);
  box.value?.focus({ preventScroll: true });
  place(0, block.text.length);
});
onBeforeUnmount(() => {
  document.removeEventListener('selectionchange', follow);
  if (ed.text.value === control) ed.text.value = null;
  if (ed.pendingText.value !== apply) return;
  ed.pendingText.value = null;
  // Scrolling far away removes the page, not what was typed on it.
  if (ed.open.value && plain(read()) !== first) void apply();
});
const css = computed(() => ({
  left: `${block.area.x * props.zoom}px`,
  top: `${block.area.y * props.zoom}px`,
  // Screen fonts can be a little wider than those of the document.
  width: `${width.value * props.zoom + 6}px`,
  minHeight: `${(turned ? block.leading : block.area.h) * props.zoom}px`,
  lineHeight: block.lines > 1 || state.leading !== block.leading ? `${state.leading * props.zoom}px` : 'normal',
  textAlign: ({ left: 'left', centre: 'center', right: 'right', justify: 'justify' } as const)[state.align],
  paddingLeft: `${Math.max(0, -block.indent) * props.zoom}px`,
  textIndent: `${block.indent * props.zoom}px`,
  background: paper,
  caretColor: paper === '#ffffff' ? '#000' : '#fff',
}));
</script>
<template>
  <div class="edit" :style="css" @pointerdown.stop>
    <div
      ref="box"
      class="words"
      contenteditable="plaintext-only"
      role="textbox"
      aria-multiline="true"
      :aria-label="`Paragraph text: ${block.text.slice(0, 60)}`"
      spellcheck="false"
      @input="typed"
      @keydown="key"
    />
    <span class="edge" title="Drag to change the text width" @pointerdown="widen" />
  </div>
</template>
<style scoped>
.edit {
  position: absolute;
  z-index: 3;
  box-shadow:
    0 0 0 2px #1a7fd4,
    0 6px 22px rgb(0 0 0 / 0.22);
  border-radius: 1px;
}
.words {
  outline: none;
  white-space: pre-wrap;
  overflow-wrap: break-word;
  cursor: text;
  min-height: inherit;
}
.edge {
  position: absolute;
  right: -16px;
  top: 50%;
  width: 12px;
  height: 26px;
  translate: 0 -50%;
  border-radius: 6px;
  background: #fff;
  border: 2px solid #1a7fd4;
  cursor: ew-resize;
  touch-action: none;
}
</style>
