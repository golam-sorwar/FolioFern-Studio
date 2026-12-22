<script setup lang="ts">
/** The page as it was opened, laid over the edited one up to a divider that can be dragged. */
import { computed, inject } from 'vue';
import TileSurface from '@/components/TileSurface.vue';
import { editorKey } from '@/lib/editor';
defineProps<{ page: number; width: number; height: number; zoom: number; root: HTMLElement | null }>();
const ed = inject(editorKey)!;
const split = computed(() => ed.comparing.value ?? 0);
const set = (v: number) => (ed.comparing.value = Math.min(1, Math.max(0, v)));
function drag(e: PointerEvent) {
  const el = e.currentTarget as HTMLElement,
    r = el.parentElement!.getBoundingClientRect();
  el.setPointerCapture(e.pointerId);
  const move = (m: PointerEvent) => set((m.clientX - r.left) / r.width);
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}
</script>
<template>
  <div class="over" @pointerdown.stop>
    <div class="was" :style="{ clipPath: `inset(0 ${(1 - split) * 100}% 0 0)` }">
      <TileSurface
        before
        :session="ed.id"
        :version="0"
        :page="page"
        :width="width"
        :height="height"
        :zoom="zoom"
        :root="root"
        :label="`Page ${page + 1} before the changes`"
      />
    </div>
    <span v-if="split > 0.12" class="tag" :style="{ right: `calc(${(1 - split) * 100}% + 14px)` }">Original</span
    ><span v-if="split < 0.88" class="tag" :style="{ left: `calc(${split * 100}% + 14px)` }">Edited</span>
    <div
      class="divider"
      :style="{ left: `${split * 100}%` }"
      role="slider"
      tabindex="0"
      aria-label="Original and edited"
      :aria-valuenow="Math.round(split * 100)"
      aria-valuemin="0"
      aria-valuemax="100"
      @pointerdown.prevent="drag"
      @keydown.left.prevent.stop="set(split - 0.02)"
      @keydown.right.prevent.stop="set(split + 0.02)"
      @keydown.home.prevent.stop="set(0)"
      @keydown.end.prevent.stop="set(1)"
      @keydown.esc.stop="ed.comparing.value = null"
    >
      <i />
    </div>
  </div>
</template>
<style scoped>
.over,
.was {
  position: absolute;
  inset: 0;
}
.tag {
  position: absolute;
  top: 10px;
  padding: 4px 10px;
  border-radius: 8px;
  background: var(--raised);
  color: var(--ink);
  box-shadow: var(--shadow-2);
  font-size: 12px;
  font-weight: 600;
  pointer-events: none;
}
.divider {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 28px;
  margin-left: -14px;
  cursor: ew-resize;
  touch-action: none;
  outline: none;
}
.divider::before {
  content: '';
  position: absolute;
  left: 13px;
  top: 0;
  bottom: 0;
  width: 2px;
  background: var(--action);
}
.divider i {
  position: sticky;
  display: block;
  top: 45%;
  width: 28px;
  height: 28px;
  margin-top: 40px;
  border-radius: 50%;
  border: 2px solid var(--action);
  background: var(--raised);
}
.divider:focus-visible i {
  outline: 3px solid var(--focus);
  outline-offset: 2px;
}
</style>
