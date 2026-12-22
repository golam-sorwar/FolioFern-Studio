<script setup lang="ts">
/** Original and result on the same spot with a draggable divider; zoom and scroll are shared. */
import { ref, useTemplateRef, watchEffect } from 'vue';
import TileSurface from './TileSurface.vue';
import ZoomStage from './ZoomStage.vue';
export interface Side {
  session: string;
  version: number;
  width: number;
  height: number;
  label: string;
  note: string;
}
const props = defineProps<{ before: Side; after: Side | null }>();
const zoom = ref(1),
  split = ref(0.5),
  stage = useTemplateRef<InstanceType<typeof ZoomStage>>('stage'),
  sheet = useTemplateRef<HTMLElement>('sheet'),
  tick = ref(0);
/** Divider position measured inside the picture, in screen pixels. */
const cut = ref(0);
watchEffect(
  () => {
    void tick.value;
    void zoom.value;
    void props.after;
    const r = stage.value?.root?.getBoundingClientRect(),
      s = sheet.value?.getBoundingClientRect();
    cut.value = r && s ? r.left + r.width * split.value - s.left : 0;
  },
  { flush: 'post' },
);
function drag(e: PointerEvent) {
  const el = e.currentTarget as HTMLElement,
    r = el.parentElement!.getBoundingClientRect();
  el.setPointerCapture(e.pointerId);
  const move = (m: PointerEvent) => {
    split.value = Math.min(0.98, Math.max(0.02, (m.clientX - r.left) / r.width));
  };
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
}
const nudge = (by: number) => {
  split.value = Math.min(0.98, Math.max(0.02, split.value + by));
};
defineExpose({ stage });
</script>
<template>
  <ZoomStage ref="stage" v-model:zoom="zoom" :width="before.width" :height="before.height" pan @scrolled="tick++">
    <template #default="{ root }">
      <div ref="sheet" class="sheet">
        <TileSurface
          class="checks"
          :session="before.session"
          :version="before.version"
          :page="0"
          :width="before.width"
          :height="before.height"
          :zoom="zoom"
          :root="root"
          :label="before.label"
        />
        <div v-if="after" class="after" :style="{ clipPath: `inset(0 0 0 ${Math.max(0, cut)}px)` }">
          <TileSurface
            :key="after.session"
            class="checks"
            :session="after.session"
            :version="after.version"
            :page="0"
            :width="after.width"
            :height="after.height"
            :zoom="(zoom * before.width) / after.width"
            :root="root"
            :label="after.label"
          />
        </div>
      </div>
    </template>
    <template #over>
      <div class="tag left">
        <strong>{{ before.label }}</strong><span class="num">{{ before.note }}</span>
      </div>
      <div v-if="after" class="tag right">
        <strong>{{ after.label }}</strong><span class="num">{{ after.note }}</span>
      </div>
      <div
        v-if="after"
        class="divider"
        :style="{ left: `${split * 100}%` }"
        role="slider"
        tabindex="0"
        aria-label="Comparison divider"
        :aria-valuenow="Math.round(split * 100)"
        aria-valuemin="2"
        aria-valuemax="98"
        @pointerdown="drag"
        @keydown.left.prevent="nudge(-0.02)"
        @keydown.right.prevent="nudge(0.02)"
      >
        <i />
      </div>
    </template>
  </ZoomStage>
</template>
<style scoped>
.sheet,
.after {
  position: absolute;
  inset: 0;
}
.checks {
  background: repeating-conic-gradient(#e4e8e6 0 25%, #fff 0 50%) 0 0 / 18px 18px;
}
.tag {
  position: absolute;
  top: 14px;
  display: flex;
  gap: 8px;
  padding: 6px 12px;
  border-radius: 10px;
  background: var(--raised);
  box-shadow: var(--shadow-2);
  font-size: 13px;
  z-index: 4;
  pointer-events: none;
}
.tag span {
  color: var(--muted);
}
.left {
  left: 14px;
}
.right {
  right: 14px;
}
.divider {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 32px;
  margin-left: -16px;
  cursor: ew-resize;
  z-index: 3;
  touch-action: none;
  outline: none;
}
.divider::before {
  content: '';
  position: absolute;
  left: 15px;
  top: 0;
  bottom: 0;
  width: 2px;
  background: #fff;
  box-shadow: 0 0 0 1px rgb(0 0 0 / 0.25);
}
.divider i {
  position: absolute;
  left: 0;
  top: 50%;
  width: 32px;
  height: 32px;
  translate: 0 -50%;
  border-radius: 50%;
  background: #fff;
  box-shadow: 0 2px 8px rgb(0 0 0 / 0.35);
}
.divider i::before {
  content: '';
  position: absolute;
  inset: 11px 8px;
  background: linear-gradient(90deg, #116449 2px, transparent 2px 7px, #116449 7px 9px, transparent 9px 14px, #116449 14px);
  width: 16px;
}
.divider:focus-visible i {
  outline: 3px solid var(--focus);
  outline-offset: 2px;
}
</style>
