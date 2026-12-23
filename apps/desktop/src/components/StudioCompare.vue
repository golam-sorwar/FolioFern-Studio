<script setup lang="ts">
/** The finished file of the picture studio beside the same picture before it was packed into its format. */
import { computed, onUnmounted, shallowRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import type { OutputFile } from '@/bindings/OutputFile';
import type { Session } from '@/bindings/Session';
import { call } from '@/lib/bridge';
import { useCandidate } from '@/lib/candidate';
import { bytes, explain } from '@/lib/format';
import { report } from '@/lib/store';
import { forget } from '@/lib/tiles';
import AppIcon from './AppIcon.vue';
import CompareSplit, { type Side } from './CompareSplit.vue';
const props = defineProps<{ file: OpenedFile; steps: Operation[]; extras: OpenedFile[]; output: OutputFile | null }>();
interface Open {
  s: Session;
  handle: string;
}
const plain = computed<Operation[]>(() => [
  ...props.steps.filter((o) => !['density', 'metadata', 'encode'].includes(o.op)),
  { op: 'encode', format: 'png' },
]);
const {
  output: exact,
  error,
  touch,
} = useCandidate(
  () => ({
    file: props.file,
    steps: JSON.parse(JSON.stringify(plain.value)) as Operation[],
    pattern: '{stem}.{ext}',
    extras: props.extras,
  }),
  600,
);
watch(() => JSON.stringify(plain.value), touch, { immediate: true });
let gone = false;
async function close(o: Open | null) {
  if (!o) return;
  forget(o.s.session);
  await call('close', { session: o.s.session }).catch(() => undefined);
}
/** Keeps one opened picture in step with the newest result. */
function opened(of: () => OutputFile | null) {
  const open = shallowRef<Open | null>(null);
  watch(
    of,
    async (o) => {
      if (!o) return;
      try {
        const f = await call('useOutput', { handle: o.handle, keep: true }),
          n = { s: await call('open', { handle: f.handle }), handle: f.handle };
        if (gone || of() !== o) return void close(n);
        const old = open.value;
        open.value = n;
        void close(old);
      } catch (e) {
        if (!gone && of() === o) report(e);
      }
    },
    { immediate: true },
  );
  onUnmounted(() => void close(open.value));
  return open;
}
onUnmounted(() => {
  gone = true;
});
const before = opened(() => exact.value),
  after = opened(() => props.output);
const side = (o: Open | null, label: string, note: string): Side | null =>
  o?.s.info.type === 'image'
    ? {
        session: o.s.session,
        handle: o.handle,
        version: o.s.version,
        width: o.s.info.width,
        height: o.s.info.height,
        label,
        note,
      }
    : null;
const left = computed(() => side(before.value, 'Before saving', 'without loss')),
  right = computed(() => side(after.value, 'Saved file', bytes(props.output?.facts.bytes ?? 0)));
</script>
<template>
  <CompareSplit v-if="left" :before="left" :after="right" />
  <div v-else class="wait">
    <div v-if="error" class="note bad" role="alert"><AppIcon name="warning" :size="18" />{{ explain(error).title }}</div>
    <p v-else class="muted" role="status">Preparing the comparison…</p>
  </div>
</template>
<style scoped>
.wait {
  display: grid;
  place-content: center;
  height: 100%;
  background: var(--stage);
}
</style>
