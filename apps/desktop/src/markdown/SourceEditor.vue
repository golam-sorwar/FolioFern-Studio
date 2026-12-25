<script setup lang="ts">
/**
 * The source as a native text field with transparent words over the same words in colour.
 *
 * The field makes input methods, spelling and screen readers work. The lines below it only add colours, never
 * another width, so both wrap alike. Of a very long document the field holds the lines around the visible ones.
 */
import { onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue';
import type { MdChange } from '@/bindings/MdChange';
import type { Desk } from '@/lib/markdown/desk';
import * as lists from '@/lib/markdown/lists';
import { paint, type Mood } from '@/lib/markdown/paint';
import * as table from '@/lib/markdown/table';
import { put, typed, type Span, type Touched } from '@/lib/markdown/text';
import * as typing from '@/lib/markdown/typing';
import { combo, mac, pressed } from '@/lib/shortcuts';

const props = defineProps<{
  desk: Desk;
  size: number;
  leading: number;
  typewriter: boolean;
  focusing: boolean;
  hits: Span[];
  hit: number;
  /** Places with a message, for a line below them. */
  troubles: Span[];
}>();
const emit = defineEmits<{
  scrolled: [];
  pasted: [ClipboardEvent];
  /** A slash was typed where a block can start. */
  slash: [];
  /** Any other key while the list of blocks is open; the listener may take it. */
  key: [KeyboardEvent];
}>();
/** Up to here the field holds all of the document, which is what the spelling check and screen readers like best. */
const WHOLE = 3000,
  LETTERS = 200_000,
  AROUND = 150;
const root = useTemplateRef<HTMLElement>('root'),
  above = useTemplateRef<HTMLElement>('above'),
  below = useTemplateRef<HTMLElement>('below'),
  mirror = useTemplateRef<HTMLElement>('mirror'),
  marks = useTemplateRef<HTMLElement>('marks'),
  field = useTemplateRef<HTMLTextAreaElement>('field'),
  ruler = useTemplateRef<HTMLElement>('ruler');
const d = props.desk,
  l = d.lines;
const folded = ref(0);

// ---- lines that are shown ----
/** First and last line of what is folded: the first one stays visible. */
let folds: [number, number][] = [];
/** Lines that are not folded away, or nothing when all are visible. */
let seen: number[] | null = null;
const count = () => seen?.length ?? l.count,
  lineOf = (i: number) => (seen ? seen[i]! : i);
function indexOf(line: number): number {
  if (!seen) return line;
  let a = 0,
    z = seen.length - 1;
  while (a < z) {
    const m = (a + z + 1) >> 1;
    if (seen[m]! <= line) a = m;
    else z = m - 1;
  }
  return a;
}
function sift() {
  folds = folds.filter(([a, z]) => a < z && z < l.count).sort((a, b) => a[0] - b[0]);
  folded.value = folds.length;
  if (!folds.length) {
    seen = null;
    return;
  }
  seen = [];
  let i = 0;
  for (const [a, z] of folds) {
    if (z < i) continue;
    for (; i <= a; i++) seen.push(i);
    i = z + 1;
  }
  for (; i < l.count; i++) seen.push(i);
}
// ---- heights, only guessed for lines that were never drawn ----
let heights: number[] = [],
  row = 24,
  across = 80;
const guess = (line: number) => row * Math.max(1, Math.ceil((l.text[line]!.length + 1) / across));
function measure() {
  const r = ruler.value!.getBoundingClientRect();
  row = r.height || 24;
  across = Math.max(10, Math.floor(field.value!.clientWidth / Math.max(1, r.width / 100)));
  heights = l.text.map((_, i) => guess(i));
}
const sum = (a: number, z: number) => {
  let n = 0;
  for (let i = a; i < z; i++) n += heights[lineOf(i)]!;
  return n;
};
/** The window of drawn lines, counted among the visible ones. */
let from = 0,
  to = 0;
interface Drawn {
  text: string;
  mood: Mood;
  fold: number;
  first: boolean;
}
let drawn: Drawn[] = [];
/** Where each drawn line starts in the text of the field. */
let starts: number[] = [];
let words = '';

function lineBox(line: string, x: Drawn): HTMLElement {
  const el = document.createElement('div');
  el.className = 'line';
  let at = 0;
  for (const [hue, n] of paint(line, x.mood, x.first).bits) {
    const part = line.slice(at, at + n);
    at += n;
    if (hue) {
      const s = document.createElement('span');
      s.className = `h-${hue}`;
      s.textContent = part;
      el.append(s);
    } else el.append(part);
  }
  if (!line) el.append(document.createElement('br'));
  if (x.fold) {
    const b = document.createElement('button');
    b.type = 'button';
    b.tabIndex = -1;
    b.className = x.fold > 1 ? 'fold shut' : 'fold';
    b.title = x.fold > 1 ? 'Unfold' : 'Fold';
    el.prepend(b);
  }
  return el;
}
/** Whether a line can be folded, without looking for the end of what it would hide. */
const fold = (line: number, mood: Mood): number => {
  if (folds.some((f) => f[0] === line)) return 2;
  const t = l.text[line]!;
  return !mood && (/^#{1,6}(\s|$)/.test(t) || /^\s*(>\s?)*(`{3,}|~{3,})/.test(t)) ? 1 : 0;
};
/** Draws the lines of the window that differ from what is there. */
function draw() {
  const host = mirror.value!,
    now: Drawn[] = [];
  for (let i = from; i < to; i++) {
    const line = lineOf(i),
      mood = d.moods.of(line);
    now.push({ text: l.text[line]!, mood, fold: fold(line, mood), first: line === 0 });
  }
  const same = (a: Drawn, b: Drawn) => a.text === b.text && a.mood === b.mood && a.fold === b.fold && a.first === b.first;
  const most = Math.min(now.length, drawn.length);
  let head = 0;
  while (head < most && same(now[head]!, drawn[head]!)) head++;
  let tail = 0;
  while (tail < most - head && same(now[now.length - 1 - tail]!, drawn[drawn.length - 1 - tail]!)) tail++;
  const fresh = document.createDocumentFragment();
  for (let i = head; i < now.length - tail; i++) fresh.append(lineBox(now[i]!.text, now[i]!));
  for (let i = drawn.length - tail - 1; i >= head; i--) host.children[i]!.remove();
  host.insertBefore(fresh, host.children[head] ?? null);
  drawn = now;
  starts = [];
  let n = 0;
  for (const x of now) {
    starts.push(n);
    n += x.text.length + 1;
  }
  host.style.counterReset = `line ${from ? lineOf(from) : 0}`;
  if (seen) [...host.children].forEach((c, i) => ((c as HTMLElement).style.counterSet = `line ${lineOf(from + i) + 1}`));
  else if (host.dataset.set) [...host.children].forEach((c) => ((c as HTMLElement).style.counterSet = ''));
  host.dataset.set = seen ? '1' : '';
}
/** Gives the field the lines of the window, unless it has them. */
function fill() {
  const f = field.value!;
  words = drawn.map((x) => x.text).join('\n');
  if (f.value !== words) f.value = words;
}
/** Notes the heights of drawn lines before others take their place. */
function note() {
  const kids = mirror.value!.children;
  for (let i = 0; i < kids.length && from + i < count(); i++) {
    const h = kids[i]!.getBoundingClientRect().height,
      line = lineOf(from + i);
    if (h && line < heights.length) heights[line] = h;
  }
}
const whole = () => count() <= WHOLE && l.length <= LETTERS;
function space() {
  above.value!.style.height = `${from ? sum(0, from) : 0}px`;
  below.value!.style.height = `${to < count() ? sum(to, count()) : 0}px`;
}
/** Moves the window so that some lines are in it. */
function window_(a: number, z: number) {
  note();
  [from, to] = whole() ? [0, count()] : [Math.max(0, a - AROUND), Math.min(count(), z + AROUND)];
  draw();
  fill();
  space();
  select();
}
/** The visible line at a height of the whole, and how far into it that is. */
function lineAtY(y: number): [number, number] {
  const top = above.value!.offsetHeight,
    kids = mirror.value!.children;
  if (y >= top && y < top + mirror.value!.offsetHeight && kids.length) {
    let a = 0,
      z = kids.length - 1;
    while (a < z) {
      const m = (a + z + 1) >> 1;
      if ((kids[m] as HTMLElement).offsetTop <= y - top) a = m;
      else z = m - 1;
    }
    const k = kids[a] as HTMLElement;
    return [from + a, Math.min(1, (y - top - k.offsetTop) / Math.max(1, k.offsetHeight))];
  }
  let i = y < top ? 0 : to,
    n = y < top ? 0 : top + mirror.value!.offsetHeight;
  for (; i < count() - 1; i++) {
    const h = heights[lineOf(i)]!;
    if (n + h > y) return [i, Math.max(0, (y - n) / h)];
    n += h;
  }
  return [Math.max(0, count() - 1), 1];
}
function yOf(i: number): number {
  if (i >= from && i < to) return above.value!.offsetHeight + (mirror.value!.children[i - from] as HTMLElement).offsetTop;
  return i < from ? sum(0, i) : above.value!.offsetHeight + mirror.value!.offsetHeight + sum(to, i);
}
/** Keeps the lines on screen drawn while the document is scrolled. */
function follow() {
  const r = root.value!;
  if (whole() && from === 0 && to === count()) return;
  const [a] = lineAtY(r.scrollTop - pad),
    [z] = lineAtY(r.scrollTop - pad + r.clientHeight);
  if ((a >= from + 20 || from === 0) && (z < to - 20 || to === count())) return;
  const was = yOf(a) - r.scrollTop;
  window_(a, z);
  // Guessed heights became real ones, so what was on top stays there.
  const by = yOf(a) - r.scrollTop - was;
  if (Math.abs(by) > 0.5) r.scrollTop += by;
}
const pad = 20;

// ---- places ----
function toModel(n: number): number {
  let a = 0,
    z = starts.length - 1;
  while (a < z) {
    const m = (a + z + 1) >> 1;
    if (starts[m]! <= n) a = m;
    else z = m - 1;
  }
  return l.start(lineOf(from + a)) + Math.min(n - (starts[a] ?? 0), drawn[a]?.text.length ?? 0);
}
/** The place in the field, or how it lies outside of it: -1 before and Infinity behind. */
function toField(n: number): number {
  const [line, column] = l.place(n),
    i = indexOf(line);
  if (i < from) return -1;
  if (i >= to) return Infinity;
  return starts[i - from]! + (lineOf(i) === line ? column : drawn[i - from]!.text.length);
}
let backward = false,
  /** What the field shows of the selection. When it still does, the selection reaches further than the field. */
  shown: Span = { start: 0, end: 0 };
function select() {
  const f = field.value!,
    s = d.selection.value,
    clip = (n: number) => Math.max(0, Math.min(words.length, toField(n)));
  shown = { start: clip(s.start), end: clip(s.end) };
  if (f.selectionStart !== shown.start || f.selectionEnd !== shown.end)
    f.setSelectionRange(shown.start, shown.end, backward ? 'backward' : 'forward');
}
/** Takes over what a person selected in the field. */
function selected() {
  const f = field.value!;
  if (document.activeElement !== f || composing || f.value !== words) return;
  const now = { start: f.selectionStart, end: f.selectionEnd };
  if (now.start === shown.start && now.end === shown.end) return;
  shown = now;
  backward = f.selectionDirection === 'backward';
  mine = true;
  d.selection.value = { start: toModel(now.start), end: toModel(now.end) };
  if (!alt && d.extras.value.length) d.extras.value = [];
  d.pause();
  mine = false;
  later();
}
/** The text and column of a place in the coloured lines. */
function node(n: number): [Node, number] | null {
  const [line, column] = l.place(n),
    i = indexOf(line);
  if (i < from || i >= to || lineOf(i) !== line) return null;
  let left = column;
  const el = mirror.value!.children[i - from]!;
  const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  let last: [Node, number] = [el, 0];
  for (let t = walk.nextNode(); t; t = walk.nextNode()) {
    const size = t.textContent!.length;
    last = [t, Math.min(left, size)];
    if (left <= size) return last;
    left -= size;
  }
  return last;
}
/** Boxes of a stretch of text, counted from the field. */
function boxes(s: Span): DOMRect[] {
  const [i, z] = [l.line(s.start), l.line(s.end)];
  if (i === z) return within(s);
  // Line by line, because a line that lies wholly inside of a range counts with its full width.
  const out: DOMRect[] = [];
  for (let k = i; k <= z; k++) {
    const at = l.start(k),
      own = { start: Math.max(at, s.start), end: Math.min(at + l.text[k]!.length, s.end) };
    if (own.end > own.start) out.push(...within(own));
  }
  return out;
}
function within(s: Span): DOMRect[] {
  const a = node(s.start),
    z = s.end === s.start ? a : node(s.end);
  if (!a || !z) return [];
  const r = document.createRange();
  r.setStart(...a);
  r.setEnd(...z);
  const list = [...r.getClientRects()];
  if (list.length) return list;
  const el = (a[0] instanceof HTMLElement ? a[0] : a[0].parentElement)!.closest('.line')!.getBoundingClientRect();
  return [new DOMRect(el.left + gutter(), el.top, 0, row)];
}
const gutter = () => field.value!.offsetLeft;

// ---- what lies between the colours and the field ----
let near: Element[] = [];
function decorate() {
  const host = marks.value,
    r = root.value;
  if (!host || !r) return;
  const base = host.getBoundingClientRect(),
    out = document.createDocumentFragment();
  const [a] = lineAtY(r.scrollTop - pad),
    [z] = lineAtY(r.scrollTop - pad + r.clientHeight),
    first = l.start(lineOf(a)),
    end = lineOf(z),
    last = l.start(end) + l.text[end]!.length;
  const box = (s: Span, name: string) => {
    if (s.end < first || s.start > last) return;
    for (const b of boxes({ start: Math.max(s.start, first), end: Math.min(s.end, last) })) {
      const e = document.createElement('i');
      e.className = name;
      Object.assign(e.style, {
        left: `${b.left - base.left}px`,
        top: `${b.top - base.top}px`,
        width: `${b.width}px`,
        height: `${b.height}px`,
      });
      out.append(e);
    }
  };
  const s = d.selection.value;
  const low = lower(props.hits, first);
  for (let i = low; i < props.hits.length && i < low + 500 && props.hits[i]!.start <= last; i++)
    box(props.hits[i]!, i === props.hit ? 'hit on' : 'hit');
  for (const t of props.troubles) box(t, 'trouble');
  for (const x of d.extras.value) {
    if (x.end > x.start) box(x, 'more');
    box({ start: x.end, end: x.end }, 'caret');
  }
  if (s.start === s.end) for (const p of typing.brackets(l, s.start) ?? []) box({ start: p, end: p + 1 }, 'pair');
  host.replaceChildren(out);
  // The line with the cursor, and the paragraph around it.
  const line = l.line(s.start);
  let [p, q] = [line, line];
  if (props.focusing) {
    while (p > 0 && l.text[p - 1]!.trim() && line - p < 300) p--;
    while (q < l.count - 1 && l.text[q + 1]!.trim() && q - line < 300) q++;
  }
  const kids = mirror.value!.children;
  // Kept as elements: their numbers change when lines are added.
  for (const x of near) x.classList.remove('near');
  const clip = (i: number) => Math.max(0, Math.min(kids.length, indexOf(i) - from));
  near = [...kids].slice(clip(p), clip(q) + 1);
  for (const x of near) {
    x.classList.add('near');
    if (props.focusing) continue;
    const b = x.getBoundingClientRect(),
      e = document.createElement('i');
    e.className = 'here';
    Object.assign(e.style, { top: `${b.top - base.top}px`, height: `${b.height}px` });
    host.prepend(e);
  }
}
const lower = (list: Span[], n: number) => {
  let a = 0,
    z = list.length;
  while (a < z) {
    const m = (a + z) >> 1;
    if (list[m]!.end < n) a = m + 1;
    else z = m;
  }
  return a;
};
let frame = 0;
function later() {
  if (frame) return;
  frame = requestAnimationFrame(() => {
    frame = 0;
    decorate();
  });
}

// ---- changes ----
let composing = false,
  before = 0,
  /** The change comes from here, so that the field already shows it. */
  mine = false,
  alt = false;
function changed(touched: Touched[] | null) {
  if (!touched) {
    folds = [];
    sift();
    measure();
    from = to = 0;
    window_(0, 60);
    return later();
  }
  const size = count();
  for (const t of touched) {
    const by = t.came - t.gone;
    heights.splice(t.from, t.gone, ...Array.from({ length: Math.min(t.came, 100_000) }, (_, i) => guess(t.from + i)));
    if (heights.length !== l.count) heights = l.text.map((_, i) => guess(i));
    if (folds.length) {
      // What is written inside of something folded opens it.
      folds = folds
        .filter(([a, z]) => t.from + t.gone <= a + 1 || t.from > z || (t.from === a && t.gone === 1))
        .map(([a, z]) => (t.from + t.gone <= a ? [a + by, z + by] : t.from <= a && by ? [a + by, z + by] : [a, z]));
    }
  }
  if (folds.length || seen) sift();
  const lines = count() - size;
  if (whole()) [from, to] = [0, count()];
  else {
    const line = indexOf(touched[0]!.from);
    if (line < from) from = Math.max(0, from + lines);
    to = Math.min(count(), Math.max(from + 1, line < to ? to + lines : to));
    if (to - from > 4 * AROUND + 400) return window_(...view());
  }
  draw();
  if (!composing) fill();
  else words = field.value!.value;
  space();
}
function view(): [number, number] {
  const r = root.value!;
  return [lineAtY(r.scrollTop - pad)[0], lineAtY(r.scrollTop - pad + r.clientHeight)[0]];
}
const ends = (s: string) => {
  const own = d.state.value.lineEnd;
  return own === '\n' ? s : s.replace(/\r\n|\r|\n/g, own);
};
function make(c: MdChange | null, kind: 'typed' | 'whole' = 'whole', extras: Span[] = []): boolean {
  if (!c) return false;
  backward = false;
  const done = d.edit(c, kind);
  d.extras.value = extras;
  return done;
}
const all = () => [d.selection.value, ...d.extras.value];
function input() {
  const f = field.value!;
  const e = typed(words, f.value, f.selectionEnd, Math.min(before, f.selectionStart));
  if (e.start === e.end && !e.text) return;
  const a = toModel(e.start),
    z = toModel(e.end);
  // Something is folded between both ends: it opens instead of being deleted unseen.
  if (seen && l.line(z) - l.line(a) > indexOf(l.line(z)) - indexOf(l.line(a)) && !(shown.end > shown.start)) {
    fill();
    unfold(l.line(a));
    select();
    return;
  }
  const text = ends(e.text),
    typedOne = !(shown.end > shown.start) || composing;
  words = f.value;
  const caret = f.selectionEnd - e.start - e.text.length;
  mine = true;
  d.edit(put(a, z, text, a + text.length + Math.min(0, caret)), typedOne ? 'typed' : 'whole');
  mine = false;
  shown = { start: f.selectionStart, end: f.selectionEnd };
  if (!composing) select();
  reveal();
  later();
  if (e.text === '/' && !composing) {
    const [line, column] = l.place(d.selection.value.end);
    if (/^[\s>]*\/$/.test(l.text[line]!.slice(0, column)) && !d.moods.of(line)) emit('slash');
  }
}
/** While a word is put together by an input method, the field is left alone. */
function compose(on: boolean) {
  composing = on;
  if (on) {
    d.extras.value = [];
    return;
  }
  input();
  select();
}
function beforeInput(e: InputEvent) {
  const f = field.value!;
  before = f.selectionStart;
  if (d.locked) return e.preventDefault();
  if (e.inputType === 'historyUndo' || e.inputType === 'historyRedo') {
    e.preventDefault();
    void (e.inputType === 'historyUndo' ? d.undo() : d.redo());
    return;
  }
  const s = d.selection.value,
    more = d.extras.value.length > 0,
    // The selection reaches out of the field, so the field can't know what has to go.
    wide = toField(s.start) < 0 || toField(s.end) > words.length;
  if (composing || (!more && !wide)) return;
  const list = all();
  const back = /^delete(Content|Word|SoftLine|HardLine)Backward$/.test(e.inputType),
    on = /^delete(Content|Word|SoftLine|HardLine)Forward$/.test(e.inputType);
  const step = e.inputType.includes('Word') ? typing.word : typing.beside;
  const text =
    e.inputType === 'insertText' || e.inputType === 'insertReplacementText'
      ? (e.data ?? '')
      : /^insert(LineBreak|Paragraph)$/.test(e.inputType)
        ? d.state.value.lineEnd
        : back || on || e.inputType.startsWith('delete')
          ? ''
          : null;
  if (text === null) return;
  e.preventDefault();
  const r = typing.several(list, (x) => {
    if (x.end > x.start || (!back && !on)) return { ...x, text };
    return back ? { start: step(l, x.start, -1), end: x.end, text } : { start: x.start, end: step(l, x.end, 1), text };
  });
  make(r.change, 'typed', r.extras);
}
function key(e: KeyboardEvent) {
  // The browser tells of a moved cursor a little later, which quick typing can overtake.
  selected();
  emit('key', e);
  if (e.defaultPrevented || e.isComposing || e.keyCode === 229) return;
  const p = pressed(e),
    s = d.selection.value,
    more = d.extras.value;
  if (p === combo('undo') || p === combo('redo') || (p === 'Mod+Shift+Z' && combo('redo') === 'Mod+Y')) {
    e.preventDefault();
    void (p === combo('undo') ? d.undo() : d.redo());
    return;
  }
  if (/^Mod\+(Shift\+)?(Home|End)$/.test(p)) {
    e.preventDefault();
    const at = e.key === 'Home' ? 0 : l.length;
    const anchor = e.shiftKey ? (backward ? s.end : s.start) : at;
    backward = at < anchor;
    d.extras.value = [];
    d.selection.value = { start: Math.min(anchor, at), end: Math.max(anchor, at) };
    return;
  }
  if (p === 'Mod+A') {
    e.preventDefault();
    backward = false;
    d.extras.value = [];
    d.selection.value = { start: 0, end: l.length };
    return;
  }
  if (p === 'Escape' && more.length) {
    e.preventDefault();
    d.extras.value = [];
    return later();
  }
  // The cursor may have been scrolled out of the field; it is brought back before it is used.
  if (!/^(Mod|Control|Alt|Shift|Meta|PageUp|PageDown|F\d+)$/.test(e.key) && !(mac ? e.metaKey : e.ctrlKey) && !inside())
    reveal(true);
  if (more.length && /^(Shift\+)?(ArrowLeft|ArrowRight|Home|End)$/.test(p)) {
    e.preventDefault();
    const go = (x: Span): Span => {
      const [line] = l.place(x.end),
        to =
          e.key === 'ArrowLeft' || e.key === 'ArrowRight'
            ? x.end > x.start && !e.shiftKey
              ? e.key === 'ArrowLeft'
                ? x.start
                : x.end
              : typing.beside(l, x.end, e.key === 'ArrowLeft' ? -1 : 1)
            : l.start(line) + (e.key === 'Home' ? 0 : l.text[line]!.length);
      return e.shiftKey ? { start: Math.min(x.start, to), end: Math.max(x.start, to) } : { start: to, end: to };
    };
    const [main, ...rest] = typing.tidied(all().map(go));
    d.selection.value = main!;
    d.extras.value = rest;
    return later();
  }
  if (more.length && /^(Shift\+)?(ArrowUp|ArrowDown|PageUp|PageDown)$/.test(p)) d.extras.value = [];
  if (d.locked || more.length) return;
  if (p === 'Enter') {
    const c = d.moods.of(l.line(s.start)) ? plainEnter(s) : (table.row(l, s.start, s.end) ?? lists.enter(l, s.start, s.end));
    if (c) {
      e.preventDefault();
      go(c);
    }
  } else if (p === 'Shift+Enter') {
    const c = d.moods.of(l.line(s.start)) ? null : table.lineBreak(l, s.start, s.end);
    if (c) {
      e.preventDefault();
      make(c);
    }
  } else if (p === 'Tab' || p === 'Shift+Tab') {
    // After Escape the key leaves the field, as it does everywhere else.
    if (leave) return;
    const by = p === 'Tab' ? 1 : -1,
      code = !!d.moods.of(l.line(s.start));
    const cell = code ? null : table.step(l, by > 0 ? s.end : s.start, by);
    if (cell) go(cell);
    else {
      const c = (code ? null : lists.shift(l, s.start, s.end, by)) ?? lists.indent(l, s.start, s.end, by);
      const inList = !code && lists.item(l.text[l.line(s.start)]!);
      // An item that can't go further in stays where it is.
      if (c && !(inList && by > 0 && !lists.shift(l, s.start, s.end, by))) make(c);
    }
    e.preventDefault();
  }
  leave = p === 'Escape';
}
/** Makes a change, or only selects another cell. */
function go(c: MdChange | Span) {
  if ('edits' in c) return make(c);
  backward = false;
  d.selection.value = c;
  reveal();
}
let leave = false;
/** In code a new line starts below the one before it. */
function plainEnter(s: Span): MdChange | null {
  const [line, column] = l.place(s.start),
    room = /^[ \t]*/.exec(l.text[line]!.slice(0, column))![0];
  return room ? put(s.start, s.end, d.state.value.lineEnd + room) : null;
}
const inside = () => {
  const n = toField(d.selection.value.end);
  return n >= 0 && n <= words.length;
};
function copy(e: ClipboardEvent, cut: boolean) {
  const list = [...all()].sort((a, b) => a.start - b.start).filter((s) => s.end > s.start);
  if (!list.length) return;
  e.preventDefault();
  e.clipboardData?.setData('text/plain', list.map((s) => l.slice(s.start, s.end)).join('\n'));
  if (!cut || d.locked) return;
  const r = typing.several(all(), (s) => ({ ...s, text: '' }));
  make(r.change, 'whole', r.extras);
}
function down(e: PointerEvent) {
  leave = false;
  alt = e.altKey && e.button === 0;
  if (!alt) return;
  const old = all();
  const done = () => {
    window.removeEventListener('pointerup', done);
    setTimeout(() => {
      d.extras.value = typing.tidied([d.selection.value, ...old]).slice(1);
      alt = false;
      later();
    });
  };
  window.addEventListener('pointerup', done);
}
function foldAt(e: MouseEvent) {
  const b = (e.target as HTMLElement).closest('.fold');
  if (!b) return;
  e.preventDefault();
  const i = [...mirror.value!.children].indexOf(b.parentElement!);
  toggle(lineOf(from + i));
  field.value!.focus({ preventScroll: true });
}
function refold(f: () => void) {
  const [a, z] = view(),
    line = lineOf(a),
    was = yOf(a) - root.value!.scrollTop;
  note();
  f();
  sift();
  from = to = 0;
  drawn = [];
  mirror.value!.replaceChildren();
  const i = indexOf(line);
  [from, to] = whole() ? [0, count()] : [Math.max(0, i - AROUND), Math.min(count(), i + z - a + AROUND)];
  draw();
  fill();
  space();
  select();
  root.value!.scrollTop = yOf(i) - was;
  later();
  emit('scrolled');
}
function toggle(line: number) {
  if (folds.some((f) => f[0] === line)) return unfold(line);
  const last = typing.foldable(l, (i) => d.moods.of(i), line);
  if (!last) return;
  const s = d.selection.value;
  // The cursor never stays in what is hidden.
  if (l.line(s.start) > line && l.line(s.start) <= last) {
    const n = l.start(line) + l.text[line]!.length;
    d.selection.value = { start: n, end: n };
  }
  refold(() => folds.push([line, last]));
}
function unfold(line: number) {
  refold(() => (folds = folds.filter((f) => f[0] !== line)));
}
/** Folds the section, code or list around the cursor, or opens it. */
function foldHere() {
  for (let i = l.line(d.selection.value.start); i >= 0; i--)
    if (folds.some((f) => f[0] === i) || typing.foldable(l, (k) => d.moods.of(k), i)! >= l.line(d.selection.value.start))
      return toggle(i);
}
function foldAll(open: boolean, code = false) {
  if (open) return refold(() => (folds = []));
  const list: [number, number][] = [];
  let next = 0;
  for (let i = 0; i < l.count; i++) {
    if (i < next || !/^\s*(>\s?)*(#{1,6}(\s|$)|`{3}|~{3})/.test(l.text[i]!) || d.moods.of(i)) continue;
    const heading = /^#/.test(l.text[i]!);
    // The title of the document stays open, or nothing would be left to see.
    if (heading === code || (heading && /^#\s/.test(l.text[i]!) && list.length === 0 && i < 40)) continue;
    const last = typing.foldable(l, (k) => d.moods.of(k), i);
    if (last) {
      list.push([i, last]);
      next = last + 1;
    }
  }
  const s = l.line(d.selection.value.start),
    f = list.find(([a, z]) => s > a && s <= z);
  if (f) {
    const n = l.start(f[0]) + l.text[f[0]]!.length;
    d.selection.value = { start: n, end: n };
  }
  refold(() => (folds = list));
}
/** Brings the cursor into view. */
function reveal(centre = false) {
  show(d.selection.value[backward ? 'start' : 'end'], props.typewriter || centre ? 'centre' : 'near');
}
function show(n: number, how: 'centre' | 'near' | 'top' = 'near') {
  const r = root.value;
  if (!r) return;
  const line = l.line(n),
    hidden = folds.filter(([a, z]) => line > a && line <= z);
  if (hidden.length) refold(() => (folds = folds.filter((f) => !hidden.includes(f))));
  const i = indexOf(line);
  if (i < from || i >= to) {
    window_(i, i + 60);
    r.scrollTop = yOf(i) - r.clientHeight / 2;
  }
  const [b] = boxes({ start: n, end: n });
  if (!b) return;
  const v = r.getBoundingClientRect(),
    y = b.top - v.top,
    edge = Math.min(3 * row, v.height / 4);
  if (how === 'centre') r.scrollTop += y - v.height * 0.45;
  else if (how === 'top') r.scrollTop += y - 24;
  else if (y < edge) r.scrollTop += y - edge;
  else if (y + b.height > v.height - edge) r.scrollTop += y + b.height - v.height + edge;
}

// ---- outside ----
/** The place at the top of the view, with the part of the line that is above it. */
function top(): { line: number; part: number; end: boolean } {
  const r = root.value!,
    [i, part] = lineAtY(r.scrollTop - pad + 24);
  return { line: lineOf(i), part, end: r.scrollTop + r.clientHeight >= r.scrollHeight - 2 && r.scrollTop > 0 };
}
function goTop(line: number, part: number) {
  const r = root.value!;
  r.scrollTop = Math.max(0, yOf(indexOf(line)) + pad - 24 + part * (heights[line] ?? row));
}
function caret(): DOMRect | undefined {
  const n = d.selection.value.end;
  return boxes({ start: n, end: n })[0];
}
let resizer: ResizeObserver | null = null,
  wide = 0;
const onScroll = () => {
  follow();
  later();
  emit('scrolled');
};
onMounted(() => {
  measure();
  window_(0, 60);
  d.heard.add(changed);
  document.addEventListener('selectionchange', selected);
  resizer = new ResizeObserver(() => {
    const w = field.value!.clientWidth;
    if (!w || w === wide) return;
    wide = w;
    resized();
  });
  resizer.observe(root.value!);
  void document.fonts?.ready.then(resized);
});
function resized() {
  const r = root.value;
  if (!r || !r.clientHeight) return;
  const [i, part] = lineAtY(r.scrollTop - pad);
  measure();
  note();
  space();
  r.scrollTop = r.scrollTop ? yOf(Math.min(i, count() - 1)) + pad + part * row : 0;
  follow();
  later();
}
onBeforeUnmount(() => {
  d.heard.delete(changed);
  document.removeEventListener('selectionchange', selected);
  resizer?.disconnect();
  cancelAnimationFrame(frame);
});
watch(
  d.selection,
  () => {
    if (mine) return;
    if (!inside()) {
      const i = indexOf(l.line(d.selection.value.end));
      if (i < from || i >= to) window_(i, i + 60);
    }
    select();
    reveal();
    later();
  },
  { flush: 'sync' },
);
watch([() => props.hits, () => props.hit, () => props.troubles, () => props.focusing, d.extras], later);
watch([() => props.size, () => props.leading], () => requestAnimationFrame(resized));
defineExpose({
  focus: () => field.value?.focus({ preventScroll: true }),
  show,
  reveal,
  top,
  goTop,
  caret,
  foldHere,
  foldAll,
  folded,
  make,
  ends,
  scroller: root,
});
</script>
<template>
  <div
    ref="root"
    class="source scroll"
    :class="{ focusing }"
    :style="{ fontSize: `${size}px`, lineHeight: leading }"
    @scroll.passive="onScroll"
  >
    <div class="sheet">
      <span ref="ruler" class="ruler" aria-hidden="true">{{ '0'.repeat(100) }}</span>
      <div ref="above" />
      <div class="block">
        <div ref="marks" class="marks" aria-hidden="true" />
        <div ref="mirror" class="mirror" aria-hidden="true" @click="foldAt" />
        <textarea
          ref="field"
          aria-label="Markdown source"
          spellcheck="true"
          autocomplete="off"
          autocapitalize="off"
          :readonly="desk.locked"
          @beforeinput="beforeInput($event as InputEvent)"
          @input="input"
          @compositionstart="compose(true)"
          @compositionend="compose(false)"
          @keydown="key"
          @pointerdown="down"
          @copy="copy($event, false)"
          @cut="copy($event, true)"
          @paste.prevent="emit('pasted', $event)"
          @focus="later"
        />
      </div>
      <div ref="below" />
    </div>
  </div>
</template>
<style scoped>
.source {
  flex: 1;
  min-height: 0;
  background: var(--panel);
  overflow-anchor: none;
  overflow-x: hidden;
  /* One font for both layers. Another width of a single letter would move the cursor away from the words. */
  font-family: ui-monospace, 'Cascadia Mono', 'SF Mono', Menlo, Consolas, 'Noto Sans Mono', 'Liberation Mono', monospace;
}
.sheet {
  position: relative;
  max-width: var(--reading);
  margin: 0 auto;
  padding: 20px 18px 45vh 0;
}
.ruler {
  position: absolute;
  visibility: hidden;
  white-space: pre;
  pointer-events: none;
}
.block {
  position: relative;
}
.mirror {
  position: relative;
  color: var(--ink);
}
.mirror :deep(.line),
textarea {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  word-break: normal;
  tab-size: 4;
  letter-spacing: normal;
  font-variant-ligatures: none;
}
.mirror :deep(.line) {
  position: relative;
  padding-left: 56px;
  counter-increment: line;
}
.mirror :deep(.line)::before {
  content: counter(line);
  position: absolute;
  left: 0;
  width: 34px;
  text-align: right;
  color: var(--faint);
  font-size: 0.8em;
  opacity: 0.75;
}
.mirror :deep(.line.near)::before {
  color: var(--ink);
  opacity: 1;
}
.focusing .mirror :deep(.line:not(.near)) {
  opacity: 0.38;
}
.mirror :deep(.fold) {
  position: absolute;
  left: 37px;
  top: 0;
  width: 17px;
  height: 1lh;
  z-index: 3;
  opacity: 0;
}
.mirror :deep(.fold)::after {
  content: '';
  display: block;
  width: 6px;
  height: 6px;
  margin: auto;
  border: solid var(--muted);
  border-width: 0 1.5px 1.5px 0;
  transform: translateY(-1px) rotate(45deg);
}
.mirror :deep(.fold.shut)::after {
  transform: rotate(-45deg);
  border-color: var(--action);
}
.block:hover :deep(.fold),
.mirror :deep(.fold.shut) {
  opacity: 1;
}
.mirror :deep(.line:has(.shut))::after {
  content: ' …';
  color: var(--action);
}
.mirror :deep(.h-mark),
.mirror :deep(.h-strong),
.mirror :deep(.h-soft) {
  color: var(--md-mark);
}
.mirror :deep(.h-head) {
  color: var(--md-head);
}
.mirror :deep(.h-code),
.mirror :deep(.h-html) {
  color: var(--md-code);
}
.mirror :deep(.h-link) {
  color: var(--md-link);
}
.mirror :deep(.h-maths),
.mirror :deep(.h-meta) {
  color: var(--md-meta);
}
.mirror :deep(.h-quiet) {
  color: var(--faint);
}
.mirror :deep(.h-indent) {
  background: repeating-linear-gradient(90deg, var(--line) 0 1px, transparent 1px 2ch);
}
.marks,
textarea {
  position: absolute;
  inset: 0 0 0 56px;
}
.marks {
  left: 0;
  pointer-events: none;
}
.marks :deep(i) {
  position: absolute;
  border-radius: 3px;
}
.marks :deep(.here) {
  left: 48px;
  right: 0;
  border-radius: 0;
  background: color-mix(in srgb, var(--sunken) 60%, transparent);
}
.marks :deep(.hit) {
  background: color-mix(in srgb, var(--qh-amber) 32%, transparent);
}
.marks :deep(.hit.on) {
  background: color-mix(in srgb, var(--qh-amber) 62%, transparent);
  box-shadow: 0 0 0 1px var(--warn);
}
.marks :deep(.pair) {
  box-shadow: inset 0 0 0 1.5px var(--focus);
}
.marks :deep(.more) {
  background: var(--mark);
}
.marks :deep(.caret) {
  min-width: 2px;
  background: var(--action);
}
.marks :deep(.trouble) {
  border-radius: 0;
  border-bottom: 2px dotted var(--warn);
}
textarea {
  display: block;
  width: calc(100% - 56px);
  height: 100%;
  margin: 0;
  padding: 0;
  border: 0;
  resize: none;
  overflow: hidden;
  outline: none;
  background: none;
  font: inherit;
  line-height: inherit;
  color: transparent;
  caret-color: var(--ink);
  cursor: text;
  user-select: text;
  z-index: 2;
}
textarea::selection {
  background: var(--mark);
  color: transparent;
}
</style>
