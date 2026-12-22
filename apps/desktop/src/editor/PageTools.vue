<script setup lang="ts">
/** Less common work on the chosen pages, or on all pages when none is chosen. */
import { computed, inject, reactive, ref, watch } from 'vue';
import type { BoxKind } from '@/bindings/BoxKind';
import NumberInput from '@/components/NumberInput.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import { editors, send } from '@/lib/carry';
import { useDetails } from '@/lib/details';
import { editorKey, ranges } from '@/lib/editor';
import { fromPt, plural, toPt } from '@/lib/format';
import { settings } from '@/lib/store';
const ed = inject(editorKey)!,
  { chosen } = ed;
const pages = computed(() => (chosen.value.size ? ranges(chosen.value) : 'all')),
  which = computed(() => (chosen.value.size ? plural(chosen.value.size, 'page') : 'all pages'));

// Another document
const others = computed(() => [...editors.values()].filter((e) => e.id !== ed.id)),
  to = ref(''),
  move = ref(false);
watch(
  others,
  (o) => {
    if (!o.some((e) => e.id === to.value)) to.value = o[0]?.id ?? '';
  },
  { immediate: true },
);
async function carry() {
  const t = others.value.find((e) => e.id === to.value);
  if (t) await send(ed, t, new Set(chosen.value), undefined, move.value);
}

// Empty pages
const looking = ref(false),
  most = ref<number | null>(0.1),
  blank = useDetails(ed, 'blank', () => looking.value);
const empty = computed(() => (blank.value?.blank ?? []).filter((b) => b.ink * 100 <= (most.value ?? 0)));
const mark = () => {
  chosen.value = new Set(empty.value.map((b) => b.page));
};

// Size
type Sides = Record<'left' | 'top' | 'right' | 'bottom', number | null>;
const percent = ref<number | null>(100),
  keep = ref(false);
const side = (): Sides => ({ left: 0, top: 0, right: 0, bottom: 0 });
const margin = reactive(side()),
  alternate = ref(false),
  shrink = ref(false),
  box = reactive(side()),
  kind = ref<BoxKind>('trim'),
  boxing = ref(false);
const names = { left: 'Left', top: 'Top', right: 'Right', bottom: 'Bottom' } as const;
const inner = { left: 'Inside', top: 'Top', right: 'Outside', bottom: 'Bottom' } as const;
const points = (v: Sides) => {
  const f = (n: number | null) => toPt(n ?? 0, settings.units);
  return { left: f(v.left), top: f(v.top), right: f(v.right), bottom: f(v.bottom) };
};
const boxes = useDetails(ed, 'boxes', () => boxing.value);
const kinds: Record<BoxKind, string> = {
  media: 'Sheet',
  crop: 'Visible area',
  bleed: 'Bleed',
  trim: 'Finished size',
  art: 'Artwork',
};
const now = computed(() => {
  const b = boxes.value?.boxes[chosen.value.size ? Math.min(...chosen.value) : ed.current.value];
  if (!b) return [];
  return (Object.keys(kinds) as BoxKind[]).flatMap((k) => {
    const r = b[k],
      size = (n: number) => fromPt(n, settings.units);
    return r ? [`${kinds[k]} ${size(r[2] - r[0])} × ${size(r[3] - r[1])} ${settings.units}`] : [];
  });
});
</script>
<template>
  <section class="all">
    <details v-if="others.length">
      <summary>Copy to another document</summary>
      <form class="stack" @submit.prevent="carry">
        <p class="muted">You can also drag pages onto the tab of another PDF.</p>
        <select v-model="to" class="select" aria-label="Document">
          <option v-for="o in others" :key="o.id" :value="o.id">{{ o.tab.title }}</option>
        </select>
        <ToggleSwitch v-model="move" label="Remove them here" />
        <button type="submit" class="btn" :disabled="!chosen.size || ed.busy.value">
          {{ chosen.size ? `${move ? 'Move' : 'Copy'} ${which} to the end` : 'Choose pages first' }}
        </button>
      </form>
    </details>
    <details @toggle="looking = ($event.target as HTMLDetailsElement).open">
      <summary>Empty pages</summary>
      <div class="stack">
        <label class="field"
          ><span class="label">Ignore marks up to</span><NumberInput v-model="most" unit="%" :min="0" :max="2" :step="0.05"
        /></label>
        <p class="muted" role="status">
          {{
            blank
              ? empty.length
                ? `${plural(empty.length, 'page')}: ${ranges(empty.map((b) => b.page))}`
                : 'No page is this empty.'
              : 'Looking…'
          }}
        </p>
        <button type="button" class="btn" :disabled="!empty.length" @click="mark">Select them</button>
        <p class="hint">Look at the selected pages and Ctrl-click those you want to keep. Then choose Delete.</p>
      </div>
    </details>
    <details>
      <summary>Mirror and scale</summary>
      <div class="stack">
        <div class="two">
          <button
            type="button"
            class="btn"
            :disabled="ed.busy.value"
            @click="ed.edit({ op: 'flip-pages', pages, axis: 'horizontal' })"
          >
            Left to right</button
          ><button
            type="button"
            class="btn"
            :disabled="ed.busy.value"
            @click="ed.edit({ op: 'flip-pages', pages, axis: 'vertical' })"
          >
            Top to bottom
          </button>
        </div>
        <label class="field"
          ><span class="label">Scale</span><NumberInput v-model="percent" unit="%" :min="1" :max="1000"
        /></label>
        <ToggleSwitch v-model="keep" label="Keep the paper size" />
        <button
          type="button"
          class="btn"
          :disabled="ed.busy.value || !percent || percent === 100"
          @click="ed.edit({ op: 'scale-pages', pages, percent: percent ?? 100, keepPaper: keep })"
        >
          Scale {{ which }}
        </button>
      </div>
    </details>
    <details>
      <summary>Add margins</summary>
      <form
        class="stack"
        @submit.prevent="ed.edit({ op: 'add-margins', pages, ...points(margin), alternate, keepPaper: shrink })"
      >
        <div class="two">
          <label v-for="(label, k) in alternate ? inner : names" :key="k" class="field"
            ><span class="label">{{ label }}</span
            ><NumberInput v-model="margin[k]" :unit="settings.units" :min="0"
          /></label>
        </div>
        <ToggleSwitch v-model="alternate" label="For binding" hint="The inside swaps sides on even pages" />
        <ToggleSwitch v-model="shrink" label="Keep the paper size" />
        <button type="submit" class="btn" :disabled="ed.busy.value || !Object.values(margin).some(Boolean)">
          Add to {{ which }}
        </button>
      </form>
    </details>
    <details @toggle="boxing = ($event.target as HTMLDetailsElement).open">
      <summary>Page boxes</summary>
      <form class="stack" @submit.prevent="ed.edit({ op: 'set-page-box', pages, kind, ...points(box) })">
        <div>
          <p v-for="b in now" :key="b" class="hint num">{{ b }}</p>
        </div>
        <select v-model="kind" class="select" aria-label="Box">
          <option v-for="(label, k) in kinds" :key="k" :value="k">{{ label }}</option>
        </select>
        <p class="hint">Distances from the edges of the sheet. What a box hides stays in the file.</p>
        <div class="two">
          <label v-for="(label, k) in names" :key="k" class="field"
            ><span class="label">{{ label }}</span
            ><NumberInput v-model="box[k]" :unit="settings.units" :min="kind === 'media' ? undefined : 0"
          /></label>
        </div>
        <div class="two">
          <button type="submit" class="btn" :disabled="ed.busy.value">Set</button
          ><button type="button" class="btn" :disabled="ed.busy.value" @click="ed.edit({ op: 'reset-page-boxes', pages })">
            Reset
          </button>
        </div>
      </form>
    </details>
  </section>
</template>
<style scoped src="./folds.css"></style>
