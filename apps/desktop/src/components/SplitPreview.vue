<script setup lang="ts">
/** The files that splitting would make, and the empty pages that separate them. */
import { computed, onUnmounted, ref, shallowRef, watch } from 'vue';
import type { EmptyPage } from '@/bindings/EmptyPage';
import type { FfError } from '@/bindings/FfError';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { PdfInfo } from '@/bindings/PdfInfo';
import type { Session } from '@/bindings/Session';
import type { SplitBy } from '@/bindings/SplitBy';
import type { SplitPart } from '@/bindings/SplitPart';
import { asError, call } from '@/lib/bridge';
import { ranges } from '@/lib/editor';
import { explain, plural } from '@/lib/format';
import { forget } from '@/lib/tiles';
import TileSurface from './TileSurface.vue';
const props = defineProps<{ file: OpenedFile; rule: SplitBy; single: boolean }>();
/** Empty pages that do not separate anything. */
const keep = defineModel<number[]>({ default: () => [] });
const parts = shallowRef<SplitPart[]>([]),
  error = shallowRef<FfError | null>(null),
  working = ref(false),
  session = shallowRef<Session | null>(null),
  empty = shallowRef<EmptyPage[]>([]);
const info = computed(() => (session.value?.info as PdfInfo | undefined)?.pages ?? []);
const separators = computed(() => {
  const most = props.rule.by === 'blank-pages' ? (props.rule.ink ?? 0.0005) : 0;
  return empty.value.filter((e) => e.ink < most);
});
let round = 0,
  timer = 0,
  gone = false;
async function plan() {
  const mine = ++round;
  working.value = true;
  try {
    const p = await call('splitPlan', { handle: props.file.handle, rule: props.rule });
    if (mine !== round) return;
    parts.value = p;
    error.value = null;
  } catch (e) {
    if (mine !== round) return;
    parts.value = [];
    error.value = asError(e);
  } finally {
    if (mine === round) working.value = false;
  }
}
function close() {
  const s = session.value;
  session.value = null;
  empty.value = [];
  if (!s) return;
  forget(s.session);
  void call('close', { session: s.session }).catch(() => undefined);
}
watch(
  () => [props.file.handle, JSON.stringify(props.rule)],
  () => {
    clearTimeout(timer);
    round++;
    working.value = true;
    timer = window.setTimeout(() => void plan(), 350);
  },
  { immediate: true },
);
watch(
  () => [props.file.handle, props.rule.by === 'blank-pages' && props.single] as const,
  async ([handle, wanted]) => {
    close();
    keep.value = [];
    if (!wanted) return;
    try {
      const s = await call('open', { handle });
      if (gone || props.file.handle !== handle || session.value) {
        void call('close', { session: s.session }).catch(() => undefined);
        return;
      }
      session.value = s;
      const d = await call('details', { session: s.session, what: 'blank' });
      if (session.value === s) empty.value = d.blank;
    } catch (e) {
      error.value = asError(e);
    }
  },
  { immediate: true },
);
onUnmounted(() => {
  gone = true;
  round++;
  clearTimeout(timer);
  close();
});
const flip = (page: number) => {
  keep.value = keep.value.includes(page) ? keep.value.filter((p) => p !== page) : [...keep.value, page];
};
</script>
<template>
  <section class="plan" aria-label="Files this makes">
    <h3>{{ working ? 'Working out the files…' : plural(parts.length, 'file') }}</h3>
    <p v-if="error && !working" class="bad" role="alert">{{ explain(error).next }}</p>
    <ol v-else class="scroll" :class="{ working }">
      <li v-for="(p, i) in parts.slice(0, 200)" :key="i">
        <strong class="clip">{{ p.label }}</strong><span class="muted num">page {{ ranges(p.pages) }}</span>
      </li>
      <li v-if="parts.length > 200" class="muted">and {{ parts.length - 200 }} more</li>
    </ol>
    <template v-if="session && separators.length">
      <h3>Empty pages found</h3>
      <p class="hint">Untick a page that belongs to the document.</p>
      <ul class="empty scroll">
        <li v-for="e in separators" :key="e.page">
          <label
            ><TileSurface
              :session="session.session"
              :version="session.version"
              :page="e.page"
              :width="info[e.page]!.width"
              :height="info[e.page]!.height"
              :zoom="Math.min(70 / info[e.page]!.width, 90 / info[e.page]!.height)"
              :label="`Page ${e.page + 1}`"
            /><span
              ><input type="checkbox" :checked="!keep.includes(e.page)" @change="flip(e.page)" />{{ e.page + 1 }}</span
            ></label
          >
        </li>
      </ul>
    </template>
  </section>
</template>
<style scoped>
.plan {
  display: grid;
  gap: 8px;
  padding: 14px 16px;
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--panel);
  font-size: 13px;
}
ol {
  max-height: 170px;
  display: grid;
  gap: 2px;
}
ol li {
  display: flex;
  justify-content: space-between;
  gap: 14px;
}
.working {
  opacity: 0.5;
}
.empty {
  display: flex;
  gap: 12px;
  padding: 4px;
}
.empty label {
  display: grid;
  justify-items: center;
  gap: 6px;
}
.empty span {
  display: flex;
  gap: 5px;
  align-items: center;
}
</style>
