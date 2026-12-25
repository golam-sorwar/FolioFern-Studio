<script setup lang="ts">
/** Shows what a PDF holds besides its pages, removes what is chosen, and looks again at the finished copy. */
import { computed, ref, watch } from 'vue';
import type { CleanPart } from '@/bindings/CleanPart';
import type { HiddenItem } from '@/bindings/HiddenItem';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AppIcon from '@/components/AppIcon.vue';
import FileList from '@/components/FileList.vue';
import ResultPanel from '@/components/ResultPanel.vue';
import ToolShell from '@/components/ToolShell.vue';
import { call } from '@/lib/bridge';
import { plural } from '@/lib/format';
import { useJob } from '@/lib/job';
import { always, parts, suggested, whereabouts } from '@/lib/sharing';
import { openTool, report } from '@/lib/store';
const props = defineProps<{ id: string; files: OpenedFile[] }>();
const files = ref<OpenedFile[]>(props.files.slice(0, 1)),
  found = ref<HiddenItem[] | null>(null),
  left = ref<HiddenItem[] | null>(null),
  chosen = ref<CleanPart[]>([]),
  busy = ref(false);
const { job, starting, outputs, run, again } = useJob(props.id);
const file = computed(() => files.value.find((f) => f.handle && !f.error));
let turn = 0;
watch(
  file,
  async (f) => {
    const mine = ++turn;
    again();
    found.value = left.value = null;
    busy.value = !!f;
    if (!f) return;
    try {
      const r = await call('hidden', { handle: f.handle });
      if (mine !== turn) return;
      found.value = r;
      chosen.value = suggested(r);
    } catch (e) {
      if (mine === turn) report(e);
    } finally {
      if (mine === turn) busy.value = false;
    }
  },
  { immediate: true },
);
// The finished copy is read again from its bytes, as if it came from someone else.
watch(
  () => outputs.value[0]?.handle,
  async (h) => {
    left.value = null;
    if (!h) return;
    try {
      left.value = await call('hidden', { handle: h });
    } catch (e) {
      report(e);
    }
  },
);
const gone = computed(() => found.value?.filter((f) => !left.value?.some((l) => l.part === f.part)) ?? []);
const covered = computed(() => found.value?.some((f) => f.part === 'covered'));
const verdict = computed(() =>
  !left.value
    ? { tone: 'wait' as const, title: 'Looking at the copy again…', text: '' }
    : left.value.length
      ? { tone: 'warn' as const, title: 'Cleaned, with something left', text: 'See below what is still inside.' }
      : { tone: 'good' as const, title: 'Nothing hidden was found by this check', text: 'The finished copy was checked again.' },
);
function clean() {
  const f = file.value;
  if (f) void run([f], [{ op: 'sanitise', parts: [...new Set([...chosen.value, ...always])] }], '{stem}-clean.pdf');
}
</script>
<template>
  <ToolShell title="Clean before sharing" summary="Find and remove what a PDF holds besides its pages">
    <FileList v-model="files" :kinds="['pdf']" />
    <p v-if="busy" class="muted" role="status">Looking inside…</p>
    <section v-else-if="found" class="found scroll" aria-label="Found in this file">
      <h2>
        {{ found.length ? `${plural(found.length, 'kind')} of hidden content found` : 'Nothing hidden was found by this check' }}
      </h2>
      <p v-if="!found.length" class="muted">
        Review visible content before sharing. A new copy leaves out earlier versions and unused data.
      </p>
      <ul>
        <li v-for="i in found" :key="i.part">
          <label v-if="i.removable" class="item"
            ><input v-if="always.includes(i.part)" type="checkbox" checked disabled /><input
              v-else
              v-model="chosen"
              type="checkbox"
              :value="i.part"
              :disabled="!!job"
            /><span class="grow"
              ><strong>{{ parts[i.part].name }}</strong
              ><span v-if="always.includes(i.part)" class="badge">Always removed</span
              ><span class="muted">{{ parts[i.part].about }}</span
              ><span v-if="whereabouts(i)" class="hint selectable">{{ whereabouts(i) }}</span></span
            ></label
          >
          <div v-else class="item">
            <AppIcon name="warning" :size="18" class="alarm" />
            <span class="grow"
              ><strong>{{ parts[i.part].name }}</strong
              ><span class="badge warn">Not removed here</span><span class="muted">{{ parts[i.part].about }}</span
              ><span v-if="whereabouts(i)" class="hint selectable">{{ whereabouts(i) }}</span
              ><button type="button" class="link" @click="openTool('redact', files)">Remove it with Redact</button></span
            >
          </div>
        </li>
      </ul>
    </section>
    <template #side>
      <ResultPanel v-if="job" :job="job" :verdict="verdict" @again="again">
        <template v-if="left" #review>
          <div v-if="gone.length">
            <h3>Removed</h3>
            <ul class="short">
              <li v-for="i in gone" :key="i.part"><AppIcon name="check" :size="16" />{{ parts[i.part].name }}</li>
            </ul>
          </div>
          <div v-if="left.length">
            <h3>Still inside</h3>
            <ul class="short">
              <li v-for="i in left" :key="i.part"><AppIcon name="info" :size="16" />{{ parts[i.part].name }}</li>
            </ul>
          </div>
        </template>
      </ResultPanel>
      <form v-else class="stack form" @submit.prevent="clean">
        <h2>Two different things</h2>
        <p class="muted">Cleaning removes data for good. What people see on the pages stays the same.</p>
        <div class="note" :class="{ warn: covered }">
          <AppIcon name="redact" :size="18" /><span
            >A box or crop only hides what is under it. To remove words from a page, use Redact.</span
          >
        </div>
        <button type="submit" class="btn primary big wide" :disabled="!found || starting">Make a clean copy</button>
        <p class="hint centre">
          {{ file ? 'The copy is checked again. Your original stays unchanged.' : 'Add a file to begin' }}
        </p>
      </form>
    </template>
  </ToolShell>
</template>
<style scoped>
.found {
  display: grid;
  gap: 12px;
  align-content: start;
  min-height: 0;
}
ul {
  display: grid;
  gap: 8px;
}
.item {
  display: flex;
  gap: 12px;
  align-items: flex-start;
  padding: 12px 14px;
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--panel);
}
.item input {
  margin-top: 3px;
}
.item > .grow {
  display: grid;
  gap: 2px;
  grid-template-columns: minmax(0, 1fr) auto;
  font-size: 13.5px;
  overflow-wrap: anywhere;
}
.item > .grow > :not(strong, .badge) {
  grid-column: 1 / -1;
}
.link {
  justify-self: start;
}
.alarm {
  color: var(--warn);
  flex: none;
}
.form {
  gap: 16px;
}
.centre {
  text-align: center;
}
.short {
  gap: 4px;
  margin-top: 6px;
  font-size: 13.5px;
}
.short li {
  display: flex;
  gap: 8px;
  align-items: center;
}
</style>
