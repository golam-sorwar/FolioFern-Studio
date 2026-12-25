<script setup lang="ts">
/** Copies files to another folder or drive. A file counts only after its copy was read back and compared. */
import { computed, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue';
import type { Conflict } from '@/bindings/Conflict';
import type { Grant } from '@/bindings/Grant';
import type { ListFormat } from '@/bindings/ListFormat';
import type { TransferPlan } from '@/bindings/TransferPlan';
import type { TransferRow } from '@/bindings/TransferRow';
import AppIcon from '@/components/AppIcon.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import ToolShell from '@/components/ToolShell.vue';
import { call } from '@/lib/bridge';
import { bytes, explain, plural } from '@/lib/format';
import { notify, report, tabs } from '@/lib/store';
import { fileState, leftOutWhy, moving, outcome, over, progress, refreshTransfers, stateName, transfers } from '@/lib/transfers';
const props = defineProps<{ id: string }>();
const tab = computed(() => tabs.find((t) => t.id === props.id));
/** The transfer this tab shows. The tab remembers it, so the list of jobs can find it again. */
const id = computed({
  get: () => (tab.value?.kind === 'tool' ? String(tab.value.values?.transfer ?? '') : ''),
  set: (v) => {
    if (tab.value?.kind !== 'tool') return;
    tab.value.values = v ? { transfer: v } : {};
    tab.value.title = 'Copy files safely';
  },
});
const now = computed(() => transfers.get(id.value));

const from = shallowRef<Grant | null>(null),
  to = shallowRef<Grant | null>(null),
  plan = shallowRef<TransferPlan | null>(null),
  conflict = ref<Conflict>('number'),
  remove = ref(false),
  hidden = ref(false),
  busy = ref(false),
  starting = ref(false),
  picking = ref(false),
  confirmed = ref(false),
  conflictLimit = ref(200);
const locked = computed(() => starting.value || picking.value || !!id.value);
const request = computed(() =>
  from.value && to.value
    ? { from: from.value.grant, to: to.value.grant, conflict: conflict.value, remove: remove.value, hidden: hidden.value }
    : null,
);
async function pick(what: 'folder' | 'files' | 'to') {
  if (locked.value) return;
  picking.value = true;
  try {
    const g = what === 'to' ? await call('pickFolder') : await call('pickTransfer', { folder: what === 'folder' });
    if (g) (what === 'to' ? to : from).value = g;
  } catch (e) {
    report(e);
  } finally {
    picking.value = false;
  }
}
let asked = 0;
async function reviewPlan() {
  const r = request.value;
  confirmed.value = false;
  conflictLimit.value = 200;
  const n = ++asked;
  plan.value = null;
  busy.value = !!r;
  if (!r) return;
  try {
    const p = await call('planTransfer', { request: r });
    if (n === asked) plan.value = p;
  } catch (e) {
    if (n === asked) report(e);
  } finally {
    if (n === asked) busy.value = false;
  }
}
watch(request, reviewPlan, { flush: 'sync' });
const short = computed(() => !!plan.value && plan.value.free !== null && plan.value.needed > plan.value.free);
const mayStart = computed(() => {
  const p = plan.value;
  if (!p?.files || locked.value || short.value || busy.value || !request.value) return false;
  return conflict.value !== 'replace' || (!!p.review && (!p.conflicts.length || confirmed.value));
});
async function begin() {
  const r = request.value;
  const reviewed = plan.value;
  if (!r || !reviewed || !mayStart.value) return;
  starting.value = true;
  confirmed.value = false;
  try {
    id.value = await call('startTransfer', { request: { ...r, review: reviewed.review ?? undefined } });
    plan.value = null;
    // A failed refresh must never resubmit a transfer that was accepted.
    await refreshTransfers().catch(report);
  } catch (e) {
    report(e);
    await reviewPlan();
  } finally {
    starting.value = false;
  }
}

const PAGE = 200;
const rows = shallowRef<TransferRow[]>([]),
  only = ref(false),
  wanted = ref(PAGE);
async function load() {
  if (!id.value) return;
  const r = await call('transferRows', { id: id.value, from: 0, count: wanted.value, only: only.value }).catch(() => []);
  rows.value = r;
}
watch([id, only], () => {
  wanted.value = PAGE;
  void load();
});
watch(() => now.value?.state, load);
const count = computed(() => (only.value ? rows.value.length : (now.value?.files ?? 0)));
const more = computed(() => (only.value ? rows.value.length === wanted.value : rows.value.length < count.value));
async function further() {
  // The engine answers with at most a thousand files; the report names all.
  wanted.value = Math.min(1000, wanted.value + PAGE);
  await load();
}
let beat = 0;
onMounted(() => {
  void load();
  beat = window.setInterval(() => {
    if (now.value?.state === 'running') void load();
  }, 1000);
});
onUnmounted(() => clearInterval(beat));

const act = (p: Promise<unknown>) => p.catch(report);
async function save(format: ListFormat) {
  try {
    if (await call('saveTransferReport', { id: id.value, format }))
      notify('List saved', 'It names files, sizes and digests, and neither this computer nor its folders.');
  } catch (e) {
    report(e);
  }
}
const format = ref<ListFormat>('csv');
function again() {
  void act(call('forgetTransfer', { id: id.value }));
  transfers.delete(id.value);
  id.value = '';
  rows.value = [];
  only.value = false;
  from.value = null;
  remove.value = false;
}
const text = (r: TransferRow) =>
  r.error
    ? `${fileState[r.state]}. ${explain(r.error).title}`
    : r.saved
      ? `${fileState[r.state]} as ${r.saved}`
      : fileState[r.state];
</script>
<template>
  <ToolShell
    title="Copy files safely"
    summary="Copies to another folder, stick or card. Each copy is read back and compared before it counts."
  >
    <template v-if="!now">
      <div class="ends">
        <section aria-labelledby="t-from">
          <h2 id="t-from">From</h2>
          <p v-if="from" class="clip picked"><AppIcon :name="from.folder ? 'folder' : 'copy'" :size="20" />{{ from.name }}</p>
          <p v-else class="muted">Files stay where they are unless you choose to move them.</p>
          <div class="row wrap">
            <button type="button" class="btn" :disabled="locked" @click="pick('folder')">Choose a folder or drive</button
            ><button type="button" class="btn" :disabled="locked" @click="pick('files')">Choose files</button>
          </div>
        </section>
        <section aria-labelledby="t-to">
          <h2 id="t-to">To</h2>
          <p v-if="to" class="clip picked"><AppIcon name="folder" :size="20" />{{ to.name }}</p>
          <p v-else class="muted">A folder gets its own place inside the destination.</p>
          <div class="row">
            <button type="button" class="btn" :disabled="locked" @click="pick('to')">Choose the destination</button>
          </div>
        </section>
      </div>
      <p v-if="starting" role="status">Checking files before starting…</p>
      <button v-else-if="id" class="btn" type="button" @click="act(refreshTransfers())">Refresh transfer status</button>
      <p v-else-if="busy" class="muted" role="status">Looking through the files</p>
      <div v-else-if="plan" class="stack" role="status">
        <p>
          <strong>{{ plural(plan.files, 'file') }}, {{ bytes(plan.bytes) }}.</strong>
          {{ plan.free === null ? '' : `${bytes(plan.free)} free at the destination.` }}
        </p>
        <p v-if="plan.present" class="muted">
          {{ plural(plan.present, 'file seems', 'files seem') }} to be there already. Their content is compared, and equal files
          aren’t copied again.{{ remove ? ' Their originals stay.' : '' }}
        </p>
        <p v-if="plan.taken" class="muted">
          {{ plural(plan.taken, 'name is', 'names are') }} taken by a different file at the destination.
        </p>
        <template v-if="plan.conflicts.length">
          <p>
            {{ plural(plan.conflicts.length, 'file') }} at the destination{{ conflict === 'replace' ? ' may be replaced' : '' }}.
          </p>
          <ul class="out" tabindex="0" aria-label="Files at the destination">
            <li v-for="name in plan.conflicts.slice(0, conflictLimit)" :key="name" class="name">{{ name }}</li>
          </ul>
          <button v-if="plan.conflicts.length > conflictLimit" type="button" class="link" @click="conflictLimit += PAGE">
            Show more ({{ plan.conflicts.length - conflictLimit }} remaining)
          </button>
        </template>
        <p v-if="short" class="note bad">
          <AppIcon name="warning" :size="18" />There isn’t enough space: {{ bytes(plan.needed) }} is needed.
        </p>
        <details v-if="plan.leftOutCount">
          <summary>{{ plural(plan.leftOutCount, 'entry', 'entries') }} left out</summary>
          <ul class="out">
            <li v-for="l in plan.leftOut.slice(0, 200)" :key="l.name">
              {{ l.name }} <span class="muted">{{ leftOutWhy[l.why] }}</span>
            </li>
          </ul>
        </details>
      </div>
      <button v-else-if="request" type="button" class="btn" :disabled="locked" @click="reviewPlan">
        Check the folders again
      </button>
    </template>
    <template v-else>
      <div class="row head">
        <span class="grow muted">{{ now.from }} to {{ now.to }}</span>
        <SegmentedControl
          :model-value="only ? 'only' : 'all'"
          label="Files shown"
          :options="[
            { value: 'all', label: 'All' },
            { value: 'only', label: 'To look at' },
          ]"
          @update:model-value="only = $event === 'only'"
        />
      </div>
      <div class="table scroll" tabindex="0" role="region" aria-label="Files">
        <table>
          <thead>
            <tr>
              <th scope="col">File</th>
              <th scope="col">Size</th>
              <th scope="col">State</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="r in rows" :key="r.name">
              <td class="name" :title="r.digest ? `SHA-256 ${r.digest}` : undefined">{{ r.name }}</td>
              <td class="num">{{ bytes(r.bytes) }}</td>
              <td :class="{ bad: r.state === 'failed' }">{{ text(r) }}</td>
            </tr>
          </tbody>
        </table>
        <p v-if="!rows.length" class="muted none">{{ only ? 'Nothing needs your attention.' : 'No files.' }}</p>
        <button v-else-if="more && wanted < 1000" type="button" class="link" @click="further">Show more</button>
        <p v-else-if="more" class="muted none">The first 1,000 files are shown. The saved list has all of them.</p>
      </div>
    </template>
    <template #side>
      <div v-if="!now" class="stack side">
        <div class="field">
          <label class="label" for="t-taken">When a name is taken</label>
          <select id="t-taken" v-model="conflict" :disabled="locked" class="select">
            <option value="number">Keep both</option>
            <option value="skip">Skip the file</option>
            <option value="replace">Replace the file there</option>
          </select>
          <span v-if="conflict === 'replace'" class="hint"
            >Different files with the same names will be overwritten, even if they are newer.</span
          >
        </div>
        <ToggleSwitch
          v-model="remove"
          :disabled="locked"
          label="Move instead of copy"
          hint="Removes each original after its copy was compared and the original was read once more. Files with tags or other details that can’t be copied keep their original."
        />
        <ToggleSwitch v-model="hidden" :disabled="locked" label="Include hidden files" />
        <p v-if="remove" class="note warn">
          <AppIcon name="warning" :size="18" />Originals are deleted for good, not put in the bin.
        </p>
        <label v-if="conflict === 'replace' && plan?.conflicts.length && !starting">
          <input v-model="confirmed" type="checkbox" :disabled="locked" /> Replace the listed files in {{ to?.name }}. This cannot
          be undone.
        </label>
        <button type="button" class="btn primary wide" :disabled="!mayStart" @click="begin">
          {{ remove ? 'Move' : 'Copy' }}{{ plan?.files ? ` ${plural(plan.files, 'file')}` : '' }}
        </button>
      </div>
      <div v-else class="stack side" role="status">
        <h2>{{ stateName(now) }}</h2>
        <template v-if="!over(now.state)">
          <progress :value="now.copiedBytes" :max="Math.max(1, now.bytes)" aria-label="Progress of the transfer"></progress>
          <p class="muted">{{ progress(now) }}</p>
          <p v-if="now.current && now.state === 'running'" class="clip hint" :title="now.current">{{ now.current }}</p>
        </template>
        <p v-if="now.state === 'paused'" class="hint">
          Goes on with the next byte while QuireHut stays open. After closing the app, the file in progress starts again.
        </p>
        <p
          v-if="over(now.state) || now.state === 'halted'"
          :class="{ note: now.state === 'halted', warn: now.state === 'halted' }"
        >
          <span>{{ outcome(now) }}</span>
        </p>
        <p v-if="now.state === 'completed' && !now.remove" class="hint">
          The originals are still where they were. Eject the drive before you unplug it.
        </p>
      </div>
      <div v-if="now" class="stack side after">
        <template v-if="moving(now.state) && now.state !== 'stopping'">
          <button type="button" class="btn wide" @click="act(call('pauseTransfer', { id, on: now.state !== 'paused' }))">
            {{ now.state === 'paused' ? 'Resume' : 'Pause' }}</button><button
            type="button"
            class="btn wide"
            @click="act(call('cancelTransfer', { id }))"
          >
            Stop
          </button>
        </template>
        <p v-if="now.state === 'halted' || (over(now.state) && now.state !== 'completed')" class="hint">
          Retry leaves conflicting files alone. Start a new transfer to review replacements.
        </p>
        <button
          v-if="now.state === 'halted' || (over(now.state) && now.state !== 'completed')"
          type="button"
          class="btn primary wide"
          @click="act(call('retryTransfer', { id }))"
        >
          {{ now.state === 'failed' ? 'Try failed files again' : 'Go on' }}
        </button>
        <button v-if="now.state === 'halted'" type="button" class="btn wide" @click="act(call('cancelTransfer', { id }))">
          Stop
        </button>
        <template v-if="now.done && !moving(now.state)">
          <div class="field">
            <label class="label" for="t-list">List of what was copied</label>
            <div class="row">
              <select id="t-list" v-model="format" class="select grow">
                <option value="csv">CSV</option>
                <option value="json">JSON</option>
                <option value="markdown">Markdown</option></select
              ><button type="button" class="btn" @click="save(format)">Save</button>
            </div>
          </div>
        </template>
        <button v-if="over(now.state)" type="button" class="btn wide" @click="again">Copy something else</button>
      </div>
    </template>
  </ToolShell>
</template>
<style scoped>
.ends {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
  gap: 14px;
}
.ends section {
  display: grid;
  gap: 10px;
  align-content: start;
  padding: 18px;
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--panel);
  min-width: 0;
}
.picked {
  display: flex;
  gap: 8px;
  align-items: center;
  font-weight: 550;
}
.wrap {
  flex-wrap: wrap;
}
.side {
  gap: 16px;
}
.after {
  margin-top: 16px;
  gap: 8px;
}
progress {
  width: 100%;
  accent-color: var(--action);
}
.out {
  max-height: 180px;
  overflow: auto;
}
.table {
  flex: 1;
  min-height: 0;
  border: 1px solid var(--line);
  border-radius: var(--r-l);
}
table {
  width: 100%;
  border-collapse: collapse;
}
th {
  position: sticky;
  top: 0;
  background: var(--sunken);
  text-align: left;
  font-weight: 550;
}
th,
td {
  padding: 7px 12px;
  border-bottom: 1px solid var(--line);
}
.name {
  overflow-wrap: anywhere;
}
.num {
  white-space: nowrap;
}
.none,
.table > .link {
  padding: 12px;
}
</style>
