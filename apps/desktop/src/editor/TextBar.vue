<script setup lang="ts">
/** The formatting bar that floats at the paragraph being typed, with questions about fonts and room. */
import { computed, inject, shallowRef, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { TextBlock } from '@/bindings/TextBlock';
import AppIcon from '@/components/AppIcon.vue';
import NumberInput from '@/components/NumberInput.vue';
import { editorKey, type TextControl } from '@/lib/editor';
import { nice } from '@/lib/fonts';
import { plural } from '@/lib/format';
import { places } from '@/lib/typing';
import FontPicker from './FontPicker.vue';
const props = defineProps<{ control: TextControl; area: Area; zoom: number; width: number }>();
const ed = inject(editorKey)!,
  state = props.control.state;
const marks = [
  { key: 'bold', icon: 'bold', label: 'Bold' },
  { key: 'italic', icon: 'italic', label: 'Italic' },
  { key: 'underline', icon: 'underline', label: 'Underline' },
] as const;
const wide = 470,
  above = computed(() => props.area.y * props.zoom > 60);
const place = computed(() => ({
  left: `${Math.max(4, Math.min(props.area.x * props.zoom, props.width * props.zoom - wide))}px`,
  top: above.value ? `${props.area.y * props.zoom - 12}px` : `${(props.area.y + props.area.h) * props.zoom + 12}px`,
  translate: above.value ? '0 -100%' : 'none',
}));
const ask = computed(() => props.control.waiting.value[0]);

// Lines without room at the end of the page
const page = props.control.page,
  after = shallowRef<TextBlock[] | null>(null);
watch(
  () => state.over > 0 && page + 1 < ed.info.value.pages.length,
  async (needed) => {
    if (needed && !after.value) after.value = (await ed.load(page + 1).catch(() => null))?.blocks ?? null;
  },
  { immediate: true },
);
const choices = computed(() => (after.value ? places(props.control.block, after.value) : []));
const lines = computed(() => plural(state.over, 'line'));
const chosen = computed(() => choices.value.findIndex((c) => c.to.block === state.next?.block && c.to.join === state.next?.join));
const colour = (e: Event) => props.control.set({ colour: (e.target as HTMLInputElement).value });
</script>
<template>
  <div class="textbar" :class="{ below: !above }" :style="place" role="toolbar" aria-label="Text formatting" @pointerdown.stop>
    <div v-if="ask" class="ask" role="alert">
      <AppIcon name="warning" :size="18" />
      <p>
        <b>{{ nice(ask.font) }}</b> has no “{{ ask.text }}”. It is shown in <b>{{ nice(ask.used) }}</b>.
      </p>
      <button type="button" class="btn primary" @click="control.approve(ask.font)">Use it</button>
      <FontPicker
        class="other"
        :value="'Choose another…'"
        label="Choose another font"
        @pick="control.approve(ask.font, $event)"
      />
      <button type="button" class="btn" @click="control.undo()">Undo</button>
    </div>
    <div v-else-if="state.problem" class="ask" role="alert">
      <AppIcon name="warning" :size="18" />
      <p>{{ state.problem }}</p>
      <button type="button" class="btn" @click="control.undo()">Undo</button>
    </div>
    <div v-else-if="state.next && state.over" class="ask" role="status">
      <p>{{ lines }} on page {{ page + 2 }}</p>
      <select
        v-if="choices.length > 1"
        class="select where"
        aria-label="Place on the next page"
        :value="chosen"
        @change="control.onward(choices[Number(($event.target as HTMLSelectElement).value)]!.to)"
      >
        <option v-for="(c, i) in choices" :key="i" :value="i">{{ c.label }}</option>
      </select>
      <button type="button" class="btn" @click="control.onward(null)">Keep on this page</button>
    </div>
    <div v-else-if="state.over && state.dirty" class="ask" role="status">
      <AppIcon name="warning" :size="18" />
      <p>{{ lines }} {{ state.over === 1 ? 'has' : 'have' }} no room at the end of this page.</p>
      <button v-if="choices.length" type="button" class="btn primary" @click="control.onward(choices[0]!.to)">
        Continue on page {{ page + 2 }}
      </button>
    </div>
    <div v-else-if="state.meets && state.dirty" class="ask" role="status">
      <AppIcon name="warning" :size="18" />
      <p>{{ state.meets.charAt(0).toUpperCase() + state.meets.slice(1) }}.</p>
    </div>
    <div class="tools">
      <FontPicker class="font" :value="state.look.font" @pick="control.set({ font: $event })" />
      <NumberInput
        class="size"
        label="Text size on the page"
        :model-value="Math.round(state.look.size * 100) / 100"
        :min="1"
        :max="1000"
        @update:model-value="$event && $event >= 1 && control.set({ size: $event })"
      />
      <button
        v-for="m in marks"
        :key="m.key"
        type="button"
        :aria-label="`${m.label} text`"
        :title="m.label"
        :aria-pressed="state.look[m.key]"
        @pointerdown.prevent
        @click="control.set({ [m.key]: !state.look[m.key] })"
      >
        <AppIcon :name="m.icon" :size="17" />
      </button>
      <label class="ink" title="Text colour"
        ><input type="color" aria-label="Text colour" :value="state.look.colour || '#000000'" @change="colour" /><i
          :style="{ background: state.look.colour || '#000000' }"
      /></label>
      <button
        type="button"
        aria-label="Copy formatting"
        title="Copy formatting: then select other text"
        :aria-pressed="!!ed.painter.value"
        @pointerdown.prevent
        @click="control.paint()"
      >
        <AppIcon name="brush" :size="17" />
      </button>
      <span class="gap" />
      <button type="button" aria-label="Cancel typing" title="Cancel (Esc)" @click="control.cancel()">
        <AppIcon name="close" :size="17" />
      </button>
      <button type="button" class="go" aria-label="Apply typing" title="Apply (Ctrl+Enter)" @click="control.apply()">
        <AppIcon name="check" :size="17" />
      </button>
    </div>
  </div>
</template>
<style scoped>
.textbar {
  position: absolute;
  z-index: 6;
  width: max-content;
  max-width: 470px;
  display: grid;
  gap: 6px;
  pointer-events: auto;
}
.tools,
.ask {
  display: flex;
  align-items: center;
  gap: 3px;
  padding: 4px;
  border-radius: 10px;
  background: var(--panel);
  color: var(--ink);
  border: 1px solid var(--line);
  box-shadow: var(--shadow-2);
}
.ask {
  gap: 8px;
  padding: 8px 10px;
  font-size: 13px;
}
.ask p {
  flex: 1;
  min-width: 120px;
}
.below .ask {
  order: 2;
}
.font {
  width: 150px;
}
.size {
  width: 58px;
}
.size :deep(input) {
  padding-inline: 8px;
}
.where {
  width: 190px;
}
.other {
  width: 150px;
}
.tools > button,
.ink {
  width: 30px;
  height: 30px;
  display: grid;
  place-items: center;
  border-radius: 7px;
  flex: none;
}
.tools > button:hover {
  background: var(--sunken);
}
.tools > [aria-pressed='true'] {
  background: var(--sunken);
  color: var(--action);
}
.tools > .go {
  background: var(--action);
  color: #fff;
}
.ink {
  position: relative;
  cursor: pointer;
}
.ink i {
  width: 18px;
  height: 18px;
  border-radius: 50%;
  border: 1px solid var(--line);
}
.ink input {
  position: absolute;
  inset: 0;
  opacity: 0;
  width: 100%;
  height: 100%;
  cursor: pointer;
}
.gap {
  flex: 1;
  min-width: 6px;
}
</style>
