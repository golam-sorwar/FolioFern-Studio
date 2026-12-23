<script setup lang="ts">
/** Where the bytes of a PDF are, why large parts keep their size, and what rebuilding its pages would lose. */
import { computed, onUnmounted, ref, shallowReactive, watch } from 'vue';
import type { FfError } from '@/bindings/FfError';
import type { SizeAsk } from '@/bindings/SizeAsk';
import type { SizeReport } from '@/bindings/SizeReport';
import { asError, call } from '@/lib/bridge';
import { bytes, explain, plural } from '@/lib/format';
import { describeItem, kinds, lost, reasons, where } from '@/lib/size';
const props = defineProps<{
  /** Files with their names; the first is shown, the others can be chosen. */
  files: { handle: string; name: string }[];
  ask: SizeAsk;
  /** Shows what every file would lose when its pages become pictures. */
  rebuild?: boolean;
  title: string;
}>();
/** Whether everything that has to be seen before agreeing is on the screen. */
const ready = defineModel<boolean>('ready', { default: true });
const index = ref(0);
const file = computed(() => props.files[index.value] ?? props.files[0]);
type Found = { report?: SizeReport; error?: FfError };
const found = shallowReactive(new Map<string, Found>());
const key = (handle: string, ask: SizeAsk) => `${handle} ${JSON.stringify(ask)}`;
let gone = false,
  timer = 0,
  waiting: Promise<unknown> = Promise.resolve();
const wanted = new Set<string>();
/** One file after the other, so that previews of other tabs get their turn. */
function look(handle: string, ask: SizeAsk) {
  const k = key(handle, ask);
  if (found.has(k) || wanted.has(k)) return;
  wanted.add(k);
  waiting = waiting.then(async () => {
    if (gone || !wanted.has(k)) return;
    try {
      found.set(k, { report: await call('weigh', { handle, with: ask }) });
    } catch (e) {
      found.set(k, { error: asError(e) });
    } finally {
      wanted.delete(k);
    }
  });
}
watch(
  () => [props.files.map((f) => f.handle).join(), file.value?.handle, JSON.stringify(props.ask), props.rebuild],
  () => {
    if (index.value >= props.files.length) index.value = 0;
    clearTimeout(timer);
    // Settings that were passed over while typing are no longer of interest.
    wanted.clear();
    timer = window.setTimeout(() => {
      if (file.value) look(file.value.handle, props.ask);
      if (props.rebuild) for (const f of props.files) look(f.handle, props.ask);
    }, 350);
  },
  { immediate: true },
);
onUnmounted(() => {
  gone = true;
  clearTimeout(timer);
});
const of = (handle: string) => found.get(key(handle, props.ask));
const now = computed(() => (file.value ? of(file.value.handle) : undefined));
// The last answer stays while a new one is on its way.
const last = ref<{ handle: string; report: SizeReport }>();
watch(
  now,
  (n) => {
    if (n?.report && file.value) last.value = { handle: file.value.handle, report: n.report };
  },
  { immediate: true },
);
const report = computed(() => now.value?.report ?? (last.value?.handle === file.value?.handle ? last.value?.report : undefined));
watch(
  () => !props.rebuild || props.files.every((f) => of(f.handle)),
  (v) => {
    ready.value = v;
  },
  { immediate: true },
);
const share = (n: number) => (report.value?.total ? (n / report.value.total) * 100 : 0);
const percent = (n: number) => (share(n) < 1 ? 'under 1%' : `${Math.round(share(n))}%`);
const shares = computed(() => report.value?.shares.filter((s) => s.bytes > 0) ?? []);
const all = ref(false);
const items = computed(() => (all.value ? (report.value?.items ?? []) : (report.value?.items.slice(0, 4) ?? [])));
</script>
<template>
  <section class="sizes" :aria-label="title" :aria-busy="!now">
    <div v-if="rebuild" class="losses">
      <h3>What rebuilding removes</h3>
      <ul>
        <li v-for="f in files.slice(0, 50)" :key="f.handle">
          <strong v-if="files.length > 1" class="clip">{{ f.name }}</strong>
          <span v-if="of(f.handle)?.report">{{
            lost(of(f.handle)!.report!.losses).join(' · ') || 'Nothing but the sharpness of its letters and lines'
          }}</span><span v-else-if="of(f.handle)?.error">{{ explain(of(f.handle)!.error!).title }}</span
          ><span v-else class="muted">Looking…</span>
        </li>
      </ul>
      <p v-if="files.length > 50" class="hint">and {{ plural(files.length - 50, 'more file') }}</p>
      <p class="hint">Letters, lines and inks become points of a picture. Text recognition can add searchable words again.</p>
    </div>
    <div class="head">
      <h3>{{ title }}</h3>
      <select v-if="files.length > 1" v-model="index" class="select" aria-label="File">
        <option v-for="(f, i) in files" :key="f.handle" :value="i">{{ f.name }}</option></select
      ><span v-if="report" class="muted num">{{ bytes(report.total) }}</span>
    </div>
    <p v-if="now?.error" class="bad" role="alert">{{ explain(now.error).title }}. {{ explain(now.error).next }}</p>
    <p v-else-if="!report" class="muted" role="status">Looking at the parts of the file…</p>
    <div v-else class="body" :class="{ working: !now }">
      <ul class="shares">
        <li v-for="s in shares" :key="s.kind">
          <span>{{ kinds[s.kind] }}</span><i aria-hidden="true"><b :style="{ width: `${Math.max(1, share(s.bytes))}%` }" /></i
          ><span class="muted num">{{ bytes(s.bytes) }}, {{ percent(s.bytes) }}</span>
        </li>
      </ul>
      <p v-if="report.repeated > 1000" class="hint">
        {{ bytes(report.repeated) }} are stored more than once. Compressing keeps one copy.
      </p>
      <template v-if="items.length">
        <h3>Largest parts</h3>
        <ul class="items">
          <li v-for="(i, n) in items" :key="n">
            <div class="head">
              <strong class="clip" :title="describeItem(i)">{{ describeItem(i) }}</strong><span class="num"
                >{{ bytes(i.bytes) }}<template v-if="i.after && !rebuild"> to about {{ bytes(i.after) }}</template></span
              >
            </div>
            <span class="muted"
              ><template v-if="where(i, report.pages)">{{ where(i, report.pages) }}. </template
              >{{ rebuild ? 'Becomes part of the page picture.' : reasons[i.reason] }}</span
            >
          </li>
        </ul>
        <button v-if="report.items.length > 4" type="button" class="link" :aria-expanded="all" @click="all = !all">
          {{ all ? 'Show fewer' : `Show ${report.items.length - 4} more` }}
        </button>
      </template>
    </div>
  </section>
</template>
<style scoped>
.sizes {
  display: grid;
  gap: 10px;
  align-content: start;
  padding: 14px 16px;
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--panel);
  font-size: 13px;
}
.body,
.losses {
  display: grid;
  gap: 10px;
}
.losses {
  padding-bottom: 12px;
  border-bottom: 1px solid var(--line);
}
.losses li {
  display: grid;
}
.working {
  opacity: 0.6;
}
.head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 14px;
}
.head .select {
  width: auto;
  max-width: 50%;
}
.head .num {
  flex: none;
}
.shares {
  display: grid;
  gap: 5px;
}
.shares li {
  display: grid;
  grid-template-columns: minmax(0, 15em) minmax(40px, 1fr) 9.5em;
  align-items: center;
  gap: 12px;
}
.shares li .num {
  text-align: right;
}
.shares i {
  height: 6px;
  border-radius: 3px;
  background: var(--sunken);
}
.shares b {
  display: block;
  height: 100%;
  border-radius: 3px;
  background: var(--action);
}
.items {
  display: grid;
  gap: 10px;
}
.link {
  justify-self: start;
}
</style>
