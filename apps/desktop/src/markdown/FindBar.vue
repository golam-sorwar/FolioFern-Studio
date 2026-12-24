<script setup lang="ts">
/** Find and replace, with patterns, and with a look at every replacement before all are made. */
import { computed, nextTick, onMounted, onUnmounted, ref, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type { Desk } from '@/lib/markdown/desk';
import { hunks, type Hunk } from '@/lib/markdown/diff';
import { look, type Hit } from '@/lib/markdown/find';
import { change, moved } from '@/lib/markdown/text';
import DiffList from './DiffList.vue';
const props = defineProps<{ desk: Desk; replacing: boolean; editable: boolean }>();
const emit = defineEmits<{ close: []; hits: [Hit[], number]; go: [Hit]; all: [Hit[]] }>();
const d = props.desk;
const query = ref(''),
  instead = ref(''),
  matchCase = ref(false),
  word = ref(false),
  pattern = ref(false),
  within = ref(false),
  open = ref(props.replacing);
const hits = ref<Hit[]>([]),
  at = ref(-1),
  more = ref(false),
  wrong = ref(''),
  busy = ref(false);
const box = useTemplateRef<HTMLInputElement>('box');
let area: { start: number; end: number } | null = null,
  round = 0,
  timer = 0;
async function search(jump: boolean) {
  const mine = ++round;
  if (!query.value) {
    [hits.value, at.value, wrong.value, more.value] = [[], -1, '', false];
    return emit('hits', [], -1);
  }
  busy.value = true;
  const text = d.lines.all(),
    own = within.value && area;
  const r = await look({
    text,
    find: query.value,
    pattern: pattern.value,
    matchCase: matchCase.value,
    word: word.value,
    replace: instead.value,
    from: own ? own.start : 0,
    to: own ? own.end : text.length,
  });
  if (mine !== round) return;
  busy.value = false;
  if ('wrong' in r) {
    [hits.value, at.value, wrong.value] = [[], -1, r.wrong];
    return emit('hits', [], -1);
  }
  [hits.value, more.value, wrong.value] = [r.hits, r.more, ''];
  const from = d.selection.value.start;
  const next = r.hits.findIndex((h) => h.start >= from);
  at.value = r.hits.length ? (next < 0 ? 0 : next) : -1;
  emit('hits', r.hits, at.value);
  if (jump && hits.value[at.value]) emit('go', hits.value[at.value]!);
}
function soon(jump: boolean) {
  clearTimeout(timer);
  timer = window.setTimeout(() => void search(jump), 90);
}
watch([query, matchCase, word, pattern, within], () => soon(true));
watch(instead, () => soon(false));
watch(d.version, () => {
  // Hits move with the text until they are looked for again.
  soon(false);
});
function step(by: number) {
  const n = hits.value.length;
  if (!n) return;
  at.value = (at.value + by + n) % n;
  emit('hits', hits.value, at.value);
  emit('go', hits.value[at.value]!);
}
const line = (s: string) => {
  const own = d.state.value.lineEnd;
  return own === '\n' ? s : s.replace(/\r\n|\r|\n/g, own);
};
async function one() {
  const h = hits.value[at.value];
  if (!h) return;
  const text = line(h.now);
  d.edit(change([{ range: { start: h.start, end: h.end }, text }], h.start + text.length));
  clearTimeout(timer);
  await search(true);
}
/** Replacements to look at before they are made. */
const shown = ref<{ list: Hunk[]; edits: { range: { start: number; end: number }; text: string }[]; version: number } | null>(
    null,
  ),
  chosen = ref<boolean[]>([]);
async function every() {
  clearTimeout(timer);
  await search(false);
  const edits = hits.value.map((h) => ({ range: { start: h.start, end: h.end }, text: line(h.now) }));
  const list = hunks(d.lines, edits);
  chosen.value = list.map(() => true);
  shown.value = { list, edits, version: d.version.value };
}
const rest = computed(() => {
  const s = shown.value;
  return s ? s.edits.length - s.list.reduce((n, h) => n + h.edits.length, 0) : 0;
});
const used = computed(() => {
  const s = shown.value;
  if (!s) return [];
  const off = new Set(s.list.filter((_, i) => !chosen.value[i]).flatMap((h) => h.edits));
  return s.edits.filter((_, i) => !off.has(i));
});
function replaceAll() {
  const s = shown.value,
    edits = used.value;
  shown.value = null;
  if (s && s.version === d.version.value && edits.length) d.edit(change(edits, moved(d.selection.value.start, edits)));
}
function keep(e: KeyboardEvent) {
  if (e.key !== 'Enter' || e.isComposing) return;
  e.preventDefault();
  if (e.altKey) emit('all', hits.value);
  else step(e.shiftKey ? -1 : 1);
}
async function start(replace: boolean) {
  open.value ||= replace;
  const s = d.selection.value,
    text = d.lines.slice(s.start, Math.min(s.end, s.start + 300));
  area = s.end > s.start ? { ...s } : null;
  if (text && !/[\r\n]/.test(text) && !pattern.value) query.value = text;
  await nextTick();
  box.value?.focus();
  box.value?.select();
}
onMounted(() => void start(props.replacing));
onUnmounted(() => {
  round++;
  clearTimeout(timer);
  emit('hits', [], -1);
});
defineExpose({ start });
</script>
<template>
  <form class="finder" role="search" @submit.prevent @keydown.esc.stop.prevent="emit('close')">
    <div class="row">
      <button
        v-if="editable"
        type="button"
        class="icon-btn"
        :aria-expanded="open"
        :aria-label="open ? 'Hide replace' : 'Show replace'"
        @click="open = !open"
      >
        <AppIcon :name="open ? 'chevron-down' : 'chevron'" :size="15" /></button
      ><input
        ref="box"
        v-model="query"
        class="input"
        aria-label="Find"
        placeholder="Find"
        spellcheck="false"
        :aria-invalid="!!wrong"
        @keydown="keep"
      /><button
        type="button"
        class="chip"
        :aria-pressed="matchCase"
        title="Match case"
        aria-label="Match case"
        @click="matchCase = !matchCase"
      >
        Aa</button
      ><button type="button" class="chip" :aria-pressed="word" title="Whole words" aria-label="Whole words" @click="word = !word">
        Word</button
      ><button
        type="button"
        class="chip"
        :aria-pressed="pattern"
        title="Regular expression"
        aria-label="Regular expression"
        @click="pattern = !pattern"
      >
        .*</button
      ><button type="button" class="icon-btn" aria-label="Previous match" @click="step(-1)">
        <AppIcon name="up" :size="16" /></button
      ><button type="button" class="icon-btn" aria-label="Next match" @click="step(1)"><AppIcon name="down" :size="16" /></button
      ><button type="button" class="icon-btn" aria-label="Close search" title="Close search" @click="emit('close')">
        <AppIcon name="close" :size="16" />
      </button>
    </div>
    <div v-if="open && editable" class="row second">
      <input
        v-model="instead"
        class="input"
        aria-label="Replace with"
        :placeholder="pattern ? 'Replace with ($1, \\n)' : 'Replace with'"
        spellcheck="false"
        @keydown.enter.prevent="one"
      /><button type="button" class="btn" :disabled="at < 0" @click="one">Replace</button
      ><button type="button" class="btn" :disabled="!hits.length" @click="every">All…</button>
    </div>
    <div class="row second info">
      <span class="num" :class="wrong ? 'bad' : 'muted'" role="status">{{
        wrong
          ? wrong
          : !query
            ? ''
            : busy && !hits.length
              ? 'Searching…'
              : hits.length
                ? `${at + 1} of ${hits.length.toLocaleString()}${more ? ' or more' : ''}`
                : 'No matches'
      }}</span><span class="grow" /><button
        v-if="area"
        type="button"
        class="link"
        :aria-pressed="within"
        @click="within = !within"
      >
        {{ within ? 'In the whole document' : 'Only in the selection' }}</button
      ><button v-if="hits.length && editable" type="button" class="link" title="Alt+Enter" @click="emit('all', hits)">
        Select all
      </button>
    </div>
    <ModalDialog v-if="shown" title="Look at the replacements" class="large" @close="shown = null">
      <DiffList v-model:chosen="chosen" :hunks="shown.list" />
      <p v-if="rest" class="hint">{{ rest.toLocaleString() }} more places are replaced as well, but not listed here.</p>
      <p v-if="more" class="hint">Only the first {{ hits.length.toLocaleString() }} matches are taken at once.</p>
      <div class="actions">
        <button type="button" class="btn" @click="shown = null">Cancel</button
        ><button type="button" class="btn primary" autofocus :disabled="!used.length" @click="replaceAll">
          {{ used.length === 1 ? 'Replace one' : `Replace ${used.length.toLocaleString()}` }}
        </button>
      </div>
    </ModalDialog>
  </form>
</template>
<style scoped>
.finder {
  flex: none;
  display: grid;
  gap: 5px;
  padding: 7px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
}
.finder .row {
  gap: 4px;
}
.second {
  padding-left: 38px;
}
.info {
  min-height: 20px;
  font-size: 12.5px;
}
.info .row {
  gap: 12px;
}
.chip {
  flex: none;
  min-width: 32px;
  height: 28px;
  padding: 0 7px;
  border-radius: 7px;
  color: var(--muted);
  font-size: 12.5px;
  font-weight: 600;
}
.chip:hover {
  background: var(--sunken);
}
.chip[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
.large :deep(.dialog) {
  width: min(900px, 100%);
}
</style>
