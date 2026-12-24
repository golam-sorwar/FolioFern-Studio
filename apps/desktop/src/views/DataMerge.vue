<script setup lang="ts">
/** One finished form for every row of a data file, with the fit of columns, names and gaps shown first. */
import { computed, ref, watch } from 'vue';
import type { DataPreview } from '@/bindings/DataPreview';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AppIcon from '@/components/AppIcon.vue';
import FileList from '@/components/FileList.vue';
import ResultPanel from '@/components/ResultPanel.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import ToolShell from '@/components/ToolShell.vue';
import { asError, call } from '@/lib/bridge';
import { pageRuns } from '@/lib/findings';
import { explain, plural } from '@/lib/format';
import { useJob } from '@/lib/job';
import { report, unsaved } from '@/lib/store';
const props = defineProps<{ id: string; files: OpenedFile[] }>();
const files = ref<OpenedFile[]>(props.files.slice(0, 1)),
  data = ref<OpenedFile | null>(null),
  map = ref<Record<string, string>>({}),
  name = ref(''),
  sheet = ref<string | null>(null),
  lock = ref(false),
  view = ref<DataPreview | null>(null),
  problem = ref('');
const { job, starting, outputs, run, again } = useJob(props.id);
// Columns matched by hand are lost with the tab until copies were made from them.
unsaved.set(props.id, () =>
  job.value ? outputs.value.some((o) => !o.saved) : !!data.value && (uses.value.length > 0 || !!name.value.trim()),
);
const COLUMN_PAGE = 50;
const page = ref(0);
const form = computed(() => files.value.find((f) => f.handle && !f.error));
const uses = computed(() => Object.entries(map.value).map(([column, field]) => ({ column, field })));
const columnPages = computed(() => {
  const all = view.value?.columns ?? [];
  const pages = Math.max(1, Math.ceil(all.length / COLUMN_PAGE));
  const current = Math.min(page.value, pages - 1);
  const start = current * COLUMN_PAGE;
  return { rows: all.slice(start, start + COLUMN_PAGE), current, pages, start, end: Math.min(all.length, start + COLUMN_PAGE) };
});
async function pick() {
  try {
    const f = (await call('pickFiles', { many: false, kinds: ['document', 'file'] }))[0];
    if (!f) return;
    data.value = f;
    map.value = {};
    sheet.value = null;
    name.value = '';
  } catch (e) {
    report(e);
  }
}
let turn = 0,
  wait = 0,
  active = false,
  queued = false;
async function requestPreview() {
  if (active) {
    queued = true;
    return;
  }
  const mine = turn;
  if (!form.value || !data.value) {
    view.value = null;
    problem.value = '';
    return;
  }
  active = true;
  queued = false;
  try {
    const r = await call('previewData', {
      form: form.value.handle,
      data: data.value.handle,
      map: uses.value,
      nameBy: name.value.trim() || undefined,
      sheet: sheet.value ?? undefined,
    });
    if (mine !== turn) return;
    view.value = r;
    problem.value = '';
  } catch (e) {
    if (mine !== turn) return;
    problem.value = explain(asError(e)).title;
  } finally {
    active = false;
    if (queued || mine !== turn) {
      queued = false;
      wait = window.setTimeout(() => {
        wait = 0;
        void requestPreview();
      }, 120);
    }
  }
}
watch([form, data, map, name, sheet], () => {
  turn++;
  clearTimeout(wait);
  if (!form.value || !data.value) {
    view.value = null;
    problem.value = '';
    return;
  }
  wait = window.setTimeout(() => {
    wait = 0;
    void requestPreview();
  }, 200);
});
watch([form, data], () => {
  page.value = 0;
  again();
});
const rows = (v: number[]) => `${v.length === 1 ? 'Row' : 'Rows'} ${pageRuns(v.map((n) => n - 1))}`;
const issues = computed(() => {
  const v = view.value;
  if (!v) return [];
  const all: [boolean, string, string][] = [
    [
      true,
      v.refused.length ? `${plural(v.refused.length, 'row')} can’t be used` : '',
      v.refused
        .slice(0, 5)
        .map((r) => `Row ${r[0]}: ${r[1]}`)
        .join('. '),
    ],
    [false, v.missing.length ? 'A required answer is missing' : '', rows(v.missing)],
    [false, v.sameName.length ? 'File names appear twice, so a number is added' : '', rows(v.sameName)],
    [false, v.noName.length ? 'No value for the file name, so a number is used' : '', rows(v.noName)],
    [false, v.sameRow.length ? 'Rows repeat an earlier one' : '', rows(v.sameRow)],
    [false, v.unfilled.length ? 'Fields that no column fills' : '', v.unfilled.join(', ')],
  ];
  return all.filter((i) => i[1]);
});
const matched = computed(() => view.value?.columns.some((c) => c.field));
function fill() {
  if (!form.value || !data.value) return;
  void run(
    [form.value, data.value],
    [
      {
        op: 'fill-from-data',
        input: 1,
        nameBy: name.value.trim() || undefined,
        flatten: lock.value,
        map: uses.value,
        sheet: sheet.value ?? undefined,
      },
    ],
    '{stem}-filled.pdf',
  );
}
</script>
<template>
  <ToolShell title="Fill many copies of a form" summary="One finished form for every row of a spreadsheet">
    <FileList v-model="files" :kinds="['pdf']" />
    <section v-if="view && !problem" class="plan scroll" aria-label="How the data fits">
      <h2>{{ plural(view.rows, 'row') }}, {{ plural(view.rows, 'copy', 'copies') }}</h2>
      <div v-if="columnPages.pages > 1" class="row between pager">
        <span class="hint">Columns {{ columnPages.start + 1 }}–{{ columnPages.end }} of {{ view.columns.length }}</span>
        <div class="row">
          <button type="button" class="btn quiet" :disabled="columnPages.current === 0" @click="page = columnPages.current - 1">
            Previous columns
          </button>
          <button
            type="button"
            class="btn quiet"
            :disabled="columnPages.current >= columnPages.pages - 1"
            @click="page = columnPages.current + 1"
          >
            Next columns
          </button>
        </div>
      </div>
      <table>
        <thead>
          <tr>
            <th scope="col">Column</th>
            <th scope="col">First value</th>
            <th scope="col">Fills this field</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="c in columnPages.rows" :key="c.name">
            <th scope="row">
              {{ c.name }}<span v-if="c.empty" class="hint">{{ c.empty.toLocaleString() }} empty</span>
            </th>
            <td class="muted">{{ c.sample }}</td>
            <td>
              <select
                class="select"
                :aria-label="`Field for ${c.name}`"
                :value="c.field ?? ''"
                :disabled="!!job"
                @change="map = { ...map, [c.name]: ($event.target as HTMLSelectElement).value }"
              >
                <option value="">Not used</option>
                <option v-for="f in view.fields" :key="f" :value="f">{{ f }}</option>
              </select>
            </td>
          </tr>
        </tbody>
      </table>
      <ul v-if="issues.length" class="issues">
        <li v-for="[bad, title, text] in issues" :key="title" :class="{ bad }">
          <AppIcon :name="bad ? 'warning' : 'info'" :size="17" /><span
            ><strong>{{ title }}</strong
            ><span class="muted">{{ text }}</span></span
          >
        </li>
      </ul>
      <p v-if="view.rows > 1" class="hint">
        File names end with: {{ view.names.slice(0, 6).join(', ') }}{{ view.rows > 6 ? ' …' : '' }}
      </p>
    </section>
    <template #side>
      <ResultPanel v-if="job" :job="job" @again="again" />
      <form v-else class="stack form" @submit.prevent="fill">
        <div class="field">
          <span class="label">Data file</span
          ><button type="button" class="btn wide" @click="pick">
            <AppIcon name="open" :size="18" /><span class="clip">{{ data?.name ?? 'Choose…' }}</span></button
          ><span class="hint">Excel (XLSX), CSV, JSON or XFDF. The first row holds the headings.</span>
        </div>
        <label v-if="view && view.sheets.length > 1" class="field"
          ><span class="label">Sheet</span
          ><select class="select" :value="view.sheet ?? ''" @change="sheet = ($event.target as HTMLSelectElement).value">
            <option v-for="s in view.sheets" :key="s">{{ s }}</option>
          </select></label
        >
        <label class="field"
          ><span class="label">Name files after this column</span
          ><input v-model="name" class="input" list="merge-columns" placeholder="Numbers, if left empty" /><span class="hint"
            >Or combine columns, as in {surname}-{city}</span
          ></label
        >
        <datalist id="merge-columns"><option v-for="c in view?.columns ?? []" :key="c.name" :value="c.name" /></datalist>
        <ToggleSwitch v-model="lock" label="Lock the answers" hint="Turns fields into plain text" />
        <div v-if="problem" class="note bad" role="alert"><AppIcon name="warning" :size="18" />{{ problem }}</div>
        <div v-else-if="view && !matched" class="note warn">
          <AppIcon name="warning" :size="18" />No column fits a field yet. Choose a field for at least one of them.
        </div>
        <button
          type="submit"
          class="btn primary big wide"
          :disabled="starting || !view || !!problem || !matched || view.refused.length > 0"
        >
          Fill forms
        </button>
        <p class="hint centre">
          {{ !form ? 'Add a form to begin' : !data ? 'Choose the data file' : 'Your originals stay unchanged.' }}
        </p>
      </form>
    </template>
  </ToolShell>
</template>
<style scoped>
.plan {
  display: grid;
  gap: 14px;
  align-content: start;
  min-height: 0;
  flex: 1 1 auto;
  min-width: 0;
}
.pager {
  gap: 10px;
  flex-wrap: wrap;
}
table {
  width: 100%;
  border-collapse: collapse;
  font-size: 13.5px;
}
th,
td {
  text-align: left;
  padding: 6px 12px 6px 0;
  border-bottom: 1px solid var(--line);
  overflow-wrap: anywhere;
  font-weight: 400;
}
thead th {
  color: var(--muted);
  font-size: 12.5px;
}
tbody th {
  font-weight: 550;
}
tbody th .hint {
  display: block;
}
td .select {
  width: 100%;
  min-width: 130px;
}
.issues {
  display: grid;
  gap: 10px;
  font-size: 13.5px;
}
.issues li {
  display: flex;
  gap: 10px;
}
.issues li > span {
  display: grid;
  overflow-wrap: anywhere;
}
.issues .bad svg {
  color: var(--danger);
}
.form {
  gap: 16px;
}
.centre {
  text-align: center;
}
</style>
