<script setup lang="ts">
/** A drawing in the preview with what can be done to it. */
import { computed } from 'vue';
import type { MarkdownDrawing } from '@/bindings/MarkdownDrawing';
import type { MdDrawingKind } from '@/bindings/MdDrawingKind';
import type { MdDrawingNote } from '@/bindings/MdDrawingNote';
import AppIcon from '@/components/AppIcon.vue';
import DrawingView from '@/components/DrawingView.vue';
import { LETTERS } from '@/lib/markdown/drawings';
import { settings } from '@/lib/store';
const props = defineProps<{
  made: MarkdownDrawing;
  caption: string;
  share: number;
  where: (note: MdDrawingNote) => [number, number];
}>();
defineEmits<{ show: [MdDrawingNote]; copy: []; save: [MdDrawingKind]; allow: []; choose: [string] }>();
/** Letters in the drawing are as large as those around it. */
const zoom = computed(() => (settings.markdown.size * 0.75) / LETTERS),
  drawing = computed(() => props.made.drawing!),
  whole = computed(() => !!drawing.value.svg && !drawing.value.stale);
const kinds: { kind: MdDrawingKind; label: string }[] = [
  { kind: 'svg', label: 'SVG' },
  { kind: 'png', label: 'PNG' },
  { kind: 'pdf', label: 'PDF' },
];
</script>
<template>
  <div class="fence" role="group" :aria-label="drawing.alt || 'Drawing'">
    <div class="acts">
      <button type="button" class="btn" aria-label="Copy the source of this drawing" @click="$emit('copy')">
        <AppIcon name="copy" :size="14" />Source
      </button>
      <button
        v-for="k in whole ? kinds : []"
        :key="k.kind"
        type="button"
        class="btn"
        :aria-label="`Save this drawing as ${k.label}…`"
        :title="`Save as ${k.label}…`"
        @click="$emit('save', k.kind)"
      >
        <AppIcon name="save" :size="14" />{{ k.label }}
      </button>
    </div>
    <DrawingView :drawing="drawing" :zoom="zoom * share" :where="where" @show="$emit('show', $event)" />
    <p v-if="caption && drawing.svg" class="words">{{ caption }}</p>
    <p v-for="[name, why] in made.lacks" :key="name" class="lack">
      <template v-if="why === 'ask'"
        >{{ name }} is used after you allow its folder. <button type="button" class="link" @click="$emit('allow')">Allow…</button>
      </template>
      <template v-else-if="why === 'missing'"
        >{{ name }} wasn’t found.
        <button type="button" class="link" @click="$emit('choose', name)">Choose a file…</button></template
      >
      <template v-else>{{ name }} is on the internet, and nothing is loaded from there.</template>
    </p>
  </div>
</template>
<style scoped>
.fence {
  position: relative;
}
.fence :deep(.sheet) {
  margin-inline: auto;
}
.acts {
  position: absolute;
  z-index: 1;
  top: 6px;
  right: 6px;
  display: flex;
  gap: 4px;
  opacity: 0;
}
.fence:hover .acts,
.acts:focus-within {
  opacity: 1;
}
.acts .btn {
  min-height: 26px;
  padding: 0 8px;
  gap: 5px;
  font-size: 12px;
  background: var(--raised);
}
.words {
  margin: 0.4em 0 0;
  color: var(--muted);
  font-size: 0.9em;
  text-align: center;
}
.lack {
  margin: 0.4em 0 0;
  color: var(--muted);
  font-size: 0.9em;
}
</style>
