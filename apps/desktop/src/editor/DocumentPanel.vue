<script setup lang="ts">
/** Layers, fonts, named places, contents pages and the reading structure. Each list is read when it is opened. */
import { computed, inject, reactive, ref } from 'vue';
import type { TagFact } from '@/bindings/TagFact';
import NumberInput from '@/components/NumberInput.vue';
import { exportOnce } from '@/lib/candidate';
import { useDetails } from '@/lib/details';
import { editorKey, ranges } from '@/lib/editor';
import { plural, stem } from '@/lib/format';
const ed = inject(editorKey)!,
  { info } = ed,
  open = reactive<Record<string, boolean>>({});
const flip = (k: string, e: Event) => {
  open[k] = (e.target as HTMLDetailsElement).open;
};
const layers = useDetails(ed, 'layers', () => !!open.layers),
  fonts = useDetails(ed, 'fonts', () => !!open.fonts),
  places = useDetails(ed, 'destinations', () => !!open.places),
  tags = useDetails(ed, 'tags', () => !!open.tags);
function layer(index: number, on: boolean) {
  const visible = (layers.value?.layers ?? []).filter((l) => (l.index === index ? on : l.visible)).map((l) => l.index);
  void ed.edit({ op: 'set-layers', visible });
}
const place = ref('');
async function name() {
  if (await ed.edit({ op: 'set-destination', name: place.value.trim(), page: ed.current.value })) place.value = '';
}
const contents = reactive({ title: 'Contents', depth: 2 as number | null, after: 0 as number | null });
const addContents = () =>
  void ed.edit({
    op: 'add-contents',
    title: contents.title,
    depth: contents.depth ?? 1,
    after: Math.min(contents.after ?? 0, info.value.pages.length),
  });

// Reading structure
const roles: [string, string][] = [
  ['P', 'Text'],
  ...[1, 2, 3, 4, 5, 6].map((n): [string, string] => [`H${n}`, `Heading ${n}`]),
  ['Figure', 'Picture'],
  ['Caption', 'Caption'],
  ['BlockQuote', 'Quotation'],
  ['Note', 'Footnote'],
  ['Formula', 'Formula'],
  ['Code', 'Code'],
];
const known = new Set(roles.map((r) => r[0]));
const only = ref<'all' | 'heads' | 'pictures'>('heads'),
  many = ref(60);
const all = computed(() => tags.value?.tags ?? []);
const parts = computed(() =>
  all.value.filter((t) =>
    only.value === 'heads' ? /^H[1-6]$/.test(t.role) : only.value === 'pictures' ? t.role === 'Figure' : known.has(t.role),
  ),
);
const silent = computed(() => all.value.filter((t) => t.role === 'Figure' && !t.alt?.trim()).length);
const texts = reactive<Record<number, string>>({});
const fix = (t: TagFact, change: { role?: string; alt?: string }) =>
  ed.edit({ op: 'fix-tag', tag: t.index, was: t.role, ...change });
async function describe(t: TagFact) {
  if (await fix(t, { alt: texts[t.index] ?? '' })) delete texts[t.index];
}
async function issues() {
  if (await ed.settle()) await exportOnce(ed.id, [{ op: 'access-report' }], `${stem(ed.tab.file.name)}-reading aloud.csv`);
}
</script>
<template>
  <section class="all">
    <details @toggle="flip('tags', $event)">
      <summary>Reading structure</summary>
      <div class="stack">
        <template v-if="!info.tagged">
          <p class="muted">
            This document has no reading structure. One can be made from its layout: headings by size, then text and pictures.
            Check it afterwards.
          </p>
          <button type="button" class="btn" :disabled="ed.busy.value" @click="ed.edit({ op: 'add-tags' })">
            Make a structure
          </button>
        </template>
        <template v-else-if="tags">
          <select v-model="only" class="select" aria-label="Show">
            <option value="heads">Headings</option>
            <option value="pictures">Pictures</option>
            <option value="all">Everything</option>
          </select>
          <p v-if="silent" class="hint">{{ plural(silent, 'picture') }} without a description</p>
          <p v-if="!parts.length" class="muted">None in this document.</p>
          <ol class="parts">
            <li v-for="t in parts.slice(0, many)" :key="t.index">
              <div class="line">
                <select
                  class="select"
                  :value="t.role"
                  :aria-label="`Kind of ${t.text || 'this part'}`"
                  :disabled="ed.busy.value"
                  @change="fix(t, { role: ($event.target as HTMLSelectElement).value })"
                >
                  <option v-for="[r, label] in roles" :key="r" :value="r">{{ label }}</option></select
                ><button v-if="t.page !== null" type="button" class="link num" @click="ed.goTo(t.page)">
                  p. {{ t.page + 1 }}
                </button>
              </div>
              <p v-if="t.text" class="said">{{ t.text }}</p>
              <form v-if="t.role === 'Figure'" class="stack" @submit.prevent="describe(t)">
                <textarea
                  :value="texts[t.index] ?? t.alt ?? ''"
                  class="input"
                  rows="2"
                  aria-label="Description of the picture"
                  placeholder="What does the picture show?"
                  @input="texts[t.index] = ($event.target as HTMLTextAreaElement).value"
                /><button
                  v-if="texts[t.index] !== undefined && texts[t.index] !== (t.alt ?? '')"
                  type="submit"
                  class="btn"
                  :disabled="ed.busy.value"
                >
                  Save description
                </button>
              </form>
            </li>
          </ol>
          <button v-if="parts.length > many" type="button" class="link" @click="many += 200">Show more</button>
        </template>
        <button type="button" class="btn" :disabled="ed.busy.value" @click="issues">Save a list of issues…</button>
      </div>
    </details>
    <details v-if="info.layers.length" @toggle="flip('layers', $event)">
      <summary>Layers</summary>
      <div v-if="layers" class="stack">
        <label v-for="l in layers.layers" :key="l.index" class="tick"
          ><input
            type="checkbox"
            :checked="l.visible"
            :disabled="ed.busy.value"
            @change="layer(l.index, ($event.target as HTMLInputElement).checked)"
          /><span class="clip">{{ l.name || 'No name' }}</span></label
        >
        <p class="hint">Saved copies open with these layers showing. Hidden layers stay in the file.</p>
      </div>
    </details>
    <details v-if="info.fonts.length" @toggle="flip('fonts', $event)">
      <summary>Fonts</summary>
      <ul v-if="fonts" class="facts">
        <li v-for="f in fonts.fonts" :key="`${f.name}/${f.kind}/${f.subset}/${f.embedded}`">
          <strong class="selectable">{{ f.name }}</strong>
          <span class="hint"
            >{{ f.kind }}, {{ f.embedded ? (f.subset ? 'used letters included' : 'included') : 'not included' }}, page
            {{ ranges(f.pages) }}</span
          >
        </li>
      </ul>
    </details>
    <details @toggle="flip('places', $event)">
      <summary>Named places</summary>
      <div v-if="places" class="stack">
        <p class="muted">Links and other files can point to a place by its name.</p>
        <div v-for="d in places.destinations" :key="d.name" class="line">
          <button
            type="button"
            class="link clip"
            :disabled="d.page === null"
            @click="d.page !== null && ed.goTo(d.page, d.top ?? 0)"
          >
            {{ d.name }}</button><button
            type="button"
            class="link"
            :aria-label="`Forget ${d.name}`"
            :disabled="ed.busy.value"
            @click="ed.edit({ op: 'set-destination', name: d.name })"
          >
            Forget
          </button>
        </div>
        <form class="stack" @submit.prevent="name">
          <input
            v-model="place"
            class="input"
            aria-label="Name for this page"
            :placeholder="`Name for page ${ed.current.value + 1}`"
          />
          <button type="submit" class="btn" :disabled="ed.busy.value || !place.trim()">Add place</button>
        </form>
      </div>
    </details>
    <details v-if="info.outline.length">
      <summary>Contents page</summary>
      <form class="stack" @submit.prevent="addContents">
        <p class="muted">A linked list made from the bookmarks.</p>
        <label class="field"><span class="label">Heading</span><input v-model="contents.title" class="input" /></label>
        <div class="two">
          <label class="field"><span class="label">Levels</span><NumberInput v-model="contents.depth" :min="1" :max="9" /></label
          ><label class="field"
            ><span class="label">After page</span><NumberInput v-model="contents.after" :min="0" :max="info.pages.length"
          /></label>
        </div>
        <button type="submit" class="btn" :disabled="ed.busy.value">Add contents page</button>
      </form>
    </details>
  </section>
</template>
<style scoped src="./folds.css"></style>
<style scoped>
.tick,
.line {
  display: flex;
  align-items: center;
  gap: 8px;
}
.line {
  justify-content: space-between;
}
.parts,
.facts {
  display: grid;
  gap: 12px;
}
.facts {
  padding-bottom: 14px;
}
.parts li {
  display: grid;
  gap: 6px;
}
.facts li {
  display: grid;
  overflow-wrap: anywhere;
}
.said {
  overflow: hidden;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
}
</style>
