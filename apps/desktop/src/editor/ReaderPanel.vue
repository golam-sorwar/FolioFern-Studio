<script setup lang="ts">
/** Read aloud, reading view aids and private places in one panel beside the pages. */
import { computed, inject, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import SliderField from '@/components/SliderField.vue';
import { editors } from '@/lib/carry';
import { editorKey, handoffValues, ranges } from '@/lib/editor';
import { openTool } from '@/lib/store';
import { toolById } from '@/lib/tools';
import AllDocumentsSearch from './AllDocumentsSearch.vue';
import ReadAloud from './ReadAloud.vue';
import ReadingPlaces from './ReadingPlaces.vue';
const props = defineProps<{
  quiet: boolean;
  imageOnly: boolean;
  copying: boolean;
  magnifier: boolean;
  autoScroll: boolean;
  autoSpeed: number;
  reflow: boolean;
}>();
const emit = defineEmits<{
  close: [];
  focus: [];
  recognise: [];
  reflow: [];
  compare: [string];
  'update:copying': [boolean];
  'update:magnifier': [boolean];
  'update:autoScroll': [boolean];
  'update:autoSpeed': [number];
}>();
const ed = inject(editorKey)!,
  aloud = ref<{ stop: () => void; playing: () => boolean } | null>(null);

const handoffTools = [
    ['extract', 'Extract pages'],
    ['remove-pages', 'Remove pages'],
    ['rotate-pdf', 'Rotate pages'],
    ['number-pages', 'Page numbers'],
    ['watermark-pdf', 'Watermark PDF'],
    ['find-replace', 'Find and replace text'],
    ['ocr', 'Recognise text'],
    ['compress-pdf', 'Compress PDF'],
    ['protect', 'Protect PDF'],
    ['sign', 'Sign with a certificate'],
    ['pdf-details', 'Title and details'],
    ['comments', 'List comments'],
    ['check', 'Check document'],
  ] as const,
  handoffTool = ref<string>('extract'),
  handoffText = computed(() => {
    const chosen = [...ed.chosen.value];
    if (chosen.length) return `${ranges(chosen)} selected`;
    if (ed.selected.value)
      return `Selected words on page ${ed.info.value.pages[ed.selected.value.page]?.label ?? ed.selected.value.page + 1}`;
    return `Current page ${ed.info.value.pages[ed.current.value]?.label ?? ed.current.value + 1}`;
  });
async function handoff() {
  if (!(await ed.settle())) return;
  const id = handoffTool.value,
    t = toolById(id);
  if (!t) return;
  const values =
    t.view === 'form'
      ? handoffValues(
          t.fields.map((f) => ({ key: f.key, type: f.type })),
          { page: ed.current.value, chosen: [...ed.chosen.value], selectedText: ed.selected.value?.text },
        )
      : {};
  openTool(
    id,
    [
      {
        handle: ed.id,
        revision: ed.tab.file.revision,
        name: ed.tab.file.name,
        bytes: ed.tab.session.bytes,
        info: ed.tab.session.info,
        error: null,
      },
    ],
    values,
  );
}
const others = computed(() =>
    [...editors.entries()].filter(([id]) => id !== ed.tab.id).map(([id, e]) => ({ id, title: e.tab.title })),
  ),
  compareId = ref('');
watch(
  others,
  (list) => {
    if (!list.some((o) => o.id === compareId.value)) compareId.value = list[0]?.id ?? '';
  },
  { immediate: true },
);
function compare() {
  if (compareId.value) emit('compare', compareId.value);
}
defineExpose({ stop: () => aloud.value?.stop(), playing: () => !!aloud.value?.playing() });
</script>
<template>
  <aside class="reader scroll stack" role="dialog" aria-label="Reading tools" @keydown.esc.stop="emit('close')">
    <header class="row">
      <h2 class="grow">Reading tools</h2>
      <button type="button" class="icon-btn" aria-label="Close reading tools" title="Close" @click="emit('close')">
        <AppIcon name="close" :size="16" />
      </button>
    </header>
    <ReadAloud ref="aloud" @recognise="emit('recognise')" />
    <hr class="rule" />
    <section class="stack aids" aria-label="Reading view">
      <h3>Reading view</h3>
      <div class="tools">
        <button type="button" class="btn" :aria-pressed="props.quiet" @click="emit('focus')">
          {{ props.quiet ? 'Leave focus' : 'Focus mode' }}
        </button>
        <button
          type="button"
          class="btn"
          :aria-pressed="props.magnifier"
          title="Show a larger view under the pointer"
          @click="emit('update:magnifier', !props.magnifier)"
        >
          Magnifier
        </button>
        <button
          type="button"
          class="btn"
          :aria-pressed="props.copying"
          title="Drag over a part of a page to copy its words or picture"
          @click="emit('update:copying', !props.copying)"
        >
          Copy area
        </button>
        <button
          type="button"
          class="btn"
          :aria-pressed="props.reflow"
          title="Read the text as flowing text with larger type and higher contrast"
          @click="emit('reflow')"
        >
          Reflow text
        </button>
      </div>
      <div class="row">
        <button
          type="button"
          class="btn grow"
          :aria-pressed="props.autoScroll"
          @click="emit('update:autoScroll', !props.autoScroll)"
        >
          <AppIcon :name="props.autoScroll ? 'pause' : 'play'" :size="16" />{{
            props.autoScroll ? 'Pause scrolling' : 'Auto-scroll'
          }}
        </button>
      </div>
      <SliderField
        :model-value="props.autoSpeed"
        label="Auto-scroll speed"
        :min="10"
        :max="160"
        :step="5"
        unit=" px/s"
        @update:model-value="emit('update:autoSpeed', $event)"
      />
      <div class="tools">
        <button type="button" class="btn" title="Turn this page left for reading" @click="ed.turnPage(ed.current.value, -90)">
          <AppIcon name="rotate-left" :size="16" />Page left
        </button>
        <button type="button" class="btn" title="Turn this page right for reading" @click="ed.turnPage(ed.current.value, 90)">
          <AppIcon name="rotate" :size="16" />Page right
        </button>
        <button type="button" class="btn" title="Turn every page left for reading" @click="ed.turnAll(-90)">
          <AppIcon name="rotate-left" :size="16" />All left
        </button>
        <button type="button" class="btn" title="Turn every page right for reading" @click="ed.turnAll(90)">
          <AppIcon name="rotate" :size="16" />All right
        </button>
      </div>
      <button v-if="ed.turns.size" type="button" class="link start" @click="ed.clearTurns()">Reset page turns</button>
      <p class="hint">
        Turns and places made here stay on this computer and are not saved in the file. Turns are cleared when you leave Read.
      </p>
    </section>
    <div v-if="props.imageOnly" class="note">
      <AppIcon name="scan-text" :size="18" />
      <span
        >This page has no readable text. <button type="button" class="link" @click="emit('recognise')">Recognise text</button> to
        search, copy or hear it.</span
      >
    </div>
    <hr class="rule" />
    <AllDocumentsSearch />
    <hr class="rule" />
    <section class="stack aids" aria-label="Hand off to another tool">
      <h3>Hand off to a tool</h3>
      <select v-model="handoffTool" class="select" aria-label="Tool">
        <option v-for="[id, name] in handoffTools" :key="id" :value="id">{{ name }}</option>
      </select>
      <button type="button" class="btn" :disabled="ed.busy.value" @click="handoff">Open tool with {{ handoffText }}</button>
      <p class="hint">
        Carries the current revision, unsaved changes, chosen pages and page position. The original file isn’t changed.
      </p>
    </section>
    <hr class="rule" />
    <section class="stack aids" aria-label="Compare side by side">
      <h3>Compare side by side</h3>
      <template v-if="others.length">
        <select v-model="compareId" class="select" aria-label="Other open document">
          <option v-for="o in others" :key="o.id" :value="o.id">{{ o.title }}</option>
        </select>
        <button type="button" class="btn" @click="compare">Compare with linked scrolling</button>
        <p class="hint">Both panes scroll together. Choose “Linked scroll off” inside to move them separately.</p>
      </template>
      <p v-else class="hint">Open another PDF in a second tab to compare side by side.</p>
    </section>
    <hr class="rule" />
    <ReadingPlaces />
  </aside>
</template>
<style scoped>
.reader {
  position: absolute;
  z-index: 12;
  top: 56px;
  right: 12px;
  width: 304px;
  max-width: calc(100% - 24px);
  max-height: calc(100% - 94px);
  padding: 14px;
  border-radius: var(--r-l);
  border: 1px solid var(--line);
  background: var(--raised);
  box-shadow: var(--shadow-3);
}
.reader h2 {
  font-size: 15px;
}
.aids {
  gap: 9px;
}
.tools {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.tools .btn {
  min-height: 30px;
  padding: 0 9px;
  font-size: 12.5px;
}
.tools .btn[aria-pressed='true'] {
  background: var(--tint);
  border-color: var(--action);
  color: var(--tint-ink);
}
.link.start {
  justify-self: start;
}
.reader .note {
  font-size: 13px;
}
</style>
