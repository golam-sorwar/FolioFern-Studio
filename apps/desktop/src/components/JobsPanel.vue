<script setup lang="ts">
/** Everything that works or waits, with its order. */
import { computed, onMounted, ref, watch } from 'vue';
import type { JobItem } from '@/bindings/JobItem';
import type { JobSnapshot } from '@/bindings/JobSnapshot';
import { call } from '@/lib/bridge';
import { doing, pace, plural } from '@/lib/format';
import { useSome } from '@/lib/some';
import { ended, finished, jobs, openTransfer, report } from '@/lib/store';
import { moving, over, progress, stateName, transfers } from '@/lib/transfers';
import AppIcon from './AppIcon.vue';
import ModalDialog from './ModalDialog.vue';
const emit = defineEmits<{ close: [] }>();
const order = ref<string[]>([]),
  open = ref('');
const waits = (i: JobItem) => i.state === 'queued' || (i.state === 'paused' && !i.held);
const describe = (j: JobSnapshot) => {
  const left = j.items.filter((i) => !ended(i.state)),
    waiting = left.filter(waits).length,
    current = left.find((i) => !waits(i)),
    paused = j.state === 'paused' || (left.length > 0 && left.every((i) => i.state === 'paused'));
  return { ...j, left: left.length, waiting, current, paused, note: paused ? held(left.length - waiting, waiting) : '' };
};
/** Says what goes on from where it stopped and what only begins later. */
const held = (begun: number, waiting: number) =>
  [
    begun ? `${plural(begun, 'file')} will go on where ${begun === 1 ? 'it' : 'they'} stopped` : '',
    waiting ? `${plural(waiting, 'file')} ${waiting === 1 ? 'hasn’t' : 'haven’t'} started` : '',
  ]
    .filter(Boolean)
    .join(', ');
const rows = computed(() => {
  const at = (id: string) => order.value.indexOf(id),
    all = [...jobs.values()].reverse().map(describe);
  // Working tasks come first, then those that wait in their order, then what is over.
  const rank = (r: (typeof all)[number]) => (ended(r.state) ? 2e6 : r.current ? at(r.job) : 1e6 + at(r.job));
  return all.sort((a, b) => rank(a) - rank(b));
});
const queue = computed(() => rows.value.filter((r) => r.waiting).map((r) => r.job));
const moves = computed(() => [...transfers.values()].reverse());
const files = computed(() =>
    (rows.value.find((r) => r.job === open.value)?.items ?? [])
      .map((item, index) => ({ item, index }))
      .filter((x) => !ended(x.item.state)),
  ),
  some = useSome(files, 'end');
const refresh = () =>
  call('queueOrder').then((o) => {
    order.value = o;
  }, report);
onMounted(refresh);
watch(() => jobs.size, refresh);
const act = (p: Promise<unknown>) => p.catch(report);
async function move(job: string, by: 1 | -1) {
  const q = queue.value,
    i = q.indexOf(job),
    other = q[i + by];
  if (!other) return;
  // Moving down is the same as moving the next one up.
  const [id, before] = by < 0 ? [job, other] : [other, job];
  await act(call('prioritize', { job: id, first: false, before }));
  await refresh();
}
async function next(job: string, item: number) {
  await act(call('prioritize', { job, item, first: true }));
  await refresh();
}
async function retry(job: string) {
  try {
    if (await call('retry', { job })) await finished(job);
  } catch (e) {
    report(e);
  }
}
const itemText = (i: JobItem) =>
  i.held
    ? 'Paused, goes on where it stopped'
    : i.state === 'paused'
      ? 'Not started'
      : i.state === 'queued'
        ? 'Waiting'
        : [doing(i.phase, i.done, i.total), pace(i)].filter(Boolean).join(' · ');
</script>
<template>
  <ModalDialog title="Background jobs" @close="$emit('close')">
    <div class="stack scroll list">
      <p class="hint">
        Paused work goes on where it stopped while QuireHut stays open. After closing the app, a file that wasn’t finished starts
        again.
      </p>
      <p v-if="!rows.length && !moves.length">No jobs in this session.</p>
      <article v-for="t in moves" :key="t.id" class="stack">
        <strong class="clip">{{ t.from }} to {{ t.to }}</strong>
        <span class="hint">{{ stateName(t) }} · {{ progress(t) }}</span>
        <progress
          v-if="!over(t.state)"
          :value="t.copiedBytes"
          :max="Math.max(1, t.bytes)"
          :aria-label="`Progress of ${t.from}`"
        ></progress>
        <div class="row">
          <button
            v-if="moving(t.state) && t.state !== 'stopping'"
            type="button"
            class="btn"
            @click="act(call('pauseTransfer', { id: t.id, on: t.state !== 'paused' }))"
          >
            {{ t.state === 'paused' ? 'Resume' : 'Pause' }}
          </button>
          <button
            type="button"
            class="btn"
            @click="
              openTransfer(t.id);
              emit('close');
            "
          >
            Show
          </button>
          <button
            v-if="moving(t.state) && t.state !== 'stopping'"
            type="button"
            class="btn"
            @click="act(call('cancelTransfer', { id: t.id }))"
          >
            Stop
          </button>
        </div>
      </article>
      <article v-for="r in rows" :key="r.job" class="stack">
        <strong class="clip"
          >{{ r.current?.name ?? r.items[0]?.name
          }}<span v-if="r.items.length > 1" class="muted"> · {{ plural(r.items.length, 'file') }}</span></strong
        >
        <span class="hint"
          >{{
            r.paused
              ? 'Paused'
              : r.current
                ? doing(r.current.phase, r.current.done, r.current.total)
                : r.left
                  ? 'Waiting'
                  : r.state
          }}
          <template v-if="r.items.length > 1">
            · {{ (r.items.length - r.left).toLocaleString() }} of {{ r.items.length.toLocaleString() }} finished</template
          ><template v-if="!r.paused && r.current && pace(r.current)"> · {{ pace(r.current) }}</template></span
        >
        <span v-if="r.note" class="hint">{{ r.note }}</span>
        <progress
          v-if="r.current?.total"
          :value="r.current.done"
          :max="r.current.total"
          :aria-label="`Present step of ${r.current.name}`"
        ></progress>
        <div class="row">
          <button v-if="r.left" type="button" class="btn" @click="act(call('pause', { job: r.job, on: !r.paused }))">
            {{ r.paused ? 'Resume' : 'Pause' }}
          </button>
          <template v-if="r.waiting && queue.length > 1">
            <button
              type="button"
              class="icon-btn"
              title="Earlier"
              :aria-label="`Move ${r.items[0]?.name} earlier`"
              :disabled="queue[0] === r.job"
              @click="move(r.job, -1)"
            >
              <AppIcon name="up" :size="18" /></button
            ><button
              type="button"
              class="icon-btn"
              title="Later"
              :aria-label="`Move ${r.items[0]?.name} later`"
              :disabled="queue.at(-1) === r.job"
              @click="move(r.job, 1)"
            >
              <AppIcon name="down" :size="18" />
            </button>
          </template>
          <button
            v-if="r.left && r.items.length > 1"
            type="button"
            class="btn"
            :aria-expanded="open === r.job"
            @click="open = open === r.job ? '' : r.job"
          >
            Files
          </button>
          <button v-if="r.left" type="button" class="btn" @click="act(call('cancel', { job: r.job }))">Cancel</button>
          <button v-else-if="r.state === 'failed' || r.state === 'cancelled'" type="button" class="btn" @click="retry(r.job)">
            Retry
          </button>
        </div>
        <ul v-if="open === r.job && files.length" class="files scroll" :aria-label="`Files of ${r.items[0]?.name}`">
          <li v-for="f in some" :key="f.index" class="row">
            <span class="grow clip">{{ f.item.name }}</span><span class="hint">{{ itemText(f.item) }}</span
            ><button
              v-if="waits(f.item)"
              type="button"
              class="link"
              :aria-label="`Run ${f.item.name} next`"
              @click="next(r.job, f.index)"
            >
              Next</button
            ><button
              type="button"
              class="link"
              :aria-label="`Cancel ${f.item.name}`"
              @click="act(call('cancel', { job: r.job, item: f.index }))"
            >
              Cancel
            </button>
          </li>
          <li ref="end" aria-hidden="true"></li>
        </ul>
      </article>
    </div>
    <button type="button" class="btn" @click="$emit('close')">Close</button>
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
  accent-color: var(--action);
}
.row {
  flex-wrap: wrap;
}
.files {
  max-height: 220px;
  padding: 4px 10px;
  border: 1px solid var(--line);
  border-radius: var(--r);
}
.files .row {
  flex-wrap: nowrap;
  min-height: 32px;
}
.files .hint,
.files .link {
  flex: none;
}
</style>
