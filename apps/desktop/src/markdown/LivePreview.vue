<script setup lang="ts">
/** The document as readers see it, made from the parts of the tree that are on screen. It can't be written in. */
import { onBeforeUnmount, onMounted, useTemplateRef, watch } from 'vue';
import type { MdPatch } from '@/bindings/MdPatch';
import type { MdPiece } from '@/bindings/MdPiece';
import { keyOf, type Desk } from '@/lib/markdown/desk';
import { Figures } from '@/lib/markdown/figures';
import { build, places, type Fenced } from '@/lib/markdown/preview';
const props = defineProps<{ desk: Desk; size: number; leading: number; label: string }>();
const emit = defineEmits<{
  scrolled: [];
  go: [number];
  link: [string];
  allow: [];
  relink: [string];
  fault: [number];
  data: [Fenced, string];
}>();
const root = useTemplateRef<HTMLElement>('root'),
  above = useTemplateRef<HTMLElement>('above'),
  below = useTemplateRef<HTMLElement>('below'),
  host = useTemplateRef<HTMLElement>('host');
const d = props.desk,
  EDGE = 800;
const figures = new Figures(
  d,
  {
    allow: () => emit('allow'),
    relink: (a) => emit('relink', a),
    show: (at) => emit('fault', at),
    data: (f, name) => emit('data', { ...f, at: d.ahead(figures.startOf(f)) }, name),
  },
  () => later(),
);

let heights: number[] = [],
  from = 0,
  to = 0;
/** Drawn parts from the first one on, with what they were made of. */
let drawn: { key: string; piece: MdPiece | undefined; el: HTMLElement }[] = [];
const guess = (i: number) => {
  const p = d.parts[i]!;
  return 30 + ((p[4] - p[3]) / 85) * 25;
};
const sum = (a: number, z: number) => {
  let n = 0;
  for (let i = a; i < z; i++) n += heights[i]!;
  return n;
};
const shows = {
  picture: figures.picture,
  formula: figures.formula,
  drawing: figures.drawing,
  contents(box: HTMLElement) {
    box.dataset.contents = '1';
    list(box);
  },
  note: (label: string) => `Note ${label}`,
};
function list(box: HTMLElement) {
  const ul = document.createElement('ul');
  for (const h of d.headings.value.slice(0, 2000)) {
    const li = document.createElement('li'),
      a = document.createElement('a');
    a.textContent = h.words;
    a.dataset.to = `#${h.anchor}`;
    a.tabIndex = 0;
    a.setAttribute('role', 'link');
    li.style.marginLeft = `${(h.level - 1) * 1.2}em`;
    li.append(a);
    ul.append(li);
  }
  box.replaceChildren(ul);
}
/** Exact heights: rounded ones add up to pixels, and the view would creep while it keeps its top part in place. */
const tall = (el: HTMLElement) => el.getBoundingClientRect().height;
/** Where a drawn part starts below the beginning of the document. */
const startOf = (el: HTMLElement) => el.getBoundingClientRect().top - above.value!.getBoundingClientRect().top;
/** Drawn parts give their real height before they leave. */
function note() {
  drawn.forEach((x, k) => {
    const h = tall(x.el);
    if (h && x.piece && from + k < heights.length) heights[from + k] = h;
  });
}
function draw(a: number, z: number) {
  const now: typeof drawn = [],
    old = new Map(drawn.map((x) => [x.key, x]));
  for (let i = a; i < z; i++) {
    const key = keyOf(d.parts[i]!),
      piece = d.pieces.get(key),
      own = old.get(key);
    // Until new contents arrive the old ones stay, so that nothing flickers.
    if (own && (own.piece === piece || !piece || resting)) now.push(own);
    else if (piece) now.push({ key, piece, el: build(piece, shows) });
    else {
      const el = document.createElement('div');
      el.className = 'part waiting';
      el.style.height = `${heights[i]}px`;
      now.push({ key, piece, el });
    }
  }
  const keep = new Set(now.map((x) => x.el)),
    box = host.value!;
  for (const x of drawn) if (!keep.has(x.el)) x.el.remove();
  now.forEach((x, k) => {
    if (box.children[k] !== x.el) box.insertBefore(x.el, box.children[k] ?? null);
  });
  drawn = now;
  figures.tidy();
  [from, to] = [a, z];
}
let asking = false;
async function fetch() {
  if (asking) return;
  const a = drawn.findIndex((x) => !d.pieces.has(x.key));
  if (a < 0) return;
  let n = 1;
  while (n < 40 && a + n < drawn.length && !d.pieces.has(drawn[a + n]!.key)) n++;
  asking = true;
  try {
    // Parts are counted in the tree the engine has, so it has to be the one shown here.
    await d.flush();
    const first = drawn.findIndex((x) => !d.pieces.has(x.key));
    if (first >= 0) await d.look(from + first, n);
  } finally {
    asking = false;
    later();
  }
}
const pad = 24;
function lineUp() {
  const r = root.value;
  if (!r || !r.clientHeight) return;
  if (heights.length !== d.parts.length) heights = d.parts.map((_, i) => guess(i));
  note();
  const y = r.scrollTop - pad;
  // The part on top stays where it is, whatever happens to the heights before it.
  let i = 0,
    n = 0;
  const total = heights.length;
  while (i < total - 1 && n + heights[i]! < y) n += heights[i++]!;
  const top = i,
    into = y - n;
  let a = i,
    z = i;
  for (let b = 0; a > 0 && b < EDGE;) b += heights[--a]!;
  for (let b = -into - EDGE; z < total && b < r.clientHeight;) b += heights[z++]!;
  draw(a, Math.min(z, a + 400));
  above.value!.style.height = `${sum(0, from)}px`;
  below.value!.style.height = `${sum(to, total)}px`;
  note();
  const own = drawn[top - from],
    want = own ? startOf(own.el) + into + pad : r.scrollTop;
  if (y > 0 && Math.abs(want - r.scrollTop) > 1 && !steady) r.scrollTop = want;
  void fetch();
}
/** While the other side leads, the place comes from there. */
let steady = false,
  frame = 0;
function later() {
  if (frame) return;
  frame = requestAnimationFrame(redraw);
}
function redraw() {
  frame = 0;
  const from = performance.now();
  lineUp();
  if (!resting) cost = performance.now() - from;
  if (hold) goTo(hold.at, hold.end);
}
/**
 * A large table takes long to lay out. While someone writes in it, the last state stays until there is a pause,
 * so that the letters themselves are never late.
 */
let resting = false,
  cost = 0,
  since = 0,
  pause = 0;
function rest() {
  if (!resting && cost < 25) return;
  if (!resting) since = performance.now();
  resting = true;
  clearTimeout(pause);
  pause = window.setTimeout(
    () => {
      resting = false;
      // At once: the next letter would start another pause before a later frame.
      redraw();
    },
    Math.min(250, Math.max(0, since + 1500 - performance.now())),
  );
}
function patched(p: MdPatch | null) {
  if (!p) {
    drawn.forEach((x) => x.el.remove());
    drawn = [];
    from = to = 0;
    heights = d.parts.map((_, i) => guess(i));
  } else if (p.gone === p.parts.length) {
    // Usually the same block with other words: its height is about the same.
  } else {
    note();
    const fresh = p.parts.map((_, k) => guess(p.from + k));
    const after = heights.slice(p.from + p.gone);
    heights = [...heights.slice(0, p.from), ...fresh, ...after];
    // Drawn parts are found again by their names; only where the row starts has to be right.
    if (p.from < from) from = Math.max(0, from + p.parts.length - p.gone);
  }
  if (p) rest();
  if (p?.headings) host.value?.querySelectorAll<HTMLElement>('[data-contents]').forEach(list);
  later();
}

// ---- places ----
/** Marked elements inside of a drawn part, with where they are on screen. */
function marked(k: number): { at: number; y: number }[] {
  const x = drawn[k]!,
    top = x.el.getBoundingClientRect().top,
    out: { at: number; y: number }[] = [];
  const walk = document.createTreeWalker(x.el, NodeFilter.SHOW_ELEMENT);
  for (let n = walk.nextNode(); n && out.length < 3000; n = walk.nextNode()) {
    const p = places.get(n);
    if (!p || /^(TR|TBODY|A|EM|STRONG|SPAN)$/.test((n as Element).tagName)) continue;
    const y = (n as Element).getBoundingClientRect().top - top;
    if (!out.length || (p[0] > out.at(-1)!.at && y >= out.at(-1)!.y)) out.push({ at: p[0], y });
  }
  return out;
}
const span = (i: number) => d.parts[i]![4] - d.parts[i]![3];
/** The place in the tree at the top of the view, unless nothing is drawn. */
function top(): { at: number; end: boolean } | null {
  if (!drawn.length) return null;
  const r = root.value!,
    y = r.getBoundingClientRect().top + 24;
  const end = r.scrollTop + r.clientHeight >= r.scrollHeight - 2 && r.scrollTop > 0;
  for (let k = 0; k < drawn.length; k++) {
    const b = drawn[k]!.el.getBoundingClientRect();
    if (b.bottom <= y) continue;
    const list = [...marked(k), { at: span(from + k), y: b.height }],
      own = Math.max(0, y - b.top);
    const j = Math.max(
        0,
        list.findLastIndex((m) => m.y <= own),
      ),
      a = list[j]!,
      z = list[j + 1] ?? a;
    const part = z.y > a.y ? (own - a.y) / (z.y - a.y) : 0;
    return { at: d.parts[from + k]![3] + a.at + part * (z.at - a.at), end };
  }
  return { at: d.state.value.length, end };
}
let hold: { at: number; end: boolean } | null = null,
  quiet = 0;
/** Brings a place of the tree to the top. */
function goTo(at: number, end = false) {
  const r = root.value;
  if (!r?.clientHeight || !d.parts.length) return;
  steady = true;
  const i = d.partAt(at);
  if (end) r.scrollTop = r.scrollHeight;
  else if (i < from || i >= to) {
    r.scrollTop = sum(0, i) + pad;
    lineUp();
  }
  if (!end && drawn[i - from]) {
    const x = drawn[i - from]!,
      own = Math.max(0, at - d.parts[i]![3]),
      list = [...marked(i - from), { at: span(i), y: tall(x.el) }];
    const j = Math.max(
        0,
        list.findLastIndex((m) => m.at <= own),
      ),
      a = list[j]!,
      z = list[j + 1] ?? a;
    const y = a.y + (z.at > a.at ? Math.min(1, (own - a.at) / (z.at - a.at)) * (z.y - a.y) : 0);
    r.scrollTop = startOf(x.el) + y + pad - 24;
  }
  steady = false;
}
/** Follows the source for a moment, also when heights change after that. */
function lead(at: number, end: boolean) {
  hold = { at, end };
  clearTimeout(quiet);
  quiet = window.setTimeout(() => (hold = null), 400);
  goTo(at, end);
  later();
}
/** The place of a name links use. */
function anchor(name: string): number | null {
  const h = d.headings.value.find((x) => x.anchor === name || x.anchor === name.toLowerCase());
  if (h) return h.start;
  for (const [key, p] of d.pieces) {
    const i = p.blocks.findIndex(
      (b) => b.attributes.id === name || (b.kind.type === 'footnote' && `fn-${b.kind.label}` === name),
    );
    const now = i < 0 ? undefined : d.parts.find((x) => keyOf(x) === key);
    if (now) return p.blocks[i]!.range.start - p.part[3] + now[3];
  }
  return null;
}
/** The place in the source under the pointer. */
function placeAt(e: MouseEvent): number | null {
  const doc = document as Document & {
    caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node; offset: number } | null;
  };
  const c = doc.caretPositionFromPoint?.(e.clientX, e.clientY),
    r = c ? null : document.caretRangeFromPoint?.(e.clientX, e.clientY);
  let n: Node | null = c?.offsetNode ?? r?.startContainer ?? (e.target as Node),
    offset = c?.offset ?? r?.startOffset ?? 0;
  const k = drawn.findIndex((x) => x.el.contains(e.target as Node));
  if (k < 0) return null;
  const base = d.parts[from + k]![3];
  if (!drawn[k]!.el.contains(n)) [n, offset] = [e.target as Node, 0];
  for (let own: Node | null = n; own && own !== host.value; own = own.parentNode) {
    const p = places.get(own);
    if (!p) continue;
    const exact = own === n && own.nodeType === Node.TEXT_NODE && own.textContent!.length === p[1] - p[0];
    // Inside of code the sign before the words is one letter or more, which is close enough.
    return base + (exact ? p[0] + offset : Math.min(p[1], p[0] + (own.contains(n) && n !== own ? offset : 0)));
  }
  return base;
}
function click(e: MouseEvent) {
  const a = (e.target as HTMLElement).closest<HTMLElement>('[data-to]');
  if (a) {
    e.preventDefault();
    emit('link', a.dataset.to!);
    return;
  }
  if ((e.target as HTMLElement).closest('summary, button') || !getSelection()?.isCollapsed) return;
  const at = placeAt(e);
  if (at !== null) emit('go', at);
}
function key(e: KeyboardEvent) {
  const a = (e.target as HTMLElement).closest<HTMLElement>('[data-to]');
  if (a && e.key === 'Enter') {
    e.preventDefault();
    emit('link', a.dataset.to!);
  }
}
let watcher: ResizeObserver | null = null,
  width = 0;
onMounted(() => {
  d.patched.add(patched);
  heights = d.parts.map((_, i) => guess(i));
  watcher = new ResizeObserver(() => {
    const w = root.value?.clientWidth ?? 0;
    if (w !== width) width = w;
    later();
  });
  watcher.observe(root.value!);
  later();
});
onBeforeUnmount(() => {
  d.patched.delete(patched);
  figures.tidy(true);
  watcher?.disconnect();
  cancelAnimationFrame(frame);
  clearTimeout(quiet);
  clearTimeout(pause);
});
/** Draws everything on screen anew, for another size of text or when pictures became known. */
function again() {
  figures.forget();
  note();
  drawn.forEach((x) => x.el.remove());
  drawn = [];
  // At once, or the view would shrink and lose its place.
  redraw();
}
watch([d.allowed, d.folder, () => props.size], again);
const dark = new MutationObserver(again);
onMounted(() => dark.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] }));
onBeforeUnmount(() => dark.disconnect());
function onScroll() {
  later();
  if (!hold) emit('scrolled');
}
defineExpose({ top, lead, goTo, anchor, scroller: root, release: () => (hold = null) });
</script>
<template>
  <div
    ref="root"
    class="live scroll selectable"
    role="document"
    tabindex="0"
    :aria-label="label"
    :style="{ fontSize: `${size}px`, lineHeight: leading }"
    @scroll.passive="onScroll"
    @click="click"
    @keydown="key"
    @wheel.passive="hold = null"
    @pointerdown="hold = null"
  >
    <div class="sheet">
      <div ref="above" />
      <div ref="host" class="host-of-parts" />
      <div ref="below" />
    </div>
  </div>
</template>
<style scoped>
.live {
  height: 100%;
  overflow-anchor: none;
  background: var(--panel);
  color: var(--ink);
}
.live:focus-visible {
  outline-offset: -3px;
}
.sheet {
  max-width: var(--reading);
  margin: 0 auto;
  padding: 24px 28px 45vh;
}
.host-of-parts {
  position: relative;
}
</style>
<style src="./reading.css"></style>
