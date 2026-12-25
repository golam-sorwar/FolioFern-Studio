<script setup lang="ts">
import { onActivated, onDeactivated, computed, ref, watch, onBeforeUnmount, nextTick } from 'vue';
import AppIcon from '../AppIcon.vue';
import StudioEditor from './StudioEditor.vue';
import StudioOptions from './StudioOptions.vue';
import Explorer from './Explorer.vue';
import Grid from './Grid.vue';
import { modes, type Mode } from '@/lib/studio/engine';
import { session } from '@/lib/studio/session';
import { defaults, repair, checkSize, path, type Branch } from '@/lib/studio/document';
import { languages } from '@/lib/studio/models';
import { call, asError } from '@/lib/bridge';
import { bytes, explain, plural } from '@/lib/format';
import type { IconName } from '@/lib/icons';
import { copyText } from '@/lib/clipboard';
import { invokeDevTool } from '@/lib/devtools';
import { dropped } from '@/lib/store';
import { label as keyName, useVisible } from '@/lib/shortcuts';
import type { OpenedFile } from '@/bindings/OpenedFile';
const props = defineProps<{ initial: string }>();
const { source, secondary, mode, options: o, result: r, busy, live, stale, run, cancel } = session(props.initial === 'codegen');
if (props.initial === 'compare') mode.value = 'Compare';
const editor = ref<InstanceType<typeof StudioEditor>>(),
  output = ref<InstanceType<typeof StudioEditor>>(),
  grid = ref<InstanceType<typeof Grid>>();
const status = ref(''),
  note = ref(0),
  settings = ref(false),
  wrap = ref(false),
  size = ref(13),
  sync = ref(false),
  split = ref(48),
  panes = ref<HTMLElement>();
const saving = ref(false),
  line = ref(1),
  column = ref(1),
  find = ref(''),
  replacement = ref(''),
  go = ref(1),
  search = ref(false),
  findBox = ref<HTMLInputElement>();
const review = ref<ReturnType<typeof repair>>(),
  diff = ref(0),
  side = ref(false),
  compact = ref(true),
  file = ref<OpenedFile>(),
  formatName = ref('yaml'),
  reverse = ref(false);
const history = ref<{ text: string; other: string; file?: OpenedFile; reverse: boolean; format: string }[]>([]);
const examples =
  '[\n  {"id": 101, "name": "Atlas", "paid": true, "items": [{"qty": 2}]},\n  {"id": 102, "name": "Luna", "paid": false, "items": []}\n]';
const icon: Record<Mode, IconName> = {
  Format: 'align-left',
  Tree: 'tree',
  Compare: 'compare',
  Convert: 'convert',
  'Generate Code': 'code',
  Graph: 'nodes',
  Table: 'table',
};
const extensions = ['ts', 'dart', 'php', 'sql', 'json', 'py', 'go', 'rs', 'cs', 'java', 'kt', 'swift'];
const ext = computed(() =>
  mode.value === 'Generate Code'
    ? extensions[languages.indexOf(o.value.target)]
    : mode.value === 'Convert'
      ? o.value.to
      : mode.value === 'Table'
        ? 'csv'
        : mode.value === 'Compare' && !(o.value.patch && o.value.compare === 'Semantic' && !o.value.matchKey)
          ? 'diff'
          : 'json',
);
const dirty = computed(() => !!(source.value || secondary.value || o.value.schema));
const emit = defineEmits<{ dirty: [value: boolean] }>();
watch(dirty, (value) => emit('dirty', value));
const visible = useVisible();
const attached = ref(true);
onActivated(() => {
  attached.value = true;
});
onDeactivated(() => {
  attached.value = false;
});
const pref = 'quirehut.json.appearance';
try {
  const saved = JSON.parse(localStorage.getItem(pref) || '{}');
  if ([11, 12, 13, 14, 15, 16, 18, 20].includes(saved.size)) size.value = saved.size;
  wrap.value = saved.wrap === true;
  if (Number.isInteger(saved.indent) && saved.indent >= 0 && saved.indent <= 8) o.value.indent = saved.indent;
} catch {
  /* Use defaults when preferences are unavailable. */
}
watch([size, wrap, () => o.value.indent], () => {
  try {
    localStorage.setItem(pref, JSON.stringify({ size: size.value, wrap: wrap.value, indent: o.value.indent }));
  } catch {
    /* Session only. */
  }
});
function route(id: string) {
  mode.value = id === 'codegen' ? 'Generate Code' : id === 'compare' ? 'Compare' : 'Format';
}
defineExpose({ dirty, route });
watch([reverse, formatName], () => {
  o.value.from = reverse.value ? formatName.value : 'json';
  o.value.to = reverse.value ? 'json' : formatName.value;
});
watch([mode, source, secondary], () => {
  review.value = undefined;
  status.value = '';
  diff.value = 0;
  note.value = 0;
});
watch(source, () => {
  o.value.scope = -1;
});
watch(mode, () => {
  settings.value = false;
  if (!['Generate Code', 'Compare'].includes(mode.value)) o.value.scope = -1;
});
watch(r, () => {
  diff.value = 0;
  note.value = 0;
});
function update(text: string) {
  try {
    checkSize(text);
  } catch (e) {
    status.value = String(e);
    return;
  }
  history.value.unshift({
    text: source.value,
    other: secondary.value,
    file: file.value,
    reverse: reverse.value,
    format: formatName.value,
  });
  history.value.length = Math.min(5, history.value.length);
  source.value = text;
  void nextTick(() => editor.value?.reset());
  review.value = undefined;
}
function swap() {
  try {
    checkSize(secondary.value);
  } catch (e) {
    status.value = String(e);
    return;
  }
  const left = source.value;
  update(secondary.value);
  secondary.value = left;
}
function clear() {
  update('');
  secondary.value = '';
  file.value = undefined;
  find.value = '';
  replacement.value = '';
}
function undo() {
  const last = history.value.shift();
  if (last) {
    source.value = last.text;
    secondary.value = last.other;
    file.value = last.file;
    reverse.value = last.reverse;
    formatName.value = last.format;
  }
}
function useOutput() {
  try {
    checkSize(r.value.output);
  } catch (e) {
    status.value = String(e);
    return;
  }
  update(r.value.output);
  if (mode.value === 'Convert') reverse.value = !reverse.value;
}
function example() {
  update(examples);
  secondary.value = examples.replace('Atlas', 'Orion');
  file.value = undefined;
  reverse.value = false;
}
function fixes() {
  try {
    review.value = repair(source.value);
  } catch (e) {
    status.value = 'Could not repair safely. ' + String(e);
  }
}
async function paste() {
  const before = source.value;
  try {
    const text = await navigator.clipboard.readText();
    if (before === source.value && text) update(text);
    else status.value = 'Input unchanged.';
  } catch {
    status.value = 'Paste into the input with your keyboard.';
    editor.value?.reveal(0);
  }
}
function scope(id: number, m: Mode) {
  o.value.scope = id;
  mode.value = m;
}
async function load(files: OpenedFile[]) {
  const f = files[0];
  if (!f || files.length !== 1) {
    if (files.length) status.value = 'Choose one file at a time.';
    return;
  }
  const original = source.value;
  try {
    const data = await invokeDevTool<{ text: string }>('devtools.open', {}, [f.handle]);
    if (source.value !== original) {
      status.value = 'The input changed. Open the file again.';
      return;
    }
    update(data.text);
    file.value = f;
    const suffix = f.name.split('.').pop()?.toLowerCase();
    if (suffix && ['yaml', 'yml', 'xml', 'csv', 'toml', 'jsonl', 'ndjson'].includes(suffix)) {
      formatName.value = suffix === 'yml' ? 'yaml' : suffix === 'ndjson' ? 'jsonl' : suffix;
      reverse.value = true;
      mode.value = 'Convert';
    } else reverse.value = false;
  } catch (e) {
    status.value = explain(asError(e)).title;
  }
}
async function open() {
  try {
    await load(await call('pickFiles', { many: false, kinds: ['file'] }));
  } catch (e) {
    status.value = explain(asError(e)).title;
  }
}
function release() {
  if (dropped.value === load) dropped.value = null;
}
watch(
  [visible, attached],
  ([on, active]) => {
    if (on && active) dropped.value = load;
    else release();
  },
  { immediate: true },
);
onBeforeUnmount(release);
async function copy(text: string) {
  try {
    status.value = (await copyText(text)) ? 'Copied to clipboard.' : 'Could not copy.';
  } catch {
    status.value = 'Could not copy.';
  }
}
const content = () => grid.value?.exportCsv() ?? r.value.output;
async function save() {
  if (saving.value || !r.value.output) return;
  saving.value = true;
  try {
    const text = content(),
      handle = file.value?.handle;
    const name =
      (file.value?.name.replace(/\.[^.]+$/, '') || 'Untitled') +
      '-' +
      mode.value.toLowerCase().replace(' ', '-') +
      '.' +
      ext.value;
    const dest = await call('pickSave', { name });
    if (!dest) {
      status.value = 'Save cancelled.';
      return;
    }
    await invokeDevTool('devtools.save', { tool: 'structured', content: text }, handle ? [handle] : [], dest.grant);
    status.value = 'Saved output locally.';
  } catch (e) {
    status.value = explain(asError(e)).title;
  } finally {
    saving.value = false;
  }
}
function errorOffset(n: number, col: number, text: string) {
  return (
    text
      .split(/\r\n?|\n/)
      .slice(0, n - 1)
      .reduce((sum, s) => sum + s.length + 1, 0) +
    col -
    1
  );
}
const other = ref<InstanceType<typeof StudioEditor>>();
function locate(n: number, col = 1, right = false) {
  void (right ? other : editor).value?.reveal(errorOffset(n, col, (right ? secondary : source).value));
}
function diagnostic() {
  const m = r.value.error.match(/Line (\d+), column (\d+)/);
  if (m) locate(+m[1]!, +m[2]!, r.value.error.startsWith('Right'));
}
function showFind() {
  search.value = true;
  nextTick(() => findBox.value?.focus());
}
function keys(e: KeyboardEvent) {
  if (e.isComposing) return;
  if (e.key === 'Escape') {
    if (review.value || search.value || settings.value) {
      e.stopPropagation();
      if (review.value) review.value = undefined;
      else if (search.value) search.value = false;
      else settings.value = false;
    }
    return;
  }
  if (!(e.ctrlKey || e.metaKey)) return;
  switch (e.key.toLowerCase()) {
    case 's':
      void save();
      break;
    case 'enter':
      run(true);
      break;
    case 'g':
      search.value = true;
      nextTick(() => document.getElementById('studio-line')?.focus());
      break;
    case 'f':
      if (e.shiftKey) {
        mode.value = 'Format';
        o.value.layout = 'Beautify';
        nextTick(() => run(true));
      } else showFind();
      break;
    default:
      return;
  }
  e.preventDefault();
}
function resize(e: PointerEvent) {
  const bounds = panes.value!.getBoundingClientRect();
  split.value = Math.max(26, Math.min(74, ((e.clientX - bounds.left) / bounds.width) * 100));
}
const counts = computed(() => {
  const counts = { added: 0, removed: 0, changed: 0 };
  for (const d of r.value.diffs) counts[d.kind]++;
  return counts;
});
const current = computed(() => r.value.diffs[diff.value]);
const scopeRow = computed(() => r.value.rows[o.value.scope]);
// Colouring each line is for reading. A very long comparison stays plain text, which draws much faster.
const changes = computed(() =>
  r.value.output.length > 48000
    ? undefined
    : r.value.output
        .split('\n')
        .map((text) => ({ text, cls: text[0] === '+' ? 'more' : text[0] === '-' || text[0] === '−' ? 'less' : '' })),
);
const editorId = computed(() => (mode.value === 'Generate Code' ? 'u02-input' : 'u01-input'));
const isFormat = computed(() => mode.value === 'Format');
const isCompare = computed(() => mode.value === 'Compare');
function replaceAll() {
  if (!find.value) return;
  const parts = source.value.split(find.value);
  if (parts.length < 2) {
    status.value = 'No matches.';
    return;
  }
  if (parts.length * replacement.value.length > 2097152) {
    status.value = 'Replacement is too large.';
    return;
  }
  update(parts.join(replacement.value));
}
</script>
<template>
  <section class="studio" :style="{ '--size': size + 'px' }" aria-label="JSON Studio" @keydown="keys">
    <div class="bar head fit-560">
      <span class="emblem"><AppIcon name="braces" :size="20" /></span>
      <div class="name">
        <h2 id="devtool-title">JSON Studio</h2>
        <p>Format, explore, compare and convert</p>
      </div>
      <button aria-label="Open" title="Open" @click="open">
        <AppIcon name="open" :size="15" /><span class="bar-word">Open</span>
      </button>
      <button aria-label="Load example" title="Load example" data-testid="load-example-btn" @click="example">
        <AppIcon name="doc" :size="15" /><span class="bar-word">Load example</span>
      </button>
      <button aria-label="Clear" title="Clear" :disabled="!source && !secondary" @click="clear">
        <AppIcon name="trash" :size="15" /><span class="bar-word">Clear</span>
      </button>
      <button v-if="history.length" aria-label="Undo" title="Undo" @click="undo">
        <AppIcon name="undo" :size="15" /><span class="bar-word">Undo</span>
      </button>
      <slot name="size" />
    </div>
    <div class="deck">
      <nav class="bar modes" aria-label="JSON modes">
        <button v-for="m in modes" :key="m" :aria-pressed="m === mode" :aria-label="m" :title="m" @click="mode = m">
          <AppIcon :name="icon[m]" :size="16" /><span class="word">{{ m }}</span>
        </button>
      </nav>
      <div class="bar actions">
        <template v-if="isFormat">
          <div class="seg">
            <button
              v-for="style in ['Beautify', 'Compact', 'Minify']"
              :key="style"
              :aria-pressed="o.layout === style"
              @click="o.layout = style"
            >
              {{ style }}
            </button>
          </div>
          <select v-model.number="o.indent" v-if="o.layout === 'Beautify'" aria-label="Indentation">
            <option :value="0">Tab</option>
            <option v-for="n in 8" :key="n" :value="n">{{ n }} spaces</option>
          </select>
        </template>
        <template v-if="mode === 'Generate Code'">
          <div class="seg">
            <button v-for="lang in languages.slice(0, 4)" :key="lang" :aria-pressed="o.target === lang" @click="o.target = lang">
              {{ lang }}
            </button>
          </div>
          <select v-model="o.target" aria-label="All languages">
            <option v-for="lang in languages" :key="lang">{{ lang }}</option>
          </select>
          <input
            v-if="o.target !== 'JSON Schema'"
            id="u02-name"
            v-model="o.name"
            maxlength="160"
            aria-label="Type or table name"
            placeholder="Type or table name"
          />
        </template>
        <template v-if="isCompare">
          <select v-model="o.compare" aria-label="Comparison">
            <option>Semantic</option>
            <option>As written</option>
          </select>
          <button @click="side = !side">
            <AppIcon :name="side ? 'align-left' : 'compare'" :size="15" />{{ side ? 'Unified' : 'Side by side' }}
          </button>
          <button :disabled="!!scopeRow" @click="swap"><AppIcon name="convert" :size="15" />Swap</button>
          <label><input class="switch" type="checkbox" v-model="compact" /> Changes only</label>
        </template>
        <button v-if="scopeRow" class="active-scope" @click="o.scope = -1" title="Use whole document">
          {{ path(r.rows, scopeRow) || '$' }} ×
        </button>
        <template v-if="mode === 'Convert'">
          <button @click="reverse = !reverse" title="Reverse conversion">
            <AppIcon name="convert" :size="15" />{{ reverse ? 'To JSON ←' : 'JSON →' }}
          </button>
          <select v-model="formatName" aria-label="Other format">
            <option v-for="f in ['yaml', 'toml', 'xml', 'csv', 'jsonl']" :key="f" :value="f">
              {{ f === 'jsonl' ? 'JSON Lines' : f.toUpperCase() }}
            </option>
          </select>
        </template>
        <span v-if="mode === 'Graph' || mode === 'Tree'" class="hint"
          >{{ plural(r.rows.length, 'value') }} · Select a node to reveal it in the source</span
        >
        <span v-if="mode === 'Table'" class="hint">Copy or save the visible columns and filtered rows as CSV.</span>
        <span class="grow" />
        <button
          v-if="busy"
          @click="
            cancel();
            stale = true;
          "
        >
          Cancel
        </button>
        <button v-else-if="stale || !live" class="accent" @click="run(true)">Process</button>
        <label v-else-if="isFormat"><input v-model="live" class="switch" type="checkbox" /> Live</label>
        <button :aria-pressed="settings" @click="settings = !settings"><AppIcon name="sliders" :size="15" />Options</button>
      </div>
      <div v-if="settings" class="bar options">
        <StudioOptions v-model="o" :mode="mode">
          <label
            >Font
            <select v-model.number="size">
              <option v-for="n in [11, 12, 13, 14, 15, 16, 18, 20]" :key="n">{{ n }}</option>
            </select></label
          >
          <label><input type="checkbox" v-model="wrap" /> Wrap</label>
          <label><input type="checkbox" v-model="sync" /> Sync scroll</label>
          <label><input type="checkbox" v-model="live" /> Live preview</label>
        </StudioOptions>
        <span class="grow" />
        <button
          @click="
            o = { ...defaults, schema: o.schema };
            reverse = false;
            formatName = 'yaml';
            size = 13;
            wrap = false;
            sync = false;
            live = true;
          "
        >
          Restore defaults
        </button>
        <button class="accent" @click="settings = false">Done</button>
      </div>
      <div v-if="search" class="bar finder">
        <input ref="findBox" v-model="find" aria-label="Find text" placeholder="Find" @keydown.enter="editor?.find(find)" />
        <button @click="editor?.find(find) || (status = 'No matches.')">Find next</button>
        <input v-model="replacement" aria-label="Replace with" placeholder="Replace with" />
        <button @click="replaceAll">Replace all</button>
        <input
          id="studio-line"
          type="number"
          v-model.number="go"
          min="1"
          aria-label="Line number"
          @keydown.enter="locate(go)"
        /><button @click="locate(go)">Go to line</button>
        <span class="grow" />
        <button @click="search = false">Close</button>
      </div>
    </div>
    <div v-if="review" class="bar warning">
      <AppIcon name="repair" :size="16" />{{ review.changes.join(' · ') }}<span class="grow" /><button
        class="fix"
        @click="update(review!.output)"
      >
        Apply fixes</button
      ><button @click="review = undefined">Cancel</button>
    </div>
    <div v-if="r.error" class="bar danger">
      <AppIcon name="warning" :size="16" />
      <button role="alert" title="Show it in the text" @click="diagnostic">{{ r.error }}</button>
      <span class="grow" />
      <button v-if="isFormat && !r.valid" class="fix" @click="fixes">Review fixes</button>
    </div>
    <div v-if="r.issues.length" class="bar warning">
      <AppIcon name="info" :size="16" />
      <button
        v-if="r.issues.length > 1"
        @click="note = (note + r.issues.length - 1) % r.issues.length"
        aria-label="Previous issue"
      >
        ‹
      </button>
      <button :disabled="r.locations[note] === undefined" @click="editor?.revealSource(r.locations[note]!)">
        {{ r.issues[note] }}
      </button>
      <button v-if="r.issues.length > 1" @click="note = (note + 1) % r.issues.length" aria-label="Next issue">
        {{ note + 1 }} / {{ r.issues.length }} ›
      </button>
    </div>
    <div ref="panes" class="panes" :style="{ '--split': split + '%' }">
      <div class="pane">
        <div class="bar title">
          <AppIcon :name="file ? 'doc' : 'edit-text'" :size="16" /><strong :title="file?.name">{{ file?.name || 'Input' }}</strong
          ><small v-if="source">{{ plural(r.lines, 'line') }}</small
          ><span class="grow" />
          <button v-if="!source" aria-label="Paste" title="Paste" @click="paste">
            <AppIcon name="paste" :size="15" /><span class="word">Paste</span></button
          ><button title="Find and replace" aria-label="Find and replace" @click="showFind">
            <AppIcon name="search" :size="15" />
          </button>
          <button
            v-if="editor?.fold || r.rows[0]?.count"
            :aria-label="editor?.fold ? 'Unfold' : 'Fold'"
            title="Fold at cursor for reading"
            @click="editor?.foldHere()"
          >
            <AppIcon name="layers" :size="15" /><span class="word">{{ editor?.fold ? 'Unfold' : 'Fold' }}</span>
          </button>
          <button :disabled="!source" aria-label="Copy input" title="Copy input" @click="copy(source)">
            <AppIcon name="copy" :size="15" /><span class="word">Copy input</span>
          </button>
        </div>
        <StudioEditor
          ref="editor"
          :id="editorId"
          :label="
            mode === 'Generate Code'
              ? 'Sample JSON object or array'
              : o.from !== 'json' && mode === 'Convert'
                ? 'Source text'
                : 'Input JSON'
          "
          :wrap="wrap"
          :rows="r.rows"
          :text="source"
          :error="r.error.startsWith('Right') ? '' : r.error"
          @change="source = $event"
          @cursor="
            (l, c) => {
              line = l;
              column = c;
            }
          "
          @scroll="sync && output?.move($event)"
        />
        <template v-if="isCompare && !side"
          ><div class="bar title"><AppIcon name="compare" :size="16" /><strong>Compare against</strong></div>
          <StudioEditor
            ref="other"
            id="u01-secondary"
            label="Compare against JSON"
            :error="r.error.startsWith('Right') ? r.error : ''"
            :wrap="wrap"
            :text="secondary"
            @change="secondary = $event"
        /></template>
      </div>
      <div
        class="divider"
        role="separator"
        aria-label="Resize input"
        aria-orientation="vertical"
        :aria-valuenow="Math.round(split)"
        tabindex="0"
        @pointerdown="($event.currentTarget as HTMLElement).setPointerCapture($event.pointerId)"
        @pointermove="($event.currentTarget as HTMLElement).hasPointerCapture($event.pointerId) && resize($event)"
        @keydown.left.prevent="split = Math.max(26, split - 3)"
        @keydown.right.prevent="split = Math.min(74, split + 3)"
      />
      <div class="pane">
        <div class="bar title">
          <AppIcon :name="icon[mode]" :size="16" />
          <strong>{{
            review
              ? 'Proposed JSON'
              : mode === 'Generate Code'
                ? o.target
                : mode === 'Format'
                  ? 'Result'
                  : mode === 'Convert'
                    ? o.to.toUpperCase()
                    : mode
          }}</strong>
          <span class="grow" />
          <button
            v-if="r.output && ['Format', 'Convert'].includes(mode)"
            aria-label="Use as input"
            title="Use as input"
            @click="useOutput"
          >
            <AppIcon name="undo" :size="15" /><span class="word">Use as input</span>
          </button>
          <button class="accent" data-testid="copy-output-btn" :disabled="!r.output" @click="copy(content())">
            <AppIcon name="copy" :size="15" />Copy
          </button>
          <button data-testid="save-output-btn" aria-label="Save…" title="Save…" :disabled="!r.output || saving" @click="save">
            <AppIcon name="save" :size="15" /><span class="word">Save…</span>
          </button>
        </div>
        <Explorer
          v-if="mode === 'Tree' || mode === 'Graph'"
          :graph="mode === 'Graph'"
          :rows="r.rows"
          :source="source"
          @reveal="(row: Branch) => editor?.revealSource(row.start, row.end)"
          @scope="scope"
          @edit="update"
          @copy="copy"
        />
        <Grid v-else-if="mode === 'Table' && r.data" ref="grid" :data="r.data" :options="o" />
        <template v-else-if="isCompare">
          <div class="bar hint">
            {{ o.compare === 'Semantic' ? 'Object key order is ignored. 1 and 1.0 are equal.' : 'Spelling and key order count.' }}
          </div>
          <StudioEditor
            v-if="side"
            ref="other"
            id="u01-secondary"
            label="Compare against JSON"
            :error="r.error.startsWith('Right') ? r.error : ''"
            :wrap="wrap"
            :text="secondary"
            @change="secondary = $event"
          />
          <div v-if="current" class="bar">
            <span v-if="counts.added" class="chip more">+{{ counts.added }} added</span
            ><span v-if="counts.removed" class="chip less">−{{ counts.removed }} removed</span
            ><span v-if="counts.changed" class="chip">{{ counts.changed }} changed</span><span class="grow" />
            <button aria-label="Previous difference" @click="diff = (diff + r.diffs.length - 1) % r.diffs.length">‹</button
            >{{ diff + 1 }} / {{ r.diffs.length }} {{ current.kind }}
            <button aria-label="Next difference" @click="diff = (diff + 1) % r.diffs.length">›</button>
            <button @click="copy(current.path)">Copy path</button>
          </div>
          <div v-if="current" class="change selectable">
            <b>{{ current.path || '(root)' }}</b>
            <div :class="{ parallel: side }">
              <span v-if="current.left !== undefined" class="danger">− {{ current.left }}</span
              ><span v-if="current.right !== undefined" class="plus">+ {{ current.right }}</span>
            </div>
          </div>
          <div v-if="!compact" class="change selectable parallel">
            <span>{{ source }}</span><span>{{ secondary }}</span>
          </div>
          <pre
            class="change selectable"
            data-testid="preview-output"
          ><template v-if="r.output && changes"><span v-for="(line, n) in changes" :key="n" :class="line.cls">{{ line.text }}
</span></template><template v-else>{{ r.output || 'Enter both documents to compare.' }}</template></pre>
        </template>
        <StudioEditor
          v-else-if="r.output || review"
          ref="output"
          readonly
          id="studio-result"
          label="Result"
          :wrap="wrap"
          :text="review?.output ?? r.output"
          @scroll="sync && editor?.move($event)"
        />
        <div v-else class="blank">
          <span class="emblem" :class="{ wrong: r.error }"><AppIcon :name="r.error ? 'warning' : icon[mode]" :size="26" /></span>
          <b>{{ busy ? 'Processing…' : stale ? 'Preview paused' : r.error ? 'Check the input' : 'Ready for your data' }}</b>
          <template v-if="!source">
            <span>Drop a UTF-8 file or paste text. Nothing leaves this computer.</span>
            <span class="starts">
              <button class="accent" @click="open"><AppIcon name="open" :size="15" />Choose a file…</button>
              <button class="framed" @click="example"><AppIcon name="doc" :size="15" />Try an example</button>
            </span>
            <span class="keys" aria-hidden="true"
              ><kbd>{{ keyName('Mod+F') }}</kbd> Find <kbd>{{ keyName('Mod+S') }}</kbd> Save
              <kbd>{{ keyName('Mod+Shift+F') }}</kbd> Beautify</span
            >
          </template>
          <span v-else-if="r.error">The result appears again as soon as the text can be read.</span>
        </div>
      </div>
    </div>
    <footer class="bar status" role="status" data-testid="devtools-status">
      <span v-if="status">{{ status }}</span>
      <span v-else-if="busy">Processing…</span><span v-else-if="stale">Preview paused</span>
      <span v-else-if="r.valid && !r.error" class="valid">✓ Valid JSON</span
      ><span v-else-if="r.error" class="invalid">1 error</span><span v-else>UTF-8</span>
      <span v-if="r.issues.length">{{ plural(r.issues.length, 'note') }}</span>
      <template v-if="source"
        ><span>{{ bytes(r.size) }}</span
        ><span>{{ plural(r.characters, 'character') }}</span
        ><span>{{ plural(r.lines, 'line') }}</span>
        <span v-if="r.valid"
          >{{ plural(r.objects, 'object') }} · {{ plural(r.arrays, 'array') }} · depth {{ r.depth }}</span
        ></template
      >
      <span class="grow" /><span>Ln {{ line }} · Col {{ column }}</span>
    </footer>
  </section>
</template>
<style scoped src="./studio.css"></style>
