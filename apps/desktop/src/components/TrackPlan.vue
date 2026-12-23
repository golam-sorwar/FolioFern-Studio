<script setup lang="ts">
/** What a request would copy, convert or leave out, before anything is made. */
import { computed, ref, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import { call } from '@/lib/bridge';
import { encodedBy, tell, type MediaPlan } from '@/lib/clip';
import { capital } from '@/lib/format';
import AppIcon from './AppIcon.vue';

const props = defineProps<{ file: OpenedFile; step: Operation | null }>();
const plan = ref<MediaPlan | null>(null);
const asked = computed(() => (props.step?.op === 'media' ? JSON.stringify([props.step.format, props.step.settings]) : ''));
watch(
  [() => props.file.handle, asked],
  ([handle, step], _, cleanup) => {
    if (!step) return;
    const [format, settings] = JSON.parse(step) as [string, Record<string, unknown>];
    let live = true;
    // Somebody who types a number asks once, not for every digit.
    const wait = setTimeout(() => {
      void call('lookAtMedia', { handle, ask: { look: 'plan', format, settings } })
        .then((p) => {
          if (live) plan.value = p as MediaPlan;
        })
        .catch(() => {
          if (live) plan.value = null;
        });
    }, 150);
    cleanup(() => {
      live = false;
      clearTimeout(wait);
    });
  },
  { immediate: true },
);
const rows = computed(() => (plan.value?.tracks ?? []).filter((t) => t.kind !== 'other' || t.deal !== 'lose').map(tell));
const notes = computed(() => {
  const p = plan.value;
  if (!p) return [];
  return [
    p.encoder ? encodedBy(p.encoder) : '',
    p.chapters ? 'Chapters are kept.' : '',
    p.variable && p.encoder ? 'Uneven picture times are kept unless you set a frame rate.' : '',
    p.name === 'HEVC' && !p.hevc.read ? 'HEVC can be copied here, but not converted or drawn on.' : '',
  ].filter(Boolean);
});
</script>
<template>
  <section v-if="plan" class="stack tracks" aria-label="What happens to each track">
    <p v-if="plan.problem" class="note warn" role="status"><AppIcon name="warning" :size="18" />{{ capital(plan.problem) }}.</p>
    <template v-else>
      <ul>
        <li v-for="(r, i) in rows" :key="i">
          <strong>{{ r.name }}</strong><span :class="r.lost ? 'lost' : 'muted'">{{ r.text }}</span>
        </li>
      </ul>
      <p v-if="notes.length" class="hint">{{ notes.join(' ') }}</p>
    </template>
  </section>
</template>
<style scoped>
.tracks {
  gap: 8px;
  padding-top: 14px;
  border-top: 1px solid var(--line);
  font-size: 13px;
}
ul {
  display: grid;
  gap: 6px;
}
li {
  display: grid;
}
.lost {
  color: var(--warn);
}
</style>
