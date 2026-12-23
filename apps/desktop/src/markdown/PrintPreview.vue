<script setup lang="ts">
/** The pages as they are printed, made by the same way that turns Markdown files into a PDF. */
import { computed, onUnmounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { JobInput } from '@/bindings/JobInput';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { PdfInfo } from '@/bindings/PdfInfo';
import type { Session } from '@/bindings/Session';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import NumberInput from '@/components/NumberInput.vue';
import TileSurface from '@/components/TileSurface.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import { call } from '@/lib/bridge';
import { useCandidate } from '@/lib/candidate';
import { explain, note } from '@/lib/format';
import type { Desk } from '@/lib/markdown/desk';
import { mistakes } from '@/lib/markdown/drawings';
import { report } from '@/lib/store';
import { forget } from '@/lib/tiles';
import { papers } from '@/lib/tools';
const props = defineProps<{ desk: Desk; visible: boolean }>();
const emit = defineEmits<{ fix: [line: number] }>();
const paper = ref(/^(en-(US|CA)|es-(MX|CO|CL|VE)|fr-CA)$/i.test(navigator.language) ? 'letter' : 'a4'),
  landscape = ref(false),
  size = ref<number | null>(11),
  contents = ref(false),
  numbers = ref(false);
const input = shallowRef<{ input: JobInput; extras: JobInput[] } | null>(null);
const file = (i: JobInput): OpenedFile => ({ ...i, name: '', bytes: 0, info: null, error: null });
const made = useCandidate(() => {
  const i = input.value;
  if (!i) return null;
  const [w, h] = papers[paper.value]!;
  return {
    file: file(i.input),
    extras: i.extras.map(file),
    steps: [
      {
        op: 'markup-to-pdf',
        width: landscape.value ? h : w,
        height: landscape.value ? w : h,
        margin: 56.7,
        markdown: {
          extended: true,
          contents: contents.value,
          lineNumbers: numbers.value,
          size: Math.min(32, Math.max(6, size.value ?? 11)),
        },
        ...(i.extras.length ? { files: i.extras.map((_, k) => k + 1) } : {}),
      },
    ],
    pattern: '{stem}.pdf',
  };
}, 0);
/** The state of the text and of allowed places that the pages are made of. */
const from = ref('');
let timer = 0;
const present = () => `${props.desk.version.value}/${props.desk.allowed.value}`;
const giveBack = (i: typeof input.value) => {
  if (i) void call('forget', { handles: [i.input, ...i.extras].map((x) => x.handle) }).catch(() => undefined);
};
/** Takes the present text to the printing side. Only while the pages are looked at. */
async function renew() {
  const d = props.desk;
  if (!props.visible) return;
  from.value = present();
  try {
    const old = input.value;
    input.value = await d.print();
    await made.make();
    giveBack(old);
  } catch (e) {
    report(e);
  }
}
const stale = computed(() => props.visible && present() !== from.value);
watch(
  [() => props.visible, props.desk.version, props.desk.allowed],
  () => {
    clearTimeout(timer);
    if (stale.value) timer = window.setTimeout(() => void renew(), input.value ? 700 : 0);
  },
  { immediate: true },
);
watch([paper, landscape, size, contents, numbers], () => input.value && made.touch());

const shown = shallowRef<(Session & { file: string }) | null>(null),
  pages = computed(() => (shown.value?.info as PdfInfo | undefined)?.pages ?? []);
const root = useTemplateRef<HTMLElement>('root'),
  room = ref(700),
  zoom = computed(() => Math.min(1.6, (room.value - 56) / Math.max(100, ...pages.value.map((p) => p.width))));
let gone = false;
function close(s: typeof shown.value) {
  if (!s) return;
  forget(s.session);
  void call('close', { session: s.session })
    .then(() => call('forget', { handles: [s.file] }))
    .catch(() => undefined);
}
watch(made.output, async (o) => {
  if (!o) return;
  try {
    const own = (await call('useOutput', { handle: o.handle })).handle,
      s = { ...(await call('open', { handle: own })), file: own };
    if (gone || made.output.value !== o) return close(s);
    const top = root.value?.scrollTop ?? 0;
    close(shown.value);
    shown.value = s;
    requestAnimationFrame(() => root.value?.scrollTo(0, top));
  } catch (e) {
    report(e);
  }
});
const watcher = new ResizeObserver(() => (room.value = root.value?.clientWidth || room.value));
watch(root, (r) => r && watcher.observe(r));
onUnmounted(() => {
  gone = true;
  clearTimeout(timer);
  watcher.disconnect();
  close(shown.value);
  giveBack(input.value);
});
const said = computed(() => [...new Set(made.output.value?.facts.warnings.map(note) ?? [])]);
const wrong = computed(() => (made.error.value ? explain(made.error.value) : null));
const faults = computed(() => mistakes(made.output.value?.facts.warnings ?? [])),
  asking = ref(false);
/** A drawing with a mistake is printed as its source, which nobody should find out afterwards. */
function save() {
  if (faults.value.length) asking.value = true;
  else void made.save();
}
function mend(line: number) {
  asking.value = false;
  emit('fix', line);
}
defineExpose({ save });
</script>
<template>
  <div class="print">
    <div class="bar row">
      <label class="row"
        ><span class="sr">Paper size</span
        ><select v-model="paper" class="select">
          <option value="a4">A4</option>
          <option value="letter">US Letter</option>
          <option value="legal">US Legal</option>
          <option value="a5">A5</option>
          <option value="a3">A3</option>
        </select></label
      >
      <button
        type="button"
        class="icon-btn"
        :aria-pressed="landscape"
        aria-label="Landscape"
        title="Landscape"
        @click="landscape = !landscape"
      >
        <AppIcon name="rotate" :size="18" />
      </button>
      <label class="row size"
        ><span class="muted">Text</span><NumberInput v-model="size" :min="6" :max="32" unit="pt" label="Text size in points"
      /></label>
      <ToggleSwitch v-model="contents" label="Contents" /><ToggleSwitch v-model="numbers" label="Line numbers" />
      <span class="grow" />
      <span v-if="made.working.value || stale" class="muted" role="status">Laying out…</span
      ><span v-else-if="pages.length" class="muted num" role="status">{{
        pages.length === 1 ? 'One page' : `${pages.length} pages`
      }}</span>
      <button type="button" class="btn" :disabled="!made.ready.value" @click="save">
        <AppIcon name="save" :size="17" />Save as PDF…
      </button>
    </div>
    <p v-if="wrong" class="note bad" role="alert">{{ wrong.title }}. {{ wrong.next }}</p>
    <p v-else-if="said.length" class="note">{{ said.join('. ') }}.</p>
    <div ref="root" class="sheets scroll" tabindex="0" aria-label="Pages">
      <template v-if="shown">
        <TileSurface
          v-for="(p, i) in pages"
          :key="`${shown.session}/${i}`"
          class="sheet"
          :session="shown.session"
          :version="0"
          :page="i"
          :width="p.width"
          :height="p.height"
          :zoom="zoom"
          :root="root"
          :label="`Page ${i + 1}`"
        />
      </template>
    </div>
    <ModalDialog
      v-if="asking"
      :title="faults.length === 1 ? 'A drawing has a mistake' : `${faults.length} drawings have mistakes`"
      @close="asking = false"
    >
      <p class="muted">In the PDF, the source would stand in place of the drawing.</p>
      <ul class="faults scroll">
        <li v-for="f in faults" :key="f.words">
          <button type="button" class="link" @click="mend(f.line)">{{ f.words }}</button>
        </li>
      </ul>
      <div class="actions">
        <button type="button" class="btn" @click="asking = false">Cancel</button
        ><button
          type="button"
          class="btn"
          @click="
            asking = false;
            made.save();
          "
        >
          Save with the source</button
        ><button type="button" class="btn primary" autofocus @click="mend(faults[0]!.line)">Fix it</button>
      </div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.print {
  height: 100%;
  display: flex;
  flex-direction: column;
  background: var(--stage);
}
.bar {
  flex: none;
  flex-wrap: wrap;
  gap: 6px 12px;
  padding: 6px 12px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
}
.bar .select {
  width: 120px;
}
.bar > :deep(*) {
  white-space: nowrap;
}
.bar > * {
  flex-shrink: 0;
}
.bar .size {
  width: 130px;
}
.note {
  flex: none;
  border-radius: 0;
}
.sheets {
  flex: 1;
  min-height: 0;
  padding: 20px;
}
.sheet {
  margin: 0 auto 18px;
  box-shadow: var(--shadow-2);
}
.faults {
  max-height: 200px;
  margin: 10px 0;
  padding-inline-start: 18px;
}
.faults .link {
  text-align: start;
}
.icon-btn[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
</style>
