<script setup lang="ts">
import type { IconName } from '@/lib/icons';
/** Original and result at the same spot: behind a divider, side by side, or as their difference. */
import { computed, nextTick, onUnmounted, ref, shallowRef, useTemplateRef, watch, watchEffect } from 'vue';
import type { PictureDifference } from '@/bindings/PictureDifference';
import { call } from '@/lib/bridge';
import { differs } from '@/lib/format';
import SegmentedControl from './SegmentedControl.vue';
import TileSurface from './TileSurface.vue';
import ZoomStage from './ZoomStage.vue';
export interface Side {
  session: string;
  /** The file itself, which is measured against the other. */
  handle: string;
  version: number;
  width: number;
  height: number;
  label: string;
  note: string;
}
const props = defineProps<{ before: Side; after: Side | null }>();
type View = 'split' | 'beside' | 'difference';
const views: { value: View; label: string; icon: IconName }[] = [
  { value: 'split', label: 'Divider', icon: 'contrast' },
  { value: 'beside', label: 'Side by side', icon: 'compare' },
  { value: 'difference', label: 'Difference', icon: 'layers' },
];
const view = ref<View>('split'),
  boost = ref<'1' | '8' | '32'>('8');
const zoom = ref(1),
  split = ref(0.5),
  stage = useTemplateRef<InstanceType<typeof ZoomStage>>('stage'),
  second = useTemplateRef<InstanceType<typeof ZoomStage>>('second'),
  sheet = useTemplateRef<HTMLElement>('sheet'),
  tick = ref(0);

// What the two files really hold, measured pixel by pixel.
const found = shallowRef<PictureDifference | null>(null),
  measuring = ref(false);
let round = 0;
watch(
  () => [props.before.handle, props.after?.handle],
  async ([left, right]) => {
    const mine = ++round;
    found.value = null;
    measuring.value = false;
    const { before: b, after: a } = props;
    if (!left || !right || !a || a.width !== b.width || a.height !== b.height) return;
    measuring.value = true;
    const d = await call('comparePictures', { left, right }).catch(() => null);
    if (mine !== round) return;
    found.value = d;
    measuring.value = false;
  },
  { immediate: true },
);
onUnmounted(() => {
  round++;
});
const facts = computed(() => {
  const { before: b, after: a } = props;
  if (!a) return [];
  if (a.width !== b.width || a.height !== b.height) return ['The sizes differ, so the pixels can’t be compared one by one'];
  return found.value ? differs(found.value) : measuring.value ? ['Comparing every pixel…'] : [];
});

/** Where a picture was last put by the other one. */
const put = new WeakMap<HTMLElement, [number, number]>();
/** Both pictures show the same place, whichever of them was moved. */
function follow(from: typeof stage.value, to: typeof stage.value) {
  tick.value++;
  if (!from?.root || !to?.root) return;
  if (to.root.scrollLeft !== from.root.scrollLeft) to.root.scrollLeft = from.root.scrollLeft;
  if (to.root.scrollTop !== from.root.scrollTop) to.root.scrollTop = from.root.scrollTop;
  put.set(to.root, [to.root.scrollLeft, to.root.scrollTop]);
}
function moved(from: typeof stage.value, to: typeof stage.value) {
  const el = from?.root,
    at = el && put.get(el);
  // The news of being put somewhere arrives later, when the other may already have gone on. It must not lead then.
  if (at && at[0] === el.scrollLeft && at[1] === el.scrollTop) {
    tick.value++;
    return;
  }
  if (el) put.delete(el);
  follow(from, to);
}
watch(view, () => void nextTick(() => follow(stage.value, second.value)));
const magnify = (z: number) => stage.value?.zoomTo(z);

/** Divider position measured inside the picture, in screen pixels. */
const cut = ref(0);
watchEffect(
  () => {
    void tick.value;
    void zoom.value;
    void props.after;
    void view.value;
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
  <div class="compare">
    <div class="bar fit-560" role="toolbar" aria-label="Comparison">
      <SegmentedControl v-model="view" label="Comparison" named :options="views" />
      <SegmentedControl
        v-if="view === 'difference'"
        v-model="boost"
        label="Strength of the difference"
        :options="[
          { value: '1', label: '1×' },
          { value: '8', label: '8×' },
          { value: '32', label: '32×' },
        ]"
      />
      <span class="grow" />
      <div class="row sizes" role="group" aria-label="Magnification">
        <button
          v-for="z in [1, 2, 4]"
          :key="z"
          type="button"
          class="btn num"
          :aria-pressed="Math.abs(zoom - z) < 0.001"
          @click="magnify(z)"
        >
          {{ z * 100 }}%
        </button>
      </div>
    </div>
    <div class="views" :class="{ two: view === 'beside' && after }">
      <ZoomStage
        ref="stage"
        v-model:zoom="zoom"
        :width="before.width"
        :height="before.height"
        pan
        @scrolled="moved(stage, second)"
      >
        <template #default="{ root }">
          <div
            ref="sheet"
            class="sheet"
            :class="{ dark: view === 'difference' && after }"
            :style="view === 'difference' && after ? { filter: `brightness(${boost})` } : {}"
          >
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
            <div
              v-if="after && view !== 'beside'"
              class="after"
              :class="{ blend: view === 'difference' }"
              :style="view === 'split' ? { clipPath: `inset(0 0 0 ${Math.max(0, cut)}px)` } : {}"
            >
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
            <template v-if="view === 'difference'"><strong>Difference</strong><span>Black means equal</span></template
            ><template v-else
              ><strong>{{ before.label }}</strong
              ><span class="num">{{ before.note }}</span></template
            >
          </div>
          <template v-if="after && view === 'split'">
            <div class="tag right">
              <strong>{{ after.label }}</strong><span class="num">{{ after.note }}</span>
            </div>
            <div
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
        </template>
      </ZoomStage>
      <ZoomStage
        v-if="after && view === 'beside'"
        ref="second"
        led
        v-model:zoom="zoom"
        :width="before.width"
        :height="before.height"
        pan
        @scrolled="moved(second, stage)"
      >
        <template #default="{ root }">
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
        </template>
        <template #over>
          <div class="tag left">
            <strong>{{ after.label }}</strong><span class="num">{{ after.note }}</span>
          </div>
        </template>
      </ZoomStage>
    </div>
    <p v-if="after" class="facts num" role="status">
      <span v-for="f in facts" :key="f">{{ f }}</span>
    </p>
  </div>
</template>
<style scoped>
.compare {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr) auto;
  height: 100%;
  min-width: 0;
  min-height: 0;
}
.bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  padding: 7px 12px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
}
.sizes {
  gap: 4px;
}
.sizes .btn {
  min-height: 32px;
  padding: 0 10px;
}
.sizes .btn[aria-pressed='true'] {
  color: var(--tint-ink);
  background: var(--tint);
}
.views {
  display: grid;
  min-width: 0;
  min-height: 0;
}
.two {
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 2px;
  background: var(--line-strong);
}
.facts {
  display: flex;
  flex-wrap: wrap;
  gap: 2px 16px;
  min-height: 30px;
  margin: 0;
  padding: 6px 14px;
  background: var(--panel);
  border-top: 1px solid var(--line);
  color: var(--muted);
  font-size: 12.5px;
}
.sheet,
.after {
  position: absolute;
  inset: 0;
}
.dark {
  isolation: isolate;
}
.blend {
  mix-blend-mode: difference;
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
