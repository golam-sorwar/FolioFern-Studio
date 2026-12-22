<script setup lang="ts">
/** Progress and results of one job, in place. Nothing here blocks the rest of the window. */
import { computed, ref } from 'vue';
import type { JobSnapshot } from '@/bindings/JobSnapshot';
import { call } from '@/lib/bridge';
import { bytes, change, explain, note, plural, stem } from '@/lib/format';
import { ended, finished, jobs, notify, openFiles, report } from '@/lib/store';
import AppIcon from './AppIcon.vue';
const props = defineProps<{ job: string; compact?: boolean }>();
const emit = defineEmits<{ again: [] }>();
const s = computed<JobSnapshot | undefined>(() => jobs.get(props.job));
const items = computed(() => s.value?.items ?? []);
const done = computed(() => items.value.filter((i) => ended(i.state)).length);
const outputs = computed(() => items.value.flatMap((i) => i.outputs));
const drafts = computed(() => outputs.value.filter((o) => !o.saved));
const failures = computed(() => items.value.filter((i) => i.state === 'failed'));
const over = computed(() => !!s.value && ended(s.value.state));
const totals = computed(() => ({
  before: items.value.filter((i) => i.outputs.length).reduce((n, i) => n + i.inputBytes, 0),
  after: outputs.value.reduce((n, o) => n + o.facts.bytes, 0),
}));
const comparable = computed(() => outputs.value.length > 0 && outputs.value.length <= items.value.length);
const warnings = computed(() => [...new Set(outputs.value.flatMap((o) => o.facts.warnings.map(note)))]);
const phases: Record<string, string> = {
  reading: 'Reading',
  verifying: 'Checking the result',
  merging: 'Merging',
  splitting: 'Splitting',
  rendering: 'Drawing pages',
  recognising: 'Recognising text',
  measuring: 'Measuring pages',
  'reading-text': 'Reading text',
  encode: 'Finding the best quality',
};
const status = computed(() => {
  const i = items.value.find((x) => x.state === 'running' || x.state === 'committing' || x.state === 'verifying');
  if (!i) return s.value?.state === 'paused' ? 'Paused' : 'Waiting';
  const p = i.state === 'committing' ? 'Saving' : (phases[i.phase] ?? 'Working');
  return i.total && i.total > 1 ? `${p}, ${Math.min(i.done + 1, i.total)} of ${i.total}` : p;
});
const part = computed(() => {
  if (!items.value.length) return 0;
  const run = items.value.filter((x) => x.state === 'running').reduce((n, x) => n + (x.total ? x.done / x.total : 0), 0);
  return Math.min(1, (done.value + run) / items.value.length);
});
const saving = ref(false);

async function save() {
  const list = drafts.value,
    first = list[0];
  if (!first) return;
  saving.value = true;
  try {
    const g = list.length === 1 ? await call('pickSave', { name: first.name }) : await call('pickFolder');
    if (!g) return;
    const r = await call('saveDrafts', { handles: list.map((o) => o.handle), grant: g.grant, conflict: 'number' });
    const bad = r.find((x) => x.error)?.error;
    await finished(props.job);
    if (bad) {
      const x = explain(bad);
      notify(x.title, x.next, 'error');
    }
  } catch (e) {
    report(e);
  } finally {
    saving.value = false;
  }
}
async function zip() {
  saving.value = true;
  try {
    const g = await call('pickSave', { name: `${stem(items.value[0]?.name ?? 'Untitled')}.zip` });
    if (!g) return;
    await call('zipDrafts', { handles: outputs.value.map((o) => o.handle), grant: g.grant });
    notify('ZIP file saved', g.name);
  } catch (e) {
    report(e);
  } finally {
    saving.value = false;
  }
}
const run = (p: Promise<unknown>) => void p.catch(report);
async function openHere(handle: string) {
  try {
    await openFiles([await call('useOutput', { handle, keep: true })]);
  } catch (e) {
    report(e);
  }
}
async function retry() {
  try {
    await call('retry', { job: props.job });
    await finished(props.job);
  } catch (e) {
    report(e);
  }
}
</script>
<template>
  <section v-if="s" class="result" :class="{ compact }" aria-live="polite">
    <template v-if="!over">
      <div class="row">
        <strong class="grow">{{ status }}</strong><span v-if="items.length > 1" class="muted num"
          >{{ done }} of {{ items.length }}</span
        >
      </div>
      <div
        class="progress"
        :class="{ unknown: part === 0 }"
        role="progressbar"
        :aria-valuenow="Math.round(part * 100)"
        aria-valuemin="0"
        aria-valuemax="100"
        aria-label="Progress"
      >
        <i :style="part === 0 ? {} : { transform: `scaleX(${part})` }" />
      </div>
      <button type="button" class="btn wide" @click="run(call('cancel', { job }))">Cancel</button>
    </template>
    <template v-else>
      <template v-if="outputs.length">
        <div class="head">
          <span class="tick"><AppIcon name="check" :size="18" /></span>
          <div class="grow">
            <strong>{{
              drafts.length ? 'Ready to save' : outputs.length === 1 ? 'Saved' : `${plural(outputs.length, 'file')} saved`
            }}</strong>
            <div v-if="comparable" class="muted num">
              {{ bytes(totals.before) }} to {{ bytes(totals.after) }}, {{ change(totals.before, totals.after).toLowerCase() }}
            </div>
            <div v-else class="muted num">{{ plural(outputs.length, 'file') }}, {{ bytes(totals.after) }}</div>
          </div>
        </div>
        <slot name="review" :outputs="outputs" />
        <ul class="outs scroll">
          <li v-for="o in outputs" :key="o.handle">
            <div class="grow">
              <div class="clip" :title="o.name">{{ o.name }}</div>
              <div class="muted num small">
                {{ bytes(o.facts.bytes) }}<template v-if="o.facts.width">, {{ o.facts.width }} × {{ o.facts.height }}</template
                ><template v-if="o.facts.pages">, {{ plural(o.facts.pages, 'page') }}</template>
              </div>
            </div>
            <button
              v-if="/\.(pdf|jpe?g|png|webp|avif|tiff?|bmp|gif)$/i.test(o.name)"
              type="button"
              class="icon-btn"
              title="Open here"
              :aria-label="`Open ${o.name} here`"
              @click="openHere(o.handle)"
            >
              <AppIcon name="open" :size="18" />
            </button>
            <button
              v-if="o.saved"
              type="button"
              class="icon-btn"
              title="Show in folder"
              :aria-label="`Show ${o.name} in its folder`"
              @click="run(call('revealOutput', { handle: o.handle }))"
            >
              <AppIcon name="folder" :size="18" />
            </button>
          </li>
        </ul>
        <button v-if="drafts.length" type="button" class="btn primary big wide" :disabled="saving" @click="save">
          <AppIcon name="save" />{{ drafts.length === 1 ? 'Save as…' : `Save ${drafts.length} files…` }}
        </button>
        <button v-if="outputs.length > 1" type="button" class="btn wide" :disabled="saving" @click="zip">
          Save as one ZIP file…
        </button>
        <button
          v-if="!drafts.length && outputs.length === 1"
          type="button"
          class="btn wide"
          @click="run(call('openOutput', { handle: outputs[0]!.handle }))"
        >
          Open with default app
        </button>
      </template>
      <div v-if="warnings.length" class="note warn">
        <AppIcon name="info" :size="18" />
        <ul>
          <li v-for="w in warnings" :key="w">{{ w }}</li>
        </ul>
      </div>
      <div v-for="(f, i) in failures.slice(0, 4)" :key="i" class="note bad" role="alert">
        <AppIcon name="warning" :size="18" />
        <div>
          <strong>{{ items.length > 1 ? `${f.name}: ` : '' }}{{ f.error ? explain(f.error).title : 'Failed' }}</strong
          ><br />{{ f.error ? explain(f.error).next : '' }}
        </div>
      </div>
      <p v-if="failures.length > 4" class="muted">{{ plural(failures.length - 4, 'more file') }} failed.</p>
      <p v-if="s.state === 'cancelled'" class="muted">Cancelled. Nothing else was saved.</p>
      <div class="row">
        <button v-if="failures.length && items.length > 1" type="button" class="btn grow" @click="retry">
          Try failed files again</button
        ><button type="button" class="btn quiet grow" @click="emit('again')">
          {{ outputs.length ? 'Change settings' : 'Back to settings' }}
        </button>
      </div>
    </template>
  </section>
</template>
<style scoped>
.result {
  display: grid;
  gap: 14px;
  align-content: start;
  min-width: 0;
}
.head {
  display: flex;
  gap: 12px;
  align-items: center;
}
.tick {
  display: grid;
  place-items: center;
  width: 34px;
  height: 34px;
  border-radius: 50%;
  background: var(--tint);
  color: var(--tint-ink);
  flex: none;
}
.outs {
  max-height: 240px;
  margin: 0 -6px;
}
.outs li {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 6px;
  border-radius: var(--r);
}
.outs li:hover {
  background: var(--sunken);
}
.small {
  font-size: 12.5px;
}
.note ul {
  display: grid;
  gap: 4px;
}
</style>
