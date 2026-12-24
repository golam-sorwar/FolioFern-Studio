<script setup lang="ts">
/** Find and replace in this document: every match is listed with what will happen to it before anything changes. */
import { computed, inject, nextTick, onMounted, ref, useTemplateRef, watch } from 'vue';
import type { Operation } from '@/bindings/Operation';
import type { Replacement } from '@/bindings/Replacement';
import type { TextFit } from '@/bindings/TextFit';
import AppIcon from '@/components/AppIcon.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import { asError, call } from '@/lib/bridge';
import { editorKey } from '@/lib/editor';
import { explain, plural } from '@/lib/format';
import { pageList } from '@/lib/print';
defineEmits<{ close: []; files: [] }>();
const ed = inject(editorKey)!;
const find = ref(''),
  put = ref(''),
  matchCase = ref(false),
  whole = ref(false),
  where = ref<'all' | 'page' | 'some'>('all'),
  range = ref(''),
  fit = ref<TextFit>('wrap'),
  similar = ref(false),
  push = ref(false),
  list = ref<Replacement[] | null>(null),
  left = ref(new Set<number>()),
  problem = ref(''),
  asking = ref(false),
  box = useTemplateRef<HTMLInputElement>('box');
onMounted(() => void nextTick(() => box.value?.focus()));
const pages = computed(() => {
  const n = ed.info.value.pages.length;
  if (where.value === 'page') return String(ed.current.value + 1);
  if (where.value === 'all') return 'all';
  return pageList(range.value, n)?.length ? range.value : null;
});
const op = (): Extract<Operation, { op: 'find-replace' }> => ({
  op: 'find-replace',
  find: find.value,
  replace: put.value,
  pages: pages.value ?? 'all',
  matchCase: matchCase.value,
  wholeWord: whole.value,
  allowSubstitute: similar.value,
  push: push.value,
  fit: fit.value,
  skip: [],
});
// A list only holds for what it was made from.
watch([find, put, matchCase, whole, where, range, fit, similar, push, () => ed.tab.session.version], () => {
  list.value = null;
  left.value = new Set();
  problem.value = '';
});
async function look() {
  if (!find.value || !pages.value || !(await ed.settle())) return;
  asking.value = true;
  problem.value = '';
  try {
    list.value = await call('replacements', { session: ed.id, op: op() });
  } catch (e) {
    const x = asError(e);
    list.value = [];
    problem.value = x.code === 'unsupportedEdit' ? '' : explain(x).title;
  } finally {
    asking.value = false;
  }
}
const said: Record<Replacement['outcome'], string> = {
  replaced: '',
  overlaps: 'Will run into something beside it',
  'similar-font': 'Uses a similar font',
  'left-out': 'Left alone',
  'missing-font': 'Can’t be replaced: its font lacks these characters',
  blocked: 'Can’t be replaced',
};
const can = (r: Replacement) => r.outcome !== 'missing-font' && r.outcome !== 'blocked';
const total = computed(() => {
  const l = list.value ?? [];
  return {
    all: l.length,
    go: l.filter((r, i) => can(r) && !left.value.has(i)).length,
    never: l.filter((r) => !can(r)).length,
    over: l.filter((r, i) => r.outcome === 'overlaps' && !left.value.has(i)).length,
  };
});
function choose(i: number, on: boolean) {
  const s = new Set(left.value);
  if (on) s.delete(i);
  else s.add(i);
  left.value = s;
}
function show(r: Replacement) {
  ed.hits.value = [{ page: r.page, areas: r.areas, context: r.found }];
  ed.hit.value = 0;
  ed.goTo(r.page, Math.max(0, (r.areas[0]?.y ?? 0) - 120));
}
async function replace() {
  const l = list.value;
  if (l && total.value.go) await ed.edit({ ...op(), skip: [...left.value], expect: l.length });
}
</script>
<template>
  <section class="stack" aria-label="Find and replace">
    <div class="head">
      <h3>Find and replace</h3>
      <button
        type="button"
        class="icon-btn"
        aria-label="Close find and replace"
        title="Close find and replace"
        @click="$emit('close')"
      >
        <AppIcon name="close" :size="16" />
      </button>
    </div>
    <form class="stack" @submit.prevent="look">
      <label class="field"><span class="label">Find</span><input ref="box" v-model="find" class="input" /></label>
      <label class="field"
        ><span class="label">Replace with</span><input v-model="put" class="input" placeholder="Leave empty to delete"
      /></label>
      <label class="field"
        ><span class="label">Where</span
        ><select v-model="where" class="input">
          <option value="all">All pages</option>
          <option value="page">Page {{ ed.current.value + 1 }}</option>
          <option value="some">Chosen pages</option>
        </select></label
      >
      <label v-if="where === 'some'" class="field"
        ><span class="label">Pages</span
        ><input v-model="range" class="input" placeholder="1-3, 7" :aria-invalid="!pages || undefined"
      /></label>
      <ToggleSwitch v-model="matchCase" label="Match case" />
      <ToggleSwitch v-model="whole" label="Whole words only" />
      <details class="more">
        <summary>When the new text is longer</summary>
        <select v-model="fit" class="input" aria-label="When the new text is longer">
          <option value="wrap">Continue on a new line</option>
          <option value="hyphenate">Continue on a new line and split long words</option>
          <option value="extend">Make the box wider</option>
          <option value="tighten">Tighten the letters slightly</option>
          <option value="shrink">Make the text smaller</option>
        </select>
        <ToggleSwitch v-model="push" label="Make room below" />
        <ToggleSwitch v-model="similar" label="Allow a similar font" hint="Only for characters the original font lacks" />
      </details>
      <button type="submit" class="btn" :disabled="!find || !pages || asking">
        {{ asking ? 'Looking…' : 'List matches' }}
      </button>
    </form>
    <template v-if="list">
      <p role="status" class="num">
        <template v-if="!list.length">{{ problem || 'No matches in text that can be edited.' }}</template><template v-else
          >{{ plural(total.all, 'match', 'matches') }}. {{ total.go }} will be replaced<template v-if="total.never"
            >, {{ total.never }} can’t be</template
          ><template v-if="total.over">, {{ total.over }} would overlap something</template>.</template
        >
      </p>
      <ol v-if="list.length" class="found scroll">
        <li v-for="(r, i) in list.slice(0, 500)" :key="i" :class="{ off: !can(r) || left.has(i) }">
          <input
            type="checkbox"
            :checked="can(r) && !left.has(i)"
            :disabled="!can(r)"
            :aria-label="`Replace match ${i + 1} on page ${r.page + 1}`"
            @change="choose(i, ($event.target as HTMLInputElement).checked)"
          />
          <button type="button" @click="show(r)">
            <span class="line"
              >{{ r.before }}<del>{{ r.found }}</del
              ><ins v-if="can(r) && !left.has(i)">{{ put }}</ins
              >{{ r.after }}</span
            ><span class="where"
              >Page {{ r.page + 1
              }}<span v-if="said[r.outcome]" :class="can(r) ? 'warn' : 'bad'" :title="r.detail">
                · {{ said[r.outcome] }}</span
              ></span
            >
          </button>
        </li>
      </ol>
      <p v-if="list.length > 500" class="hint">The first 500 are listed. All of them are replaced.</p>
      <button v-if="list.length" type="button" class="btn primary" :disabled="!total.go || ed.busy.value" @click="replace">
        Replace {{ total.go }}
      </button>
    </template>
    <button type="button" class="link start" @click="$emit('files')">Replace in several files</button>
  </section>
</template>
<style scoped>
.head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}
.more[open] {
  display: grid;
  gap: 10px;
}
.start {
  justify-self: start;
}
.found {
  list-style: none;
  margin: 0;
  padding: 0;
  max-height: 320px;
  border: 1px solid var(--line);
  border-radius: var(--r);
}
li {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  gap: 8px;
  padding: 7px 9px;
  align-items: start;
}
li + li {
  border-top: 1px solid var(--line);
}
li button {
  text-align: left;
  display: grid;
  gap: 2px;
  font-size: 13px;
}
li input {
  margin-top: 3px;
}
.line {
  overflow-wrap: anywhere;
}
.off .line {
  color: var(--muted);
}
del {
  color: var(--danger);
}
.off del {
  text-decoration: none;
  color: inherit;
}
ins {
  text-decoration: none;
  font-weight: 650;
  color: var(--action);
  padding-left: 3px;
}
.where {
  color: var(--muted);
  font-size: 12px;
}
.where .bad {
  color: var(--danger);
}
</style>
