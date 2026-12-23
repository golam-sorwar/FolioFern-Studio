<script setup lang="ts">
import { computed } from 'vue';
import { jobs, ended, report, finished } from '@/lib/store';
import { call } from '@/lib/bridge';
import { doing } from '@/lib/format';
import ModalDialog from './ModalDialog.vue';
defineEmits<{ close: [] }>();
const rows = computed(() =>
  [...jobs.values()].reverse().map((j) => {
    const running = j.items.filter((i) => !ended(i.state));
    return {
      ...j,
      remaining: running.length,
      current: running.find((i) => i.state !== 'queued' && i.state !== 'paused') ?? running[0],
      pending: running.some((i) => i.state === 'queued' || i.state === 'paused'),
    };
  }),
);
async function retry(job: string) {
  try {
    if (await call('retry', { job })) await finished(job);
  } catch (e) {
    report(e);
  }
}
</script>
<template>
  <ModalDialog title="Background jobs" @close="$emit('close')">
    <div class="stack scroll list">
      <p class="hint">Pausing holds waiting files. Active files finish first. Open the tool to save its results.</p>
      <p v-if="!rows.length">No jobs in this session.</p>
      <article v-for="r in rows" :key="r.job" class="stack">
        <strong class="clip">{{ r.current?.name ?? r.items[0]?.name }}</strong>
        <span class="hint"
          >{{ r.current?.phase ? doing(r.current.phase, 0) : (r.current?.state ?? r.state) }} ·
          {{ r.items.length - r.remaining }} of {{ r.items.length }} finished</span
        >
        <progress v-if="r.current?.total" :value="r.current.done" :max="r.current.total" aria-label="Current step"></progress>
        <div class="row">
          <template v-if="r.pending">
            <button class="btn" @click="call('pause', { job: r.job, on: r.state !== 'paused' }).catch(report)">
              {{ r.state === 'paused' ? 'Resume' : 'Pause queue' }}
            </button>
            <button class="btn" @click="call('prioritize', { job: r.job, first: true }).catch(report)">Run next</button>
            <button class="btn" @click="call('prioritize', { job: r.job, first: false }).catch(report)">Run last</button>
          </template>
          <button v-if="!ended(r.state)" class="btn" @click="call('cancel', { job: r.job }).catch(report)">Cancel</button>
          <button v-else-if="r.state === 'failed' || r.state === 'cancelled'" class="btn" @click="retry(r.job)">Retry</button>
        </div>
      </article>
    </div>
    <button class="btn" @click="$emit('close')">Close</button>
  </ModalDialog>
</template>
<style scoped>
.list {
  max-height: 60vh;
}
article {
  border-top: 1px solid var(--line);
  padding-block: 12px;
  gap: 8px;
  min-width: 0;
}
progress {
  width: 100%;
}
.row {
  flex-wrap: wrap;
}
</style>
