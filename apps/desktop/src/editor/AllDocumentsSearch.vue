<script setup lang="ts">
/** Find in the open PDFs without keeping an index beyond the session. */
import { computed, inject, nextTick, onUnmounted, ref, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import { editors } from '@/lib/carry';
import { editorKey } from '@/lib/editor';
import { asError } from '@/lib/bridge';
import { activeId, tabs } from '@/lib/store';
type Result = { tab: string; name: string; page: number; context: string; areas: Area[] };
const current = inject(editorKey)!;
const query = ref(''),
  scope = ref<'all' | 'doc'>('all'),
  busy = ref(false),
  results = ref<Result[]>([]),
  failed = ref<string[]>([]),
  at = ref(0),
  message = ref('');
const docs = computed(() => tabs.filter((t): t is Extract<typeof t, { kind: 'document' }> => t.kind === 'document'));
const grouped = computed(() => {
  const map = new Map<string, { tab: string; name: string; pages: Map<number, Result[]> }>();
  for (const r of results.value) {
    const g = map.get(r.tab) ?? { tab: r.tab, name: r.name, pages: new Map<number, Result[]>() };
    const p = g.pages.get(r.page) ?? [];
    p.push(r);
    g.pages.set(r.page, p);
    map.set(r.tab, g);
  }
  return [...map.values()].map((g) => ({
    ...g,
    pages: [...g.pages.entries()].sort((a, b) => a[0] - b[0]).map(([page, list]) => ({ page, list })),
  }));
});
const flat = computed(() => grouped.value.flatMap((g) => g.pages.flatMap((p) => p.list)));
let seq = 0;
async function run() {
  const text = query.value.trim();
  const mine = ++seq;
  failed.value = [];
  message.value = '';
  if (!text) {
    results.value = [];
    busy.value = false;
    return;
  }
  const chosen = scope.value === 'doc' ? docs.value.filter((t) => t.id === current.tab.id) : docs.value;
  if (!chosen.length) {
    results.value = [];
    message.value = 'No PDFs are open.';
    return;
  }
  busy.value = true;
  try {
    const lists = await Promise.all(
      chosen.map(async (t) => {
        try {
          const found = await call('search', { session: t.session.session, text, matchCase: false, wholeWord: false });
          return found.map((h) => ({ tab: t.id, name: t.title, page: h.page, context: h.context, areas: h.areas }));
        } catch (e) {
          const why = asError(e);
          if (mine === seq)
            failed.value = [...failed.value, `${t.title}: ${why.code === 'damaged' ? 'can’t be searched' : why.code}`];
          return [] as Result[];
        }
      }),
    );
    if (mine !== seq) return;
    results.value = lists.flat();
    at.value = 0;
    if (!results.value.length) message.value = 'No matches in the chosen documents.';
  } finally {
    if (mine === seq) busy.value = false;
  }
}
watch([query, scope], () => void run());
watch(
  () => docs.value.map((d) => d.id).join(','),
  () => {
    const live = new Set(docs.value.map((d) => d.id));
    results.value = results.value.filter((r) => live.has(r.tab));
  },
);
function pick(r: Result) {
  activeId.value = r.tab;
  void nextTick(() => {
    const ed = editors.get(r.tab);
    ed?.goTo?.(r.page, Math.max(0, (r.areas[0]?.y ?? 0) - 120));
  });
}
function key(e: KeyboardEvent) {
  if (!flat.value.length) return;
  if (e.key === 'ArrowDown') {
    e.preventDefault();
    at.value = Math.min(flat.value.length - 1, at.value + 1);
  } else if (e.key === 'ArrowUp') {
    e.preventDefault();
    at.value = Math.max(0, at.value - 1);
  } else if (e.key === 'Enter') {
    e.preventDefault();
    const r = flat.value[at.value];
    if (r) pick(r);
  }
}
onUnmounted(() => {
  seq++;
  results.value = [];
});
</script>
<template>
  <section class="all stack" aria-label="Find in open PDFs">
    <div class="row">
      <h3 class="grow">Find in open PDFs</h3>
      <select v-model="scope" class="select mini" aria-label="Search scope">
        <option value="all">All open</option>
        <option value="doc">This PDF</option>
      </select>
    </div>
    <div class="row search-row">
      <AppIcon name="search" :size="16" />
      <input
        v-model="query"
        class="input"
        type="search"
        placeholder="Search open documents"
        aria-label="Find in open PDFs"
        @keydown="key"
      />
    </div>
    <p v-if="busy" class="hint" role="status">Searching…</p>
    <p v-else-if="message" class="hint" role="status">{{ message }}</p>
    <p v-for="f in failed" :key="f" class="hint" role="status">{{ f }}</p>
    <div v-if="grouped.length" class="results scroll" role="listbox" aria-label="Open document results">
      <section v-for="g in grouped" :key="g.tab">
        <h4>{{ g.name }}</h4>
        <div v-for="p in g.pages" :key="p.page">
          <span class="page-label">Page {{ p.page + 1 }}</span>
          <button
            v-for="r in p.list"
            :key="`${r.page}-${r.context}-${flat.indexOf(r)}`"
            type="button"
            role="option"
            :aria-selected="flat[at] === r"
            :class="{ on: flat[at] === r }"
            @click="pick(r)"
          >
            <span class="clip">{{ r.context }}</span>
          </button>
        </div>
      </section>
    </div>
    <p class="hint">
      Results last only while the documents are open. Scanned pages need text recognition before they can be found.
    </p>
  </section>
</template>
<style scoped>
.all {
  gap: 9px;
}
.all h3 {
  font-size: 13.5px;
}
.mini {
  width: auto;
  min-height: 28px;
  padding: 2px 26px 2px 8px;
  font-size: 12.5px;
  background-position:
    calc(100% - 14px) 12px,
    calc(100% - 9px) 12px;
}
.search-row {
  gap: 7px;
  padding: 0 9px;
  border: 1px solid var(--line-strong);
  border-radius: var(--r);
  background: var(--panel);
}
.search-row svg {
  flex: none;
  color: var(--faint);
}
.search-row .input {
  border: 0;
  padding-left: 0;
  box-shadow: none;
  background: transparent;
}
.results {
  max-height: 210px;
  display: grid;
  gap: 8px;
  padding-right: 4px;
}
.results section {
  display: grid;
  gap: 3px;
}
.results h4 {
  margin: 0;
  font-size: 12px;
  font-weight: 600;
  color: var(--muted);
}
.page-label {
  display: block;
  padding: 2px 0;
  font-size: 11.5px;
  color: var(--faint);
}
.results button {
  display: block;
  width: 100%;
  padding: 4px 7px;
  border-radius: 7px;
  text-align: left;
  font-size: 12.5px;
}
.results button:hover,
.results button.on {
  background: var(--tint);
  color: var(--tint-ink);
}
</style>
