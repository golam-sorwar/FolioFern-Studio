<script lang="ts">
import { computed, ref, shallowRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { OutputFile } from '@/bindings/OutputFile';
import type { Session } from '@/bindings/Session';
import { asError, call } from '@/lib/bridge';
import { bytes, explain } from '@/lib/format';
import { forget } from '@/lib/tiles';
import type { Side } from './CompareSplit.vue';

/** Publish pixels and their caption together. Only a draft gives us a new handle to release. */
export function usePictureSide(source: () => OpenedFile | OutputFile | null, label: string, note?: string) {
  const side = shallowRef<Side | null>(null);
  const problem = ref('');
  watch(
    source,
    async (file, _, cleanup) => {
      side.value = null;
      problem.value = '';
      if (!file) return;
      let live = true;
      let held = '';
      let opened: Session | undefined;
      function close() {
        if (opened) {
          forget(opened.session);
          void call('close', { session: opened.session }).catch(() => undefined);
          opened = undefined;
        }
        if (held) {
          void call('forget', { handles: [held] }).catch(() => undefined);
          held = '';
        }
      }
      cleanup(() => {
        live = false;
        close();
      });
      try {
        if ('facts' in file) {
          held = (await call('useOutput', { handle: file.handle, keep: true })).handle;
          if (!live) return close();
        }
        const handle = held || file.handle;
        opened = await call('open', { handle });
        if (!live) return close();
        if (opened.info.type !== 'image') {
          problem.value = 'This preview is not a picture.';
          return close();
        }
        side.value = {
          session: opened.session,
          handle,
          version: opened.version,
          width: opened.info.width,
          height: opened.info.height,
          label,
          note: note ?? bytes('facts' in file ? file.facts.bytes : file.bytes),
        };
      } catch (e) {
        close();
        if (live) problem.value = explain(asError(e)).title;
      }
    },
    { immediate: true },
  );
  return { side, problem };
}
</script>

<script setup lang="ts">
import type { Operation } from '@/bindings/Operation';
import { useCandidate } from '@/lib/candidate';
import AppIcon from './AppIcon.vue';
import CompareSplit from './CompareSplit.vue';
const props = defineProps<{
  file: OpenedFile;
  steps: Operation[];
  extras: OpenedFile[];
  output: OutputFile | null;
  failed?: boolean;
}>();
const plain = computed<Operation[]>(() => [
  ...props.steps.filter((o) => !['density', 'metadata', 'encode'].includes(o.op)),
  { op: 'encode', format: 'png' },
]);
const {
  output: exact,
  working,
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
const identity = (f: OpenedFile) => [f.handle, f.revision];
watch(() => JSON.stringify([identity(props.file), plain.value, props.extras.map(identity)]), touch, { immediate: true });
const { side: left, problem: beforeError } = usePictureSide(
  () => (working.value ? null : exact.value),
  'Edited, before encoding',
  'without loss',
);
const { side: right, problem: afterError } = usePictureSide(() => props.output, 'Export preview');
const problem = computed(() =>
  !working.value && error.value ? explain(error.value).title : beforeError.value || afterError.value,
);
</script>
<template>
  <div class="comparison">
    <KeepAlive><CompareSplit v-if="left" :inert="!right" :before="left" :after="right" /></KeepAlive>
    <div v-if="!left || !right" class="wait">
      <div v-if="problem" class="note bad" role="alert"><AppIcon name="warning" :size="18" />{{ problem }}</div>
      <p v-else-if="failed" class="muted">No export preview. Check the export settings.</p>
      <p v-else class="muted" role="status">Updating preview…</p>
    </div>
  </div>
</template>
<style scoped>
.comparison {
  position: relative;
  min-height: 0;
  min-width: 0;
  background: var(--stage);
}
.wait {
  position: absolute;
  inset: 0;
  z-index: 1;
  display: grid;
  place-content: center;
  background: var(--stage);
}
</style>
