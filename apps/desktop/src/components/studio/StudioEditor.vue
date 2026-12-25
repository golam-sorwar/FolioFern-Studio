<script setup lang="ts">
import { computed, ref, nextTick, watch } from 'vue';
import type { Branch } from '@/lib/studio/document';
const props = defineProps<{
  id: string;
  label: string;
  text: string;
  wrap: boolean;
  rows?: Branch[];
  error?: string;
  readonly?: boolean;
}>();
const emit = defineEmits<{ change: [text: string]; scroll: [ratio: number]; cursor: [line: number, column: number] }>();
const input = ref<HTMLTextAreaElement>(),
  paint = ref<HTMLElement>(),
  gutter = ref<HTMLElement>();
const cursor = ref(0),
  line = ref(1),
  fold = ref<Branch>();
const doc = computed(() => props.text.replace(/\r\n?/g, '\n'));
// Native text fields collapse CRLF pairs. Keep editing and copying on original source offsets.
const rows = computed(() => {
  if (!props.text.includes('\r\n')) return props.rows;
  const offsets: number[] = [];
  for (const m of props.text.matchAll(/\r\n/g)) offsets.push(m.index);
  function offset(index: number) {
    let lo = 0,
      hi = offsets.length;
    while (lo < hi) {
      const middle = Math.floor((lo + hi) / 2);
      if (offsets[middle]! < index) lo = middle + 1;
      else hi = middle;
    }
    return index - lo;
  }
  return props.rows?.map((r) => ({ ...r, start: offset(r.start), end: offset(r.end) }));
});
const display = computed(() =>
  fold.value ? doc.value.slice(0, fold.value.start) + '…' + doc.value.slice(fold.value.end) : doc.value,
);
const rich = computed(() => display.value.length < 48000 && !props.wrap);
const lines = computed(() =>
  rich.value
    ? display.value
        .split('\n')
        .map((_, i) => i + 1)
        .join('\n')
    : '',
);
const errorLine = computed(() => Number(props.error?.match(/Line (\d+)/)?.[1]));
const pair = computed(() =>
  rich.value
    ? rows.value?.find(
        (r) =>
          r.count &&
          (r.start === cursor.value || r.end === cursor.value || r.end - 1 === cursor.value || r.start + 1 === cursor.value),
      )
    : undefined,
);
const tokens = computed(() => {
  if (!rich.value) return [];
  const current = fold.value ? undefined : pair.value;
  return Array.from(
    display.value.matchAll(
      /"(?:[^"\\]|\\.)*"(?=\s*:)|"(?:[^"\\]|\\.)*"|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?|\b(?:true|false|null|export|class|type|interface|final|public|INSERT|CREATE|INTO|VALUES|TABLE|readonly|return|const)\b|\s+|[^]/g,
    ),
    (m) => {
      const t = m[0];
      const cls =
        current && (m.index === current.start || m.index === current.end - 1)
          ? 'matched'
          : t.startsWith('"')
            ? /^\s*:/.test(display.value.slice(m.index + t.length, m.index + t.length + 40))
              ? 'key'
              : 'string'
            : /^-?\d/.test(t)
              ? 'number'
              : /^\w\w/.test(t)
                ? 'literal'
                : '';
      return { t, cls };
    },
  );
});
function sync() {
  const el = input.value;
  if (!el) return;
  if (paint.value) {
    paint.value.scrollTop = el.scrollTop;
    paint.value.scrollLeft = el.scrollLeft;
  }
  if (gutter.value) gutter.value.scrollTop = el.scrollTop;
}
function scroll() {
  sync();
  const el = input.value!;
  emit('scroll', el.scrollTop / Math.max(1, el.scrollHeight - el.clientHeight));
}
function move(ratio: number) {
  const el = input.value;
  if (el && Math.abs(el.scrollTop - ratio * (el.scrollHeight - el.clientHeight)) > 1)
    el.scrollTop = ratio * (el.scrollHeight - el.clientHeight);
}
function position() {
  const el = input.value;
  if (!el) return;
  cursor.value = el.selectionStart;
  const before = display.value.slice(0, cursor.value);
  line.value = 1;
  for (let i = before.indexOf('\n'); i >= 0; i = before.indexOf('\n', i + 1)) line.value++;
  emit('cursor', line.value, cursor.value - before.lastIndexOf('\n'));
}
async function reveal(start: number, end = start) {
  fold.value = undefined;
  await nextTick();
  const el = input.value;
  if (!el) return;
  el.focus();
  el.setSelectionRange(start, end);
  position();
  el.scrollTop = (line.value - 3) * parseFloat(getComputedStyle(el).lineHeight);
  sync();
}
function revealSource(start: number, end = start) {
  const normalized = (at: number) => props.text.slice(0, at).replace(/\r\n/g, '\n').length;
  return reveal(normalized(start), normalized(end));
}
function find(needle: string) {
  if (!needle || !input.value) return false;
  const offset = doc.value.indexOf(needle, input.value.selectionEnd);
  const at = offset >= 0 ? offset : doc.value.indexOf(needle);
  if (at < 0) return false;
  void reveal(at, at + needle.length);
  return true;
}
function foldHere() {
  if (fold.value) {
    fold.value = undefined;
    return;
  }
  const row = rows.value?.findLast((r) => r.count > 0 && r.start <= cursor.value && r.end >= cursor.value);
  if (row) fold.value = row;
  else if (rows.value?.[0]?.count) fold.value = rows.value[0];
}
watch(doc, () => {
  fold.value = undefined;
  nextTick(() => {
    position();
    sync();
  });
});
function reset() {
  if (input.value) {
    input.value.setSelectionRange(0, 0);
    input.value.scrollLeft = 0;
    input.value.scrollTop = 0;
    position();
    sync();
  }
}
defineExpose({ move, revealSource, reveal, find, foldHere, fold, reset });
</script>
<template>
  <div class="editor" :class="{ rich }">
    <pre v-if="rich" ref="gutter" class="numbers" aria-hidden="true">{{ lines }}</pre>
    <div class="field">
      <pre
        v-if="rich"
        ref="paint"
        class="paint"
        :data-testid="readonly ? 'preview-output' : undefined"
        aria-hidden="true"
      ><span v-if="errorLine" class="errorline" :style="{top:'calc(10px + '+(errorLine-1)+' * 1.65em)'}"/><span v-else-if="!readonly" class="current" :style="{top:'calc(10px + '+(line-1)+' * 1.65em)'}"/><span v-for="(token,i) in tokens" :key="i" :class="token.cls">{{token.t}}</span></pre>
      <textarea
        :id="id"
        ref="input"
        class="selectable"
        :aria-label="label"
        :readonly="readonly || !!fold"
        :value="display"
        :wrap="wrap ? 'soft' : 'off'"
        :spellcheck="false"
        autocapitalize="off"
        autocomplete="off"
        autocorrect="off"
        :placeholder="
          readonly
            ? 'Your result appears here'
            : label === 'Compare against JSON'
              ? 'Paste the second document…'
              : 'Paste text, open a file or drop it here…'
        "
        @input="emit('change', ($event.target as HTMLTextAreaElement).value)"
        @scroll="scroll"
        @click="position"
        @keyup="position"
        @select="position"
      />
    </div>
  </div>
</template>
<style scoped>
.editor,
.field {
  display: flex;
  flex: 1;
  min-width: 0;
  min-height: 0;
  position: relative;
  overflow: hidden;
}
pre,
textarea {
  font:
    var(--size)/1.65 ui-monospace,
    SFMono-Regular,
    Menlo,
    Consolas,
    monospace;
  font-variant-ligatures: none;
  letter-spacing: 0;
  padding: 10px 12px;
  tab-size: 4;
  margin: 0;
  border: 0;
  border-radius: 0;
  color: var(--ink);
  background: transparent;
  white-space: pre;
  text-align: left;
  overflow: hidden;
  overflow-wrap: normal;
  word-break: normal;
}
textarea,
.paint {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  resize: none;
}
textarea {
  outline: none;
  overflow: auto;
  user-select: text;
}
textarea[wrap='soft'] {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
textarea::placeholder {
  color: var(--muted);
  white-space: pre-wrap;
}
.rich textarea {
  color: transparent;
  caret-color: var(--ink);
}
.rich textarea::selection {
  background: color-mix(in srgb, var(--action) 28%, transparent);
  color: transparent;
}
.numbers {
  min-width: 3.4em;
  text-align: right;
  padding-inline: 8px 12px;
  color: var(--faint);
  user-select: none;
  border-right: 1px solid color-mix(in srgb, var(--line) 60%, transparent);
}
.paint {
  pointer-events: none;
  user-select: none;
  isolation: isolate;
}
.current,
.errorline {
  position: absolute;
  left: 0;
  right: 0;
  height: 1.65em;
  z-index: -1;
  background: color-mix(in srgb, var(--tint) 50%, transparent);
}
.errorline {
  background: var(--danger-tint);
  border-bottom: 1px dotted var(--danger);
}
.matched {
  background: var(--line);
  outline: 1px solid var(--action);
}
.key {
  color: light-dark(#255995, #96c8ff);
}
.string {
  color: var(--action);
}
.number {
  color: var(--warn);
}
.literal {
  color: light-dark(#813ba3, #daabff);
}
</style>
