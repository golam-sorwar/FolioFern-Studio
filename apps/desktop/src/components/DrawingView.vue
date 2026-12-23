<script setup lang="ts">
/** A diagram, chart or map with what is wrong with it and its numbers. It asks for nothing by itself. */
import { computed, ref } from 'vue';
import type { MdDrawing } from '@/bindings/MdDrawing';
import type { MdDrawingNote } from '@/bindings/MdDrawingNote';
import AppIcon from './AppIcon.vue';
const props = withDefaults(
    defineProps<{
      drawing: MdDrawing;
      zoom?: number;
      /** Line and column in the document, counted from 0. Without it they are those of the source of the drawing. */
      where?: (note: MdDrawingNote) => [number, number];
    }>(),
    { zoom: 1, where: undefined },
  ),
  /** Somebody wants to see the place of a mistake. Line and column count from 0 inside the source. */
  emit = defineEmits<{ show: [note: MdDrawingNote] }>();
const numbers = ref(false),
  /** As a picture it can neither load nor run anything. */
  address = computed(() => `data:image/svg+xml;charset=utf-8,${encodeURIComponent(props.drawing.svg)}`),
  size = computed(() => ({ width: `${(props.drawing.w * props.zoom * 4) / 3}px` })),
  part = (v: number, of: number) => `${(v / of) * 100}%`;
const place = (n: MdDrawingNote) => {
  const [line, column] = props.where?.(n) ?? [n.line, n.column];
  return `Line ${line + 1}${props.where ? '' : ' of the source'}, column ${column + 1}`;
};
</script>
<template>
  <figure class="drawing">
    <button v-if="drawing.trouble" type="button" class="fault" role="alert" @click="emit('show', drawing.trouble)">
      <AppIcon name="warning" :size="16" /><span>{{ place(drawing.trouble) }}: {{ drawing.trouble.message }}</span>
    </button>
    <p v-if="drawing.stale" class="old">This is the last drawing without a mistake. It is out of date and isn’t exported.</p>
    <div v-if="drawing.svg" class="sheet" :class="{ stale: drawing.stale }" :style="size">
      <img :src="address" :alt="drawing.alt" />
      <span
        v-for="(s, i) in drawing.spots"
        :key="i"
        :title="s.words"
        :style="{
          left: part(s.x, drawing.w),
          top: part(s.y, drawing.h),
          width: part(s.w, drawing.w),
          height: part(s.h, drawing.h),
        }"
      />
    </div>
    <ul v-if="drawing.notes.length" class="notes">
      <li v-for="(n, i) in drawing.notes" :key="i">
        <button type="button" class="link" @click="emit('show', n)">{{ place(n) }}</button> {{ n.message }}
      </li>
    </ul>
    <template v-if="drawing.table.length > 1">
      <button type="button" class="link" :aria-expanded="numbers" @click="numbers = !numbers">
        {{ numbers ? 'Hide the numbers' : 'Show the numbers' }}
      </button>
      <div v-if="numbers" class="scroll">
        <table>
          <thead>
            <tr>
              <th v-for="(h, i) in drawing.table[0]" :key="i" scope="col">{{ h }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="(r, i) in drawing.table.slice(1, 501)" :key="i">
              <td v-for="(c, j) in r" :key="j">{{ c }}</td>
            </tr>
          </tbody>
        </table>
        <p v-if="drawing.table.length > 501">The first 500 of {{ drawing.table.length - 1 }} rows are shown.</p>
      </div>
    </template>
  </figure>
</template>
<style scoped>
.drawing {
  margin: 0;
}
.sheet {
  position: relative;
  max-width: 100%;
}
.sheet > img {
  display: block;
  width: 100%;
  background: #fff;
}
.sheet > span {
  position: absolute;
}
.stale > img {
  opacity: 0.45;
}
.fault {
  display: flex;
  gap: 8px;
  align-items: flex-start;
  height: auto;
  margin-block: 4px;
  text-align: start;
  white-space: normal;
  color: var(--danger);
}
.fault svg {
  flex: none;
  margin-top: 0.25em;
}
.old,
.notes {
  font-size: 0.9em;
}
.scroll {
  max-height: 320px;
  overflow: auto;
}
th,
td {
  padding: 3px 10px;
  text-align: start;
}
</style>
