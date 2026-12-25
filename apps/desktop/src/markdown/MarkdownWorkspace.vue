<script setup lang="ts">
/** An open Markdown document: source, live preview and printed pages, with everything that can be done to it. */
import { computed, nextTick, onMounted, onUnmounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { MdCompared } from '@/bindings/MdCompared';
import type { MdDrawingTemplate } from '@/bindings/MdDrawingTemplate';
import type { MdHeading } from '@/bindings/MdHeading';
import type { MarkdownView } from '@/bindings/MarkdownView';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import SliderField from '@/components/SliderField.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import { call } from '@/lib/bridge';
import type { Act } from '@/lib/markdown/acts';
import { plural } from '@/lib/format';
import type { Desk } from '@/lib/markdown/desk';
import { hunks, type Hunk } from '@/lib/markdown/diff';
import * as drawings from '@/lib/markdown/drawings';
import type { Fenced } from '@/lib/markdown/preview';
import * as sections from '@/lib/markdown/sections';
import * as lists from '@/lib/markdown/lists';
import * as links from '@/lib/markdown/links';
import * as paste from '@/lib/markdown/paste';
import * as repair from '@/lib/markdown/repair';
import { snippets, tableActs } from '@/lib/markdown/snippets';
import * as table from '@/lib/markdown/table';
import { put, type Span } from '@/lib/markdown/text';
import { beside as letter, several, tidied, wordAt } from '@/lib/markdown/typing';
import type { Hit } from '@/lib/markdown/find';
import type { MdChange } from '@/bindings/MdChange';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { hint, useShortcuts, useVisible, type CommandName } from '@/lib/shortcuts';
import {
  actions,
  dropped,
  notify,
  openFiles,
  openTool,
  outside,
  report,
  studioActions,
  savers,
  saveSettings,
  settings,
  tabs,
  unsaved,
} from '@/lib/store';
import { copyText } from '@/lib/clipboard';
import BlockMenu from './BlockMenu.vue';
import CheckList from './CheckList.vue';
import DrawingDialog from './DrawingDialog.vue';
import DiffList from './DiffList.vue';
import FindBar from './FindBar.vue';
import FolderList from './FolderList.vue';
import LinkDialog from './LinkDialog.vue';
import LivePreview from './LivePreview.vue';
import OutlineList from './OutlineList.vue';
import PasteTable from './PasteTable.vue';
import PrintPreview from './PrintPreview.vue';
import PublishDialog from './PublishDialog.vue';
import QuickSwitch from './QuickSwitch.vue';
import RepairTable from './RepairTable.vue';
import SourceEditor from './SourceEditor.vue';
const props = defineProps<{ id: string; desk: Desk }>();
const d = props.desk,
  l = d.lines;
const editor = useTemplateRef('editor'),
  preview = useTemplateRef('preview'),
  outline = useTemplateRef('outline');
const visible = useVisible();

// ---- how it looks ----
type Mode = 'read' | 'source' | 'split' | 'print';
const look = computed(() => settings.markdown);
const mode = ref<Mode>(settings.markdown.mode as Mode),
  side = ref(settings.markdown.side),
  panel = ref<'outline' | 'files' | 'checks'>('outline'),
  menu = ref<'' | 'look' | 'save' | 'table'>(''),
  quiet = ref(false);
let writing = 0;
function set(patch: Partial<MarkdownView>) {
  Object.assign(settings.markdown, patch);
  // A slider sends many values; the last one is kept. A view is chosen once and kept at once.
  clearTimeout(writing);
  writing = window.setTimeout(() => void saveSettings({ markdown: { ...settings.markdown } }), patch.mode ? 0 : 400);
}
const modes: { value: Mode; label: string; icon: 'book' | 'code' | 'compare' | 'print' }[] = [
  { value: 'read', label: 'Read', icon: 'book' },
  { value: 'source', label: 'Source', icon: 'code' },
  { value: 'split', label: 'Source and preview', icon: 'compare' },
  { value: 'print', label: 'Print preview', icon: 'print' },
];
const shows = computed(() => ({
  source: mode.value === 'source' || mode.value === 'split',
  live: mode.value === 'read' || mode.value === 'split',
}));
/** The place a reader is at, as a place in the text. */
let place = 0;
let leader: 'source' | 'live' = 'source';
function note() {
  if (mode.value === 'print') return;
  if (shows.value.source && (leader === 'source' || mode.value === 'source')) {
    const t = editor.value?.top();
    if (t) place = l.start(t.line) + t.part * l.text[t.line]!.length;
  } else if (shows.value.live) place = d.ahead(Math.round(preview.value?.top()?.at ?? 0));
}
async function show(m: Mode) {
  if (m === mode.value) return;
  note();
  mode.value = m;
  set({ mode: m });
  await nextTick();
  await new Promise((r) => requestAnimationFrame(r));
  if (shows.value.source) {
    const [line, column] = l.place(Math.round(place));
    editor.value?.goTop(line, column / Math.max(1, l.text[line]!.length));
  }
  if (shows.value.live) preview.value?.lead(d.behindOf(Math.round(place)), false);
  if (shows.value.source) editor.value?.focus();
}
// ---- both sides scroll together ----
const active = ref(-1);
function sourceMoved(writing = false) {
  const t = editor.value?.top();
  if (!t) return;
  // While someone writes, the heading is the one at the cursor, not the one on top.
  if (!writing && (mode.value === 'source' || leader === 'source'))
    active.value = sections.current(d.headings.value, l.start(t.line) + l.text[t.line]!.length + 1);
  if (mode.value !== 'split' || leader !== 'source') return;
  const length = l.text[t.line]!.length + 1;
  preview.value?.lead(d.behindOf(l.start(t.line)) + t.part * length, t.end);
}
function liveMoved() {
  if (mode.value === 'split' && leader !== 'live') return;
  const t = preview.value?.top();
  if (!t) return;
  const at = d.ahead(Math.round(t.at));
  active.value = sections.current(d.headings.value, at + 2);
  if (mode.value !== 'split') return;
  const [line, column] = l.place(at);
  editor.value?.goTop(line, column / (l.text[line]!.length + 1));
}
watch(d.selection, (s) => {
  if (leader === 'source' && shows.value.source) active.value = sections.current(d.headings.value, s.start);
});
/** Shows on the other side what is being written. */
watch(d.drawn, () => {
  if (mode.value === 'split' && leader === 'source') sourceMoved(true);
});

// ---- going places ----
const back = ref<number[]>([]),
  on = ref<number[]>([]);
function here(): number {
  if (shows.value.source) return d.selection.value.start;
  note();
  return Math.round(place);
}
/** Goes to a place in the text, and remembers where that was from. */
function go(at: number, focus = true, remember = true) {
  if (remember) {
    const from = here();
    if (back.value.at(-1) !== from) back.value = [...back.value.slice(-99), from];
    on.value = [];
  }
  const n = Math.max(0, Math.min(l.length, at));
  if (shows.value.source) {
    leader = 'source';
    d.extras.value = [];
    d.selection.value = { start: n, end: n };
    editor.value?.show(n, 'top');
    if (focus) editor.value?.focus();
  } else {
    d.selection.value = { start: n, end: n };
    if (mode.value === 'print') void show('read').then(() => preview.value?.lead(n, false));
    else preview.value?.lead(d.behindOf(n), false);
  }
  active.value = sections.current(d.headings.value, n);
}
/** Goes to where one was before, or on again. */
function travel(by: -1 | 1) {
  const [from, to] = by < 0 ? [back, on] : [on, back];
  const n = from.value.at(-1);
  if (n === undefined) return;
  to.value = [...to.value, here()];
  from.value = from.value.slice(0, -1);
  go(n, true, false);
}
function picked(at: number) {
  if (mode.value !== 'split') return;
  const n = d.ahead(at);
  d.extras.value = [];
  leader = 'source';
  d.selection.value = { start: n, end: n };
  editor.value?.show(n);
  editor.value?.focus();
}
const web = ref<string | null>(null);
function follow(to: string) {
  if (/^[a-z][a-z0-9+.-]+:|^\/\//i.test(to)) {
    web.value = to;
    return;
  }
  if (to.startsWith('#')) {
    const at =
      preview.value?.anchor(decode(to.slice(1))) ?? d.headings.value.find((h) => h.anchor === decode(to.slice(1)))?.start;
    if (at === undefined || at === null)
      notify('That place isn’t in this document', `Nothing here has the name ${to.slice(1)}.`, 'error');
    else go(d.ahead(at));
    return;
  }
  void beside(to);
}
const decode = (s: string) => {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
};
/** Opens another document this one links to, when its folder was allowed. */
async function beside(to: string) {
  const address = to.split('#')[0]!;
  try {
    const [state] = await d.files([address]);
    if (state === 'ask' && !(await d.allowFolder())) return;
    const f = await d.beside(address);
    if (f) openTool('markdown-studio', [f]);
    else
      notify(
        'This file can’t be opened from here',
        state === 'missing' ? 'It wasn’t found where the link says.' : 'Only Markdown files open from a link.',
        'error',
      );
  } catch (e) {
    report(e);
  }
}

// ---- saving ----
const tab = computed(() => tabs.find((t) => t.id === props.id));
watch(d.name, (n) => {
  if (tab.value) tab.value.title = n;
});
unsaved.set(props.id, () => !d.saved.value);
savers.set(props.id, () => save());
/** Addresses that would lead nowhere from the new folder. */
const moving = shallowRef<{ list: [string, string][]; done: (change: boolean | null) => void } | null>(null);
async function save(over = false): Promise<boolean> {
  try {
    await settled;
    const r = await d.save(over);
    if (r.state === 'place') return await saveAs();
    if (r.state === 'conflict') {
      d.outside.value ??= 'changed';
      await compare();
      return false;
    }
    notify('Saved', r.name);
    return true;
  } catch (e) {
    report(e);
    return false;
  }
}
async function saveAs(copy = false): Promise<boolean> {
  menu.value = '';
  try {
    const name = /\.(md|markdown|mdown|mkd|txt)$/i.test(d.name.value) ? d.name.value : `${d.name.value}.md`;
    const g = await call('pickSave', { name });
    if (!g) return false;
    const list = d.folder.value === null ? [] : await d.moved(g.grant);
    if (list.length && !copy) {
      const change = await new Promise<boolean | null>((done) => (moving.value = { list, done }));
      moving.value = null;
      if (change === null) return false;
      if (change) await d.command({ do: 'addresses', list });
    }
    const r = await d.saveAs(g.grant, copy);
    if (r.state === 'saved') notify(copy ? 'A copy was saved' : 'Saved', r.name);
    return r.state === 'saved';
  } catch (e) {
    report(e);
    return false;
  }
}

// ---- changes by others ----
const compared = shallowRef<{ made: MdCompared; list: Hunk[] } | null>(null);
watch(
  () => outside.get(d.session),
  async (c) => {
    if (!c) return;
    outside.delete(d.session);
    if (c === 'changed' && d.saved.value) {
      // Nothing here would be lost, so the new state is simply shown.
      await d.reload().catch(report);
      notify(d.name.value, 'It was changed by another program and has been loaded again.');
    } else d.outside.value = c;
  },
  { immediate: true },
);
async function compare() {
  try {
    const made = await d.compare();
    compared.value = { made, list: hunks(l, made.change.edits) };
  } catch (e) {
    report(e);
  }
}
/** What was decided about a change by others, which saving has to wait for. */
let settled = Promise.resolve();
function settle(how: 'theirs' | 'merge' | 'mine') {
  const c = compared.value;
  compared.value = null;
  settled = (async () => {
    try {
      if (how === 'theirs') return await d.reload();
      // Refused when the file changed once more since it was compared.
      await d.seen();
      if (how === 'merge' && c?.made.merge) d.edit(c.made.merge);
    } catch (e) {
      report(e);
    }
  })();
}

// ---- what can be done ----
const heading = computed(() => {
  void d.version.value;
  const m = /^(#{1,6})(?=\s|$)/.exec(l.text[l.line(d.selection.value.start)] ?? '');
  return m ? m[1]!.length : 0;
});
const engine = (command: Parameters<Desk['command']>[0]) => () => {
  void d.command(command).catch(report);
  editor.value?.focus();
};
const make = (f: (a: number, b: number) => ReturnType<typeof lists.tick>) => () => {
  const s = d.selection.value;
  editor.value?.make(f(s.start, s.end));
  editor.value?.focus();
};
const quietly = async () => {
  quiet.value = !quiet.value;
  // The button that was pressed is gone, and with it the focus that Escape needs.
  await nextTick();
  if (shows.value.source) editor.value?.focus();
  else preview.value?.scroller?.focus();
  try {
    // All of the page, so that messages are seen as well.
    if (quiet.value) await document.documentElement.requestFullscreen();
    // Somebody may have gone back while the system was still making the window large.
    if (!quiet.value && document.fullscreenElement) await document.exitFullscreen();
  } catch {
    // Where the system doesn't allow it, only the bars go.
  }
};
const left = () => {
  if (!document.fullscreenElement) quiet.value = false;
};
onMounted(() => document.addEventListener('fullscreenchange', left));

// ---- putting things in ----
const adding = ref<{ at: number; slash: boolean; x: number; y: number; below: number } | null>(null),
  blocks = useTemplateRef('blocks');
/** What was typed behind the slash. */
const typedWords = computed(() => {
  void d.version.value;
  const a = adding.value;
  return a?.slash ? l.slice(a.at + 1, d.selection.value.end) : '';
});
function offer(slash: boolean) {
  const b = editor.value?.caret();
  if (!b || d.locked) return;
  adding.value = { at: d.selection.value.end - (slash ? 1 : 0), slash, x: b.left, y: b.top, below: b.height };
}
watch([d.selection, d.version], () => {
  const a = adding.value;
  if (!a) return;
  const n = d.selection.value.end;
  if (
    a.slash
      ? n <= a.at || l.slice(a.at, a.at + 1) !== '/' || /\s/.test(typedWords.value) || typedWords.value.length > 24
      : n !== a.at
  )
    adding.value = null;
});
function pick(a: Act) {
  const own = adding.value;
  adding.value = null;
  if (own?.slash) d.edit(put(own.at, d.selection.value.end, ''));
  a.run();
  editor.value?.focus();
}
function keyed(e: KeyboardEvent) {
  if (!adding.value) return;
  if (e.key === 'Escape') {
    e.preventDefault();
    adding.value = null;
  } else blocks.value?.key(e);
}
/** Makes a change, or says why it can't be made. */
function apply(c: MdChange | string | null) {
  if (typeof c === 'string') notify('This can’t be done here', c, 'error');
  else if (c) editor.value?.make(c);
  editor.value?.focus();
}
const inCode = () => !!d.moods.of(l.line(d.selection.value.start));

// Links and pictures
const linking = shallowRef<{ now: Omit<links.Linked, 'range'>; range: Span; known: boolean } | null>(null);
function link(picture: boolean) {
  const s = d.selection.value,
    own = links.linkAt(l, s.start);
  if (own && own.picture === picture && s.end <= own.range.end) {
    linking.value = { now: own, range: own.range, known: true };
    return;
  }
  const range = s.end > s.start ? s : (!picture && wordAt(l, s.start)) || s,
    words = l.slice(range.start, range.end);
  const address = /^(https?:\/\/|mailto:)\S+$/i.test(words);
  linking.value = {
    now: { picture, words: address ? '' : words, address: address ? words : '', title: '', attributes: '' },
    range,
    known: false,
  };
}
function linked(text: string | null) {
  const k = linking.value;
  linking.value = null;
  if (!k) return;
  apply(put(k.range.start, k.range.end, text ?? k.now.words));
}

// Tables
const pasted = ref<string | null>(null),
  broken = ref<[number, number] | null>(null),
  asHtml = shallowRef<table.Table | null>(null);
const inTable = computed(() => {
  void d.version.value;
  const line = l.line(d.selection.value.start);
  return shows.value.source && l.text[line]!.includes('|') && !d.moods.of(line);
});
const tableHere = () => table.around(l, l.line(d.selection.value.start));
function mend(at = d.selection.value.start) {
  const r = repair.stretch(l, l.line(at));
  if (r) broken.value = r;
  else notify('No table is here', 'Put the cursor into the rows of a table first.', 'error');
}
function mended(lines: string[]) {
  const [a, z] = broken.value!;
  broken.value = null;
  const from = l.start(a);
  apply(put(from, l.start(z) + l.text[z]!.length, lines.join(d.state.value.lineEnd), from));
}
async function copyTable(how: '\t' | ',' | 'md') {
  const t = tableHere();
  if (!t) return apply('Put the cursor into a table first.');
  const ok = await copyText(how === 'md' ? table.print({ ...t, lead: '' }).join('\n') : paste.divided(t.rows, how));
  if (ok) notify('Table copied', { '\t': 'With tabs, for spreadsheets.', ',': 'As CSV.', md: 'As Markdown.' }[how]);
  editor.value?.focus();
}
function toHtml() {
  const t = asHtml.value;
  asHtml.value = null;
  if (!t) return;
  const from = l.start(t.from);
  apply(put(from, l.start(t.to) + l.text[t.to]!.length, paste.html(t).join(d.state.value.lineEnd), from));
}
function putTable(rows: string[][], plain: boolean) {
  pasted.value = null;
  const at = d.selection.value,
    cells = plain ? rows.map((r) => r.map(paste.toCell)) : rows;
  if (table.around(l, l.line(at.start)))
    return apply(table.fill(l, at.start, cells.length && !cells[0]!.length ? cells.slice(1) : cells));
  apply(links.block(l, at.end, paste.lines(paste.toTable(rows, '', plain), '\n')));
}
/** Text from elsewhere, with the line ends of this document. In a table it stays in its cell. */
function insert(text: string) {
  const s = d.selection.value,
    cell = !inCode() && /[\r\n]/.test(text.trim()) && l.line(s.start) === l.line(s.end) && table.around(l, l.line(s.start));
  const own = cell
    ? text
        .trim()
        .replace(/\\?\|/g, '\\|')
        .replace(/\r\n|\r|\n/g, '<br>')
    : (editor.value?.ends(text) ?? text);
  const all = [s, ...d.extras.value];
  if (all.length === 1) return apply(put(s.start, s.end, own));
  const r = several(all, (x) => ({ ...x, text: own }));
  editor.value?.make(r.change, 'whole', r.extras);
}
async function pasteIn(e: ClipboardEvent) {
  if (d.locked) return;
  const text = e.clipboardData?.getData('text/plain') ?? '',
    picture = [...(e.clipboardData?.items ?? [])].some((i) => i.type.startsWith('image/'));
  if (!text) {
    if (!picture) return;
    try {
      const f = (await call('pasteImage'))[0];
      if (f) shots.value = [...shots.value, { file: f, name: `screenshot-${stamp()}` }];
      else notify('There’s no picture to paste', 'Copy a picture first.');
    } catch (x) {
      report(x);
    }
    return;
  }
  const s = d.selection.value;
  if (
    s.end > s.start &&
    !inCode() &&
    /^(https?:\/\/|mailto:)\S+$/i.test(text.trim()) &&
    !/[\r\n]/.test(l.slice(s.start, s.end)) &&
    !d.extras.value.length
  )
    return apply(
      put(
        s.start,
        s.end,
        links.write({ picture: false, words: l.slice(s.start, s.end), address: text.trim(), title: '', attributes: '' }),
      ),
    );
  if (!inCode() && !d.extras.value.length && (paste.guess(text) || (paste.markdown(text) && tableHere()))) {
    pasted.value = text;
    return;
  }
  insert(text);
}

// Pictures from the clipboard or dropped on the window
const shots = shallowRef<{ file: OpenedFile; name: string }[]>([]),
  shotName = ref('');
watch(shots, (list, old) => {
  if (list[0] && list[0] !== old[0]) shotName.value = list[0].name;
});
const stamp = () => {
  const n = new Date(),
    two = (x: number) => String(x).padStart(2, '0');
  return `${n.getFullYear()}-${two(n.getMonth() + 1)}-${two(n.getDate())}-${two(n.getHours())}${two(n.getMinutes())}${two(n.getSeconds())}`;
};
async function keepShot() {
  const own = shots.value[0];
  if (!own) return;
  try {
    if (d.folder.value === null && !(await saveAs())) return;
    const address = await d.keep(own.file, shotName.value.trim() || own.name);
    shots.value = shots.value.slice(1);
    const text = links.write({
      picture: true,
      words: (shotName.value.trim() || own.name).replace(/[-_]+/g, ' '),
      address: address.replace(/^<(.*)>$/, '$1'),
      title: '',
      attributes: '',
    });
    apply(put(d.selection.value.start, d.selection.value.end, text));
  } catch (e) {
    report(e);
  }
}
function drop(files: OpenedFile[]) {
  const is = (f: OpenedFile) => /\.(png|jpe?g|webp|gif|avif|bmp|tiff?)$/i.test(f.name);
  const pictures = d.locked || !shows.value.source ? [] : files.filter(is);
  shots.value = [...shots.value, ...pictures.map((file) => ({ file, name: file.name.replace(/\.\w+$/, '') }))];
  const rest = files.filter((f) => !pictures.includes(f));
  if (rest.length) void openFiles(rest);
}
watch(
  visible,
  (v) => {
    if (v) dropped.value = drop;
    else if (dropped.value === drop) dropped.value = null;
  },
  { immediate: true },
);
onUnmounted(() => {
  if (dropped.value === drop) dropped.value = null;
});

// More cursors
function nextMatch() {
  const s = d.selection.value;
  if (s.start === s.end) {
    const w = wordAt(l, s.start);
    if (w) d.selection.value = w;
    return;
  }
  const words = l.slice(s.start, s.end),
    text = l.all(),
    all = [s, ...d.extras.value],
    last = d.extras.value.at(-1) ?? s;
  const taken = (n: number) => all.some((x) => x.start < n + words.length && n < x.end);
  let n = text.indexOf(words, last.end);
  if (n < 0) n = text.indexOf(words);
  while (n >= 0 && taken(n)) n = text.indexOf(words, n + 1);
  if (n < 0) return;
  d.extras.value = [...d.extras.value, { start: n, end: n + words.length }];
  editor.value?.show(n);
}
function another(by: 1 | -1) {
  const all = [d.selection.value, ...d.extras.value].map((s) => s.end).sort((a, b) => a - b),
    [line, column] = l.place(by < 0 ? all[0]! : all.at(-1)!);
  if (line + by < 0 || line + by >= l.count) return;
  // The column is counted in whole letters, never in the middle of one.
  let n = l.start(line + by);
  const end = l.offset(line + by, column);
  while (n < end) n = letter(l, n, 1);
  d.extras.value = tidied([d.selection.value, ...d.extras.value, { start: n, end: n }]).slice(1);
  editor.value?.show(n);
}

// Finding
const finding = ref<'' | 'find' | 'replace'>(''),
  finder = useTemplateRef('finder'),
  hits = shallowRef<Hit[]>([]),
  hit = ref(-1);
async function find(replace: boolean) {
  if (!shows.value.source) await show('split');
  if (finding.value) await finder.value?.start(replace);
  else finding.value = replace ? 'replace' : 'find';
}
function found(h: Hit) {
  leader = 'source';
  d.extras.value = [];
  d.selection.value = { start: h.start, end: h.end };
}
function closeFind() {
  finding.value = '';
  editor.value?.focus();
}
function everyHit(list: Hit[]) {
  if (!list.length) return;
  if (list.length > 1000) notify('Only the first 1,000 places are selected');
  const [first, ...rest] = list.slice(0, 1000).map(({ start, end }) => ({ start, end }));
  d.selection.value = first!;
  d.extras.value = rest;
  closeFind();
}
const examples = shallowRef<MdDrawingTemplate[]>([]),
  choosing = ref(false);
onMounted(() => void drawings.templates().then((t) => (examples.value = t), report));
function putDrawing(t: MdDrawingTemplate) {
  choosing.value = false;
  const text = drawings.written(t),
    a = text.indexOf('\u0001');
  apply(links.block(l, d.selection.value.end, text.replace('\u0001', ''), a, a));
}
const switching = ref(false),
  reverting = ref(false),
  publishing = ref(false),
  /** The selected text that becomes a picture. */
  picturing = ref<[number, number]>();
onMounted(() => studioActions.set(props.id, { export: () => void show('print') }));
onUnmounted(() => studioActions.delete(props.id));
function picture() {
  const { start, end } = d.selection.value;
  if (!shows.value.source || !l.slice(start, end).trim())
    return notify('Nothing is selected', 'Select text in the source first.', 'error');
  picturing.value = [start, end];
}
const troubles = computed(() =>
  d.diagnostics.value.slice(0, 2000).map((x) => ({ start: d.ahead(x.range.start), end: d.ahead(x.range.end) })),
);

const acts = computed<Act[]>(() => {
  const write: Act[] = [
    ...[1, 2, 3, 4, 5, 6].map((n): Act => ({
      id: `h${n}`,
      group: 'Blocks',
      label: `Heading ${n}`,
      words: 'title section',
      icon: 'text',
      run: engine({ do: 'heading', level: n }),
    })),
    { id: 'md-strong', group: 'Text', label: 'Bold', icon: 'bold', run: engine({ do: 'strong' }) },
    { id: 'md-emphasis', group: 'Text', label: 'Italic', icon: 'italic', run: engine({ do: 'emphasis' }) },
    { id: 'md-strike', group: 'Text', label: 'Strike through', icon: 'strike', run: engine({ do: 'strike' }) },
    { id: 'md-highlight', group: 'Text', label: 'Highlight', icon: 'highlight', run: engine({ do: 'highlight' }) },
    { id: 'md-code', group: 'Text', label: 'Code in a line', icon: 'code', run: engine({ do: 'code' }) },
    { id: 'md-bullets', group: 'Blocks', label: 'List', icon: 'batch', words: 'bullets points', run: engine({ do: 'bullets' }) },
    {
      id: 'md-numbers',
      group: 'Blocks',
      label: 'Numbered list',
      icon: 'hash',
      words: 'ordered steps',
      run: engine({ do: 'numbers' }),
    },
    { id: 'md-tasks', group: 'Blocks', label: 'Tasks', icon: 'checklist', words: 'todo check', run: engine({ do: 'tasks' }) },
    { id: 'md-quote', group: 'Blocks', label: 'Quote', icon: 'note', run: engine({ do: 'quote' }) },
    { id: 'md-up', group: 'Lines', label: 'Move up', icon: 'up', run: make((a, b) => lists.moveLines(l, a, b, -1)) },
    { id: 'md-down', group: 'Lines', label: 'Move down', icon: 'down', run: make((a, b) => lists.moveLines(l, a, b, 1)) },
    { id: 'md-copy', group: 'Lines', label: 'Copy line below', icon: 'copy', run: make((a, b) => lists.copyLines(l, a, b)) },
    { id: 'md-drop', group: 'Lines', label: 'Delete line', icon: 'trash', run: make((a, b) => lists.dropLines(l, a, b)) },
    ...snippets.map((x): Act => ({
      id: x.id,
      group: 'Blocks',
      label: x.label,
      icon: x.icon,
      words: x.words,
      run: () => {
        const text = x.text(d),
          a = text.indexOf('\u0001'),
          z = text.indexOf('\u0001', a + 1),
          plain = text.replace(/\u0001/g, '');
        apply(links.block(l, d.selection.value.end, plain, a < 0 ? plain.length : a, z < 0 ? (a < 0 ? plain.length : a) : z - 1));
      },
    })),
    { id: 'md-link', group: 'Blocks', label: 'Link…', icon: 'link', words: 'address url', run: () => link(false) },
    {
      id: 'drawing',
      group: 'Blocks',
      label: 'Drawing…',
      icon: 'ink',
      words: 'diagram chart map mermaid',
      run: () => (choosing.value = true),
    },
    ...examples.value.map((t, i): Act => ({
      id: `drawing-${i}`,
      group: 'Drawings',
      label: t.name,
      icon: drawings.icons[t.group] ?? 'ink',
      words: `drawing diagram ${t.group} ${t.language}`,
      run: () => putDrawing(t),
    })),
    { id: 'picture', group: 'Blocks', label: 'Picture…', icon: 'image', words: 'image photo', run: () => link(true) },
    {
      id: 'md-tick',
      group: 'Lines',
      label: 'Tick or clear a task',
      icon: 'check',
      run: () =>
        lists.tick(l, d.selection.value.start, d.selection.value.end)
          ? make((a, b) => lists.tick(l, a, b))()
          : engine({ do: 'toggle-task' })(),
    },
    {
      id: 'renumber',
      group: 'Lines',
      label: 'Number this list again',
      icon: 'hash',
      words: 'renumber',
      run: make((a) => lists.renumber(l, a)),
    },
    {
      id: 'item-in',
      group: 'Lines',
      label: 'Move the item in',
      icon: 'chevron',
      words: 'indent nest',
      run: make((a, b) => lists.shift(l, a, b, 1)),
    },
    {
      id: 'item-out',
      group: 'Lines',
      label: 'Move the item out',
      icon: 'left',
      words: 'outdent',
      run: make((a, b) => lists.shift(l, a, b, -1)),
    },
    {
      id: 'md-next',
      group: 'Lines',
      label: 'Also select the next match',
      icon: 'cursor',
      words: 'cursor multiple',
      run: nextMatch,
    },
    { id: 'md-above', group: 'Lines', label: 'Another cursor above', icon: 'cursor', words: 'multiple', run: () => another(-1) },
    { id: 'md-below', group: 'Lines', label: 'Another cursor below', icon: 'cursor', words: 'multiple', run: () => another(1) },
    { id: 'md-replace', group: 'Document', label: 'Find and replace', icon: 'search', run: () => void find(true) },
    ...(inTable.value
      ? [
          ...tableActs.map((x): Act => ({
            id: `t-${x.act}`,
            group: 'Table',
            label: x.label,
            icon: x.icon,
            words: 'table',
            run: () => apply(table.act(l, d.selection.value.start, x.act, settings.language)),
          })),
          {
            id: 't-tsv',
            group: 'Table',
            label: 'Copy for a spreadsheet',
            icon: 'copy',
            words: 'table tsv excel',
            run: () => void copyTable('\t'),
          } as Act,
          {
            id: 't-csv',
            group: 'Table',
            label: 'Copy as CSV',
            icon: 'copy',
            words: 'table',
            run: () => void copyTable(','),
          } as Act,
          {
            id: 't-md',
            group: 'Table',
            label: 'Copy as Markdown',
            icon: 'copy',
            words: 'table',
            run: () => void copyTable('md'),
          } as Act,
          {
            id: 't-html',
            group: 'Table',
            label: 'Turn into HTML…',
            icon: 'code',
            words: 'table joined cells',
            run: () => (asHtml.value = tableHere()),
          } as Act,
          { id: 't-repair', group: 'Table', label: 'Repair…', icon: 'repair', words: 'table broken', run: () => mend() } as Act,
        ]
      : []),
    {
      id: 'toc',
      group: 'Document',
      label: 'Insert or renew the list of contents',
      icon: 'book',
      words: 'toc table of contents',
      run: () => void d.flush().then(make((a) => sections.refresh(l, d.headings.value, a))),
    },
  ];
  return [
    ...(shows.value.source && !d.locked ? write : []),
    { id: 'md-fold', group: 'View', label: 'Fold or unfold here', icon: 'chevron-down', run: () => editor.value?.foldHere() },
    { id: 'fold-headings', group: 'View', label: 'Fold all sections', icon: 'chevron', run: () => editor.value?.foldAll(false) },
    { id: 'fold-code', group: 'View', label: 'Fold all code', icon: 'chevron', run: () => editor.value?.foldAll(false, true) },
    { id: 'unfold', group: 'View', label: 'Unfold everything', icon: 'chevron-down', run: () => editor.value?.foldAll(true) },
    ...modes.map((m): Act => ({ id: m.value, group: 'View', label: m.label, icon: m.icon, run: () => void show(m.value) })),
    {
      id: 'md-quiet',
      group: 'View',
      label: 'Only the text',
      icon: 'highlight',
      words: 'zen full screen distraction',
      run: () => void quietly(),
    },
    {
      id: 'typewriter',
      group: 'View',
      label: 'Keep the line in the middle',
      icon: 'align-centre',
      words: 'typewriter',
      run: () => set({ typewriter: !look.value.typewriter }),
    },
    {
      id: 'focus',
      group: 'View',
      label: 'Dim other paragraphs',
      icon: 'contrast',
      words: 'focus',
      run: () => set({ focus: !look.value.focus }),
    },
    { id: 'find', group: 'Document', label: 'Find', icon: 'search', run: () => void find(false) },
    {
      id: 'switch',
      group: 'Document',
      label: 'Go to a document or heading',
      icon: 'folder',
      run: () => (switching.value = true),
    },
    ...(d.folder.value !== null && !d.saved.value
      ? [
          {
            id: 'revert',
            group: 'Document',
            label: 'Go back to the saved file…',
            icon: 'history',
            words: 'restore revert',
            run: () => (reverting.value = true),
          } as Act,
        ]
      : []),
    { id: 'save', group: 'Document', label: 'Save', icon: 'save', run: () => void save() },
    { id: 'save-as', group: 'Document', label: 'Save as…', icon: 'save', run: () => void saveAs() },
    { id: 'copy-doc', group: 'Document', label: 'Save a copy…', icon: 'copy', words: 'duplicate', run: () => void saveAs(true) },
    {
      id: 'print',
      group: 'Document',
      label: 'Print or save as PDF…',
      icon: 'print',
      words: 'pages export paper',
      run: () => void show('print'),
    },
    {
      id: 'publish',
      group: 'Document',
      label: 'Save in another format…',
      icon: 'doc',
      words: 'export word docx html web page png jpeg svg zip bundle',
      run: () => (publishing.value = true),
    },
    {
      id: 'picture-of-selection',
      group: 'Document',
      label: 'Save the selection as a picture…',
      icon: 'image',
      words: 'export selected text png jpeg image',
      run: picture,
    },
  ];
});
const run = (id: string) => () => acts.value.find((a) => a.id === id)?.run();
watch(
  acts,
  (list) =>
    actions.set(
      props.id,
      list.map((a) => ({ label: a.label, words: a.words, icon: a.icon, run: a.run })),
    ),
  { immediate: true },
);
const has = (id: string) => acts.value.some((a) => a.id === id);
/** Commands whose shortcut can be chosen and that go by the same name. */
const inText = [
  'md-strong',
  'md-emphasis',
  'md-code',
  'md-strike',
  'md-highlight',
  'md-bullets',
  'md-numbers',
  'md-tasks',
  'md-quote',
  'md-up',
  'md-down',
  'md-copy',
  'md-drop',
  'md-fold',
  'md-quiet',
  'md-link',
  'md-tick',
  'md-next',
  'md-above',
  'md-below',
] as const;
useShortcuts({
  ...Object.fromEntries(inText.map((n) => [n, run(n)])),
  find: () => void find(false),
  'md-replace': () => void find(true),
  'md-switch': () => (switching.value = true),
  save: () => void save(),
  'save-as': () => void saveAs(),
  print: () => void show('print'),
  undo: () => void d.undo(),
  redo: () => void d.redo(),
  'zoom-in': () => set({ size: Math.min(40, look.value.size + 1) }),
  'zoom-out': () => set({ size: Math.max(8, look.value.size - 1) }),
  'zoom-fit': () => set({ size: 15 }),
  'md-view': () => void show(modes[(modes.findIndex((m) => m.value === mode.value) + 1) % modes.length]!.value),
  'md-side': () => {
    side.value = !side.value;
    set({ side: side.value });
  },
  'md-back': () => travel(-1),
  'md-forward': () => travel(1),
});
let shifted: Promise<number> = Promise.resolve(-1),
  shifting = 0;
/** Moves one after the other. A key pressed again before the outline was renewed means the same section. */
function moveSection(i: number, by: 1 | -1) {
  const again = shifting++ > 0;
  shifted = shifted.then(async (last) => {
    try {
      // What was just typed can have moved the headings.
      const start = d.ahead(d.headings.value[i]?.start ?? 0);
      await d.flush();
      const at = again ? last : d.headings.value.findIndex((h) => h.start === start),
        c = at < 0 ? null : sections.move(l, d.headings.value, at, by);
      if (!c) return at;
      editor.value?.make(c);
      await d.flush();
      const now = d.headings.value.findIndex((h) => h.start === c.selection.start);
      void outline.value?.follow(now);
      return now;
    } catch (e) {
      report(e);
      return -1;
    } finally {
      shifting--;
    }
  });
}
function esc(e: KeyboardEvent) {
  if (e.defaultPrevented) return;
  if (menu.value) menu.value = '';
  else if (quiet.value) void quietly();
}
function outsideMenu(e: PointerEvent) {
  if (menu.value && !(e.target as HTMLElement).closest('.pop')) menu.value = '';
}
onMounted(() => {
  document.addEventListener('pointerdown', outsideMenu);
  void nextTick(() => {
    if (visible.value) editor.value?.focus();
    active.value = sections.current(d.headings.value, 1);
  });
});
onUnmounted(() => {
  document.removeEventListener('pointerdown', outsideMenu);
  document.removeEventListener('fullscreenchange', left);
});

// ---- the line at the bottom ----
const spot = computed(() => {
  void d.version.value;
  const s = d.selection.value,
    [line, column] = l.place(s.end);
  return { line: line + 1, column: [...l.text[line]!.slice(0, column)].length + 1, chosen: s.end - s.start };
});
const minutes = computed(() => Math.max(1, Math.round(d.state.value.words / 220)));
const encoding = computed(
  () =>
    ({ utf8: 'UTF-8', 'utf16-le': 'UTF-16', 'utf16-be': 'UTF-16', western: 'Western' })[d.state.value.encoding as string] ??
    'UTF-8',
);
const ends = computed(() => ({ '\r\n': 'CR LF', '\r': 'CR' })[d.state.value.lineEnd] ?? 'LF');
async function relink(address: string, picture = true) {
  try {
    const to = await d.choose(picture);
    if (to) await d.command({ do: 'addresses', list: [[address, to]] });
  } catch (e) {
    report(e);
  }
}
const allow = () => void d.allowFolder().catch(report);
/** Goes to a mistake where it can be put right. */
async function fix(at: number) {
  if (!shows.value.source) await show('split');
  go(at);
}
/** Lets a drawing read another file than the one its source names. */
async function dataFile(f: Fenced, name: string) {
  try {
    const to = await d.choose(false);
    if (!to) return;
    await d.flush();
    const from = f.block.range.start - f.part[3],
      [start, end] = [from + f.at, from + f.at + f.block.range.end - f.block.range.start],
      text = drawings.renamed(l.slice(start, end), name, to.replace(/^<(.*)>$/, '$1'));
    if (text !== null) d.edit(put(start, end, text));
  } catch (e) {
    report(e);
  }
}
const heads: [number, string][] = [
  [0, 'Text'],
  [1, 'Heading 1'],
  [2, 'Heading 2'],
  [3, 'Heading 3'],
  [4, 'Heading 4'],
  [5, 'Heading 5'],
  [6, 'Heading 6'],
];
/** The level that is there now is taken away again by the same command. */
const level = (n: number) => engine({ do: 'heading', level: n || heading.value })();
const tools: CommandName[] = [
  'md-strong',
  'md-emphasis',
  'md-code',
  'md-bullets',
  'md-numbers',
  'md-tasks',
  'md-quote',
  'md-link',
];
const icon = (id: string) => acts.value.find((a) => a.id === id);
const reading = computed(() => (look.value.width ? `${look.value.width}ch` : 'none'));
const jump = (h: MdHeading) => go(d.ahead(h.start));
function jumpTo(s: Span) {
  go(d.ahead(s.start));
}
</script>
<template>
  <div class="work" :class="{ side: side && !quiet, quiet }" :style="{ '--reading': reading }" @keydown.esc="esc">
    <div v-if="!quiet" class="strip fit-1120" role="toolbar" aria-label="Markdown tools">
      <button
        type="button"
        class="icon-btn"
        :aria-pressed="side"
        aria-label="Show the outline and files"
        :title="hint('md-side')"
        @click="
          side = !side;
          set({ side });
        "
      >
        <AppIcon name="sidebar" />
      </button>
      <SegmentedControl
        class="views"
        label="View"
        :model-value="mode"
        :options="modes.map((m) => ({ ...m, title: m.label }))"
        @update:model-value="show"
      />
      <button
        type="button"
        class="icon-btn"
        aria-label="Undo"
        :title="hint('undo')"
        :disabled="!d.undoable.value"
        @click="d.undo()"
      >
        <AppIcon name="undo" />
      </button>
      <button
        type="button"
        class="icon-btn"
        aria-label="Redo"
        :title="hint('redo')"
        :disabled="!d.redoable.value"
        @click="d.redo()"
      >
        <AppIcon name="redo" />
      </button>
      <template v-if="shows.source">
        <select
          class="select heads"
          aria-label="Kind of paragraph"
          :value="heading"
          :disabled="d.locked"
          @change="level(Number(($event.target as HTMLSelectElement).value))"
        >
          <option v-for="[n, w] in heads" :key="n" :value="n">{{ w }}</option>
        </select>
        <button
          v-for="t in tools"
          :key="t"
          type="button"
          class="icon-btn"
          :aria-label="icon(t)?.label"
          :title="hint(t).replace('Markdown: ', '')"
          :disabled="!has(t)"
          @click="run(t)()"
        >
          <AppIcon :name="icon(t)?.icon ?? 'text'" :size="18" />
        </button>
      </template>
      <template v-if="shows.source">
        <button
          type="button"
          class="icon-btn"
          aria-label="Insert"
          title="Insert (type / in an empty line)"
          :disabled="d.locked"
          @click="
            editor?.focus();
            editor?.reveal();
            offer(false);
          "
        >
          <AppIcon name="plus" :size="18" />
        </button>
        <div class="pop">
          <button
            type="button"
            class="icon-btn"
            aria-label="Table"
            title="Change the table at the cursor"
            :aria-expanded="menu === 'table'"
            :disabled="!inTable || d.locked"
            @click="menu = menu === 'table' ? '' : 'table'"
          >
            <AppIcon name="table" :size="18" />
          </button>
          <div v-if="menu === 'table'" class="menu tables scroll" role="menu" aria-label="Table">
            <button
              v-for="a in acts.filter((x) => x.group === 'Table')"
              :key="a.id"
              type="button"
              role="menuitem"
              class="row"
              @click="
                menu = '';
                a.run();
              "
            >
              <AppIcon :name="a.icon" :size="16" />{{ a.label }}
            </button>
          </div>
        </div>
      </template>
      <span class="grow" />
      <button type="button" class="icon-btn" aria-label="Find" :title="hint('find')" @click="find(false)">
        <AppIcon name="search" />
      </button>
      <div class="pop">
        <button
          type="button"
          class="icon-btn"
          aria-label="How it looks"
          title="Text size, width and focus"
          :aria-expanded="menu === 'look'"
          @click="menu = menu === 'look' ? '' : 'look'"
        >
          <AppIcon name="sliders" />
        </button>
        <div v-if="menu === 'look'" class="menu look stack" role="group" aria-label="How it looks">
          <SliderField
            label="Text size"
            :model-value="look.size"
            :min="10"
            :max="28"
            :step="1"
            unit="px"
            @update:model-value="set({ size: $event })"
          />
          <SliderField
            label="Space between lines"
            :model-value="Math.round(look.leading * 10) / 10"
            :min="1.2"
            :max="2.4"
            :step="0.1"
            @update:model-value="set({ leading: Math.round($event * 10) / 10 })"
          />
          <SliderField
            label="Longest line"
            :model-value="look.width || 160"
            :min="50"
            :max="160"
            :step="5"
            unit=" letters"
            @update:model-value="set({ width: $event >= 160 ? 0 : $event })"
          />
          <ToggleSwitch
            label="Keep the line in the middle"
            hint="The page moves while you write, like in a typewriter"
            :model-value="look.typewriter"
            @update:model-value="set({ typewriter: $event })"
          />
          <ToggleSwitch label="Dim other paragraphs" :model-value="look.focus" @update:model-value="set({ focus: $event })" />
          <button
            type="button"
            class="btn wide"
            @click="
              menu = '';
              quietly();
            "
          >
            Only the text
          </button>
        </div>
      </div>
      <div class="save pop">
        <button
          type="button"
          class="btn primary"
          aria-label="Save"
          :title="hint('save')"
          :disabled="d.saving.value"
          @click="save()"
        >
          <AppIcon name="save" :size="18" /><span class="bar-word">Save</span></button
        ><button
          type="button"
          class="btn primary arrow"
          aria-label="More save options"
          :aria-expanded="menu === 'save'"
          @click="menu = menu === 'save' ? '' : 'save'"
        >
          <AppIcon name="chevron-down" :size="16" />
        </button>
        <div v-if="menu === 'save'" class="menu" role="menu">
          <button type="button" role="menuitem" @click="saveAs()">Save as…</button
          ><button type="button" role="menuitem" @click="saveAs(true)">Save a copy…</button
          ><button
            type="button"
            role="menuitem"
            @click="
              menu = '';
              show('print');
            "
          >
            Print or save as PDF…</button
          ><button
            type="button"
            role="menuitem"
            @click="
              menu = '';
              publishing = true;
            "
          >
            Save in another format…</button
          ><button
            v-if="shows.source && spot.chosen"
            type="button"
            role="menuitem"
            @click="
              menu = '';
              picture();
            "
          >
            Save the selection as a picture…
          </button>
        </div>
      </div>
    </div>
    <aside v-if="side && !quiet" class="panel" aria-label="Document">
      <div class="seg" role="tablist" aria-label="Panel">
        <button type="button" role="tab" :aria-selected="panel === 'outline'" @click="panel = 'outline'">Outline</button
        ><button type="button" role="tab" :aria-selected="panel === 'files'" @click="panel = 'files'">Files</button
        ><button type="button" role="tab" :aria-selected="panel === 'checks'" @click="panel = 'checks'">Checks</button>
      </div>
      <div class="inside scroll">
        <OutlineList
          ref="outline"
          v-if="panel === 'outline'"
          :headings="d.headings.value"
          :active="active"
          :locked="d.locked"
          @go="jump"
          @move="moveSection"
        />
        <CheckList
          v-else-if="panel === 'checks'"
          :desk="d"
          @go="jumpTo"
          @relink="relink"
          @allow="allow"
          @repair="mend($event.start)"
        />
        <FolderList v-else @open="openTool('markdown-studio', [$event])" />
      </div>
    </aside>
    <div class="centre">
      <div v-if="d.state.value.guessed" class="banner" role="alert">
        <AppIcon name="warning" :size="18" />
        <p class="grow">
          This file isn’t in UTF-8. It was read as Western text. Check letters with accents, then choose how it is saved.
        </p>
        <button type="button" class="btn" @click="d.agree(false)">Keep its encoding</button
        ><button type="button" class="btn primary" @click="d.agree(true)">Save as UTF-8</button>
      </div>
      <div v-if="d.outside.value" class="banner" role="alert">
        <AppIcon name="warning" :size="18" />
        <template v-if="d.outside.value === 'changed'"
          ><p class="grow">Another program changed this file while you had unsaved changes.</p>
          <button type="button" class="btn primary" @click="compare">Compare…</button></template
        ><template v-else-if="d.outside.value === 'renamed'"
          ><p class="grow">The file was renamed in its folder.</p>
          <button type="button" class="btn primary" @click="d.follows().catch(report)">Go on with the new name</button></template
        ><template v-else
          ><p class="grow">The file was moved or deleted. Your text is still here.</p>
          <button type="button" class="btn" @click="save(true)">Write it again</button
          ><button type="button" class="btn primary" @click="saveAs()">Save as…</button></template
        >
      </div>
      <div class="panes" :class="mode">
        <div
          v-show="shows.source"
          class="pane source-pane"
          @pointerdown.capture="leader = 'source'"
          @wheel.capture.passive="leader = 'source'"
          @keydown.capture="leader = 'source'"
        >
          <FindBar
            v-if="finding"
            ref="finder"
            :desk="d"
            :replacing="finding === 'replace'"
            :editable="!d.locked"
            @hits="
              (list, n) => {
                hits = list;
                hit = n;
              }
            "
            @go="found"
            @all="everyHit"
            @close="closeFind"
          />
          <SourceEditor
            ref="editor"
            :desk="d"
            :size="look.size"
            :leading="look.leading"
            :typewriter="look.typewriter"
            :focusing="look.focus"
            :hits="hits"
            :hit="hit"
            :troubles="troubles"
            @scrolled="
              adding = null;
              sourceMoved();
            "
            @slash="offer(true)"
            @key="keyed"
            @pasted="pasteIn"
          />
        </div>
        <div
          v-show="shows.live"
          class="pane live-pane"
          @pointerdown.capture="leader = 'live'"
          @wheel.capture.passive="leader = 'live'"
          @keydown.capture="leader = 'live'"
        >
          <LivePreview
            ref="preview"
            :desk="d"
            :size="look.size"
            :leading="look.leading"
            :label="mode === 'read' ? d.name.value : 'Preview'"
            @scrolled="liveMoved"
            @go="picked"
            @link="follow"
            @allow="allow"
            @relink="relink"
            @fault="(at) => fix(d.ahead(at))"
            @data="dataFile"
          />
        </div>
        <PrintPreview
          v-if="mode === 'print'"
          :desk="d"
          :visible="visible"
          @fix="(line) => fix(l.start(line - 1))"
          @other="publishing = true"
        />
      </div>
    </div>
    <div v-if="!quiet" class="status num">
      <button type="button" aria-label="Back" :title="hint('md-back')" :disabled="!back.length" @click="travel(-1)">
        <AppIcon name="left" :size="14" /></button
      ><button type="button" aria-label="Forward" :title="hint('md-forward')" :disabled="!on.length" @click="travel(1)">
        <AppIcon name="chevron" :size="14" />
      </button>
      <span v-if="shows.source">Line {{ spot.line }}, column {{ spot.column }}</span
      ><span v-if="spot.chosen && shows.source">{{ plural(spot.chosen, 'letter') }} selected</span><span class="grow" /><span>{{
        plural(d.state.value.words, 'word')
      }}</span
      ><span class="wide-only">{{ plural(d.state.value.letters, 'letter') }}</span
      ><span class="wide-only">{{ minutes === 1 ? 'One minute' : `${minutes} minutes` }} to read</span
      ><span class="wide-only">{{ encoding }}, {{ ends }}</span
      ><span role="status">{{ d.saving.value ? 'Saving…' : d.saved.value ? 'Saved' : 'Unsaved changes' }}</span>
    </div>
    <PublishDialog
      v-if="publishing || picturing"
      :desk="d"
      :part="picturing"
      @close="
        publishing = false;
        picturing = undefined;
      "
      @fix="
        (line) => {
          publishing = false;
          picturing = undefined;
          fix(l.start(line - 1));
        }
      "
    />
    <BlockMenu
      v-if="adding"
      ref="blocks"
      :acts="acts.filter((a) => a.group === 'Blocks' || a.id === 'toc' || (typedWords && a.group === 'Drawings'))"
      :query="typedWords"
      :x="adding.x"
      :y="adding.y"
      :below="adding.below"
      @pick="pick"
    />
    <LinkDialog
      v-if="linking"
      :desk="d"
      :now="linking.now"
      :known="linking.known"
      @close="linking = null"
      @put="linked"
      @remove="linked(null)"
    />
    <DrawingDialog v-if="choosing" :desk="d" @close="choosing = false" @put="putDrawing" />
    <PasteTable
      v-if="pasted !== null"
      :text="pasted"
      @close="pasted = null"
      @table="putTable"
      @words="
        insert(pasted!);
        pasted = null;
      "
    />
    <RepairTable v-if="broken" :lines="l" :from="broken[0]" :to="broken[1]" @close="broken = null" @mend="mended" />
    <QuickSwitch v-if="switching" :id="id" :headings="d.headings.value" @close="switching = false" @go="jump" />
    <ModalDialog v-if="asHtml" title="Turn this table into HTML?" @close="asHtml = null">
      <p class="muted">
        HTML can join cells and hold lists or several paragraphs in one. It is harder to read in the source, and the table
        commands no longer work on it. Undo brings the Markdown table back.
      </p>
      <div class="actions">
        <button type="button" class="btn" @click="asHtml = null">Cancel</button
        ><button type="button" class="btn primary" autofocus @click="toHtml">Turn into HTML</button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="shots[0]" title="Put this picture beside the document?" @close="shots = shots.slice(1)">
      <form class="stack" @submit.prevent="keepShot">
        <p class="muted">
          A copy is saved in the folder <strong>assets</strong> beside the document and shown where the cursor is.
          <template v-if="d.folder.value === null">The document has no file yet, so you’ll be asked to save it first.</template>
        </p>
        <label class="field"
          ><span class="label">Name</span><input v-model="shotName" class="input" autofocus maxlength="120"
        /></label>
        <div class="actions">
          <button type="button" class="btn" @click="shots = shots.slice(1)">Cancel</button
          ><button type="submit" class="btn primary">Save and insert</button>
        </div>
      </form>
    </ModalDialog>
    <ModalDialog v-if="reverting" title="Go back to the saved file?" @close="reverting = false">
      <p class="muted">Everything you changed since it was saved is lost.</p>
      <div class="actions">
        <button
          type="button"
          class="btn danger"
          @click="
            reverting = false;
            d.reload().catch(report);
          "
        >
          Go back</button
        ><button type="button" class="btn primary" autofocus @click="reverting = false">Keep my changes</button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="moving" title="Change the addresses for the new folder?" @close="moving.done(null)">
      <p class="muted">
        From the new folder, these pictures and links would no longer be found. The files themselves stay where they are.
      </p>
      <ul class="ways scroll">
        <li v-for="[a, b] in moving.list" :key="a">
          <code>{{ a }}</code><AppIcon name="arrow" :size="15" /><code>{{ b }}</code>
        </li>
      </ul>
      <div class="actions">
        <button type="button" class="btn" @click="moving.done(false)">Leave them</button
        ><button type="button" class="btn primary" autofocus @click="moving.done(true)">Change them</button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="compared" title="Your text and the changed file" class="large" @close="compared = null">
      <p class="muted">
        {{
          compared.made.merge
            ? 'Both sides changed other places, so both can be kept.'
            : 'Both sides changed the same place, so one of them has to be chosen, or you save yours under another name.'
        }}
      </p>
      <DiffList :hunks="compared.list" before="Your text" after="The file now" />
      <div class="actions">
        <button
          type="button"
          class="btn"
          @click="
            compared = null;
            saveAs(true);
          "
        >
          Save mine as a copy…</button
        ><button type="button" class="btn" @click="settle('theirs')">Take the file</button
        ><button type="button" class="btn" @click="settle('mine')">Keep mine</button
        ><button v-if="compared.made.merge" type="button" class="btn primary" autofocus @click="settle('merge')">
          Keep both
        </button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="web !== null" title="A link to the internet" @close="web = null">
      <p class="muted">QuireHut opens no web pages from documents. Copy the address to open it in your browser.</p>
      <input class="input" readonly :value="web" aria-label="Address" @focus="($event.target as HTMLInputElement).select()" />
      <div class="actions">
        <button
          type="button"
          class="btn primary"
          @click="
            copyText(web!).then((ok) => ok && notify('Address copied'));
            web = null;
          "
        >
          Copy the address
        </button>
      </div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.work {
  height: 100%;
  display: grid;
  grid-template: auto minmax(0, 1fr) 30px / minmax(0, 1fr);
  background: var(--panel);
}
.work.side {
  grid-template-columns: 216px minmax(0, 1fr);
}
.work.quiet {
  position: fixed;
  inset: 0;
  z-index: 40;
  grid-template: minmax(0, 1fr) / minmax(0, 1fr);
}
.strip {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  /* Large letters need a second row; no tool may lie outside of the window. */
  flex-wrap: wrap;
  gap: 2px;
  min-height: 48px;
  padding: 4px 12px 4px 8px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
  position: relative;
  z-index: 6;
}
.views {
  width: 164px;
  margin: 0 6px;
}
.views :deep(button) {
  padding: 0;
}
.heads {
  width: 118px;
  margin: 0 6px;
}
.icon-btn[aria-pressed='true'],
.icon-btn[aria-expanded='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.pop {
  position: relative;
}
.save {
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
  width: 200px;
  padding: 5px;
  border-radius: 12px;
  background: var(--raised);
  box-shadow: var(--shadow-3);
  border: 1px solid var(--line);
}
.menu.look {
  width: 290px;
  padding: 14px;
}
.menu.tables {
  left: 0;
  right: auto;
  width: 250px;
  max-height: min(460px, 70vh);
}
.menu.tables svg {
  flex: none;
  color: var(--action);
}
.source-pane {
  display: flex;
  flex-direction: column;
}
.menu [role='menuitem'] {
  text-align: left;
  min-height: 34px;
  padding: 0 10px;
  border-radius: 8px;
}
.menu [role='menuitem']:hover {
  background: var(--sunken);
}
.panel {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-height: 0;
  padding: 8px;
  background: var(--panel);
  border-right: 1px solid var(--line);
}
.panel .seg button {
  padding: 0 4px;
  font-size: 13px;
}
.inside {
  flex: 1;
  min-height: 0;
  margin: -3px;
  padding: 3px;
}
.centre {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}
.panes {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template: minmax(0, 1fr) / minmax(0, 1fr);
}
.panes.split {
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
}
.pane {
  min-width: 0;
  min-height: 0;
}
.split .live-pane {
  border-left: 1px solid var(--line);
}
.banner {
  display: flex;
  align-items: center;
  gap: 10px;
  flex: none;
  padding: 7px 12px;
  background: var(--warn-tint);
  border-bottom: 1px solid var(--line);
}
.banner svg {
  flex: none;
  color: var(--warn);
}
.status {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 0 14px 0 8px;
  background: var(--panel);
  border-top: 1px solid var(--line);
  font-size: 12.5px;
  color: var(--muted);
  white-space: nowrap;
  overflow: hidden;
}
.status button {
  display: grid;
  place-items: center;
  height: 22px;
  min-width: 22px;
  border-radius: 6px;
}
.status button + button {
  margin-left: -10px;
}
.status button:hover:not(:disabled) {
  background: var(--sunken);
}
.status button:disabled {
  opacity: 0.4;
}
.actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 8px;
}
.ways {
  max-height: 40vh;
  display: grid;
  gap: 6px;
}
.ways li {
  display: grid;
  grid-template-columns: 1fr auto 1fr;
  gap: 8px;
  align-items: center;
  overflow-wrap: anywhere;
}
.large :deep(.dialog) {
  width: min(900px, 100%);
}
@media (max-width: 1180px) {
  .wide-only {
    display: none;
  }
}
@media (max-width: 1000px) {
  .strip {
    gap: 0;
  }
  .strip .icon-btn {
    width: 30px;
  }
  .views {
    width: 136px;
    margin: 0 2px;
  }
  .heads {
    width: 84px;
    margin: 0 2px;
  }
}
</style>
