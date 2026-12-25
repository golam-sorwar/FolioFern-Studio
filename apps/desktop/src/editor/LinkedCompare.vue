<script setup lang="ts">
/** Two open documents side by side with scrolling kept in step. */
import { computed, inject, onMounted, onUnmounted, ref, useTemplateRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import TileSurface from '@/components/TileSurface.vue';
import { editors } from '@/lib/carry';
import { editorKey, linkedScrollTop } from '@/lib/editor';
const props = defineProps<{ otherId: string }>();
const emit = defineEmits<{ close: [] }>();
const ed = inject(editorKey)!,
  other = computed(() => editors.get(props.otherId) ?? null),
  leftPane = useTemplateRef<HTMLElement>('left'),
  rightPane = useTemplateRef<HTMLElement>('right'),
  stage = useTemplateRef<HTMLElement>('stage'),
  linked = ref(true),
  zoom = ref<number | null>(null),
  room = ref(600);
let resizer: ResizeObserver | null = null,
  syncing = false;
const maxWidth = computed(() => {
    const list = [ed, other.value].flatMap((x) => (x ? x.info.value.pages.map((p) => p.width) : []));
    return Math.max(1, ...list);
  }),
  fit = computed(() => Math.min(1.6, Math.max(0.25, (room.value - 30) / maxWidth.value))),
  shown = computed(() => zoom.value ?? fit.value);
function changeZoom(by: 1 | -1) {
  zoom.value = Math.min(4, Math.max(0.2, shown.value * (by > 0 ? 1.2 : 1 / 1.2)));
}
function follow(from: HTMLElement | null, to: HTMLElement | null) {
  if (!linked.value || syncing || !from || !to) return;
  syncing = true;
  const top = linkedScrollTop(from.scrollTop, from.scrollHeight - from.clientHeight, to.scrollHeight - to.clientHeight),
    fromX = from.scrollWidth - from.clientWidth,
    toX = to.scrollWidth - to.clientWidth,
    left = fromX > 0 && toX > 0 ? Math.round((from.scrollLeft / fromX) * toX) : 0;
  if (Math.abs(to.scrollTop - top) > 0.5) to.scrollTop = top;
  if (Math.abs(to.scrollLeft - left) > 0.5) to.scrollLeft = left;
  requestAnimationFrame(() => {
    syncing = false;
  });
}
function moved(side: 'left' | 'right') {
  if (side === 'left') follow(leftPane.value, rightPane.value);
  else follow(rightPane.value, leftPane.value);
}
onMounted(() => {
  if (typeof ResizeObserver !== 'undefined' && stage.value) {
    resizer = new ResizeObserver((entries) => {
      const width = entries[0]?.contentRect.width;
      if (width && width > 120) room.value = width / 2;
    });
    resizer.observe(stage.value);
  }
});
onUnmounted(() => {
  resizer?.disconnect();
});
</script>
<template>
  <section ref="stage" class="linked" aria-label="Linked side-by-side compare">
    <header class="bar fit-560" role="toolbar" aria-label="Linked compare controls">
      <strong>Side by side</strong>
      <button
        type="button"
        class="btn small"
        :aria-pressed="linked"
        :aria-label="linked ? 'Linked scroll on' : 'Linked scroll off'"
        :title="linked ? 'Linked scroll on' : 'Linked scroll off'"
        @click="linked = !linked"
      >
        <AppIcon :name="linked ? 'link' : 'link-off'" :size="16" /><span class="bar-word">{{
          linked ? 'Linked scroll on' : 'Linked scroll off'
        }}</span>
      </button>
      <span class="grow" />
      <button type="button" class="icon-btn" aria-label="Zoom out" title="Zoom out" @click="changeZoom(-1)">
        <AppIcon name="minus" :size="14" />
      </button>
      <button type="button" class="link num" title="Fit pages to each side" @click="zoom = null">
        {{ Math.round(shown * 75) }}%
      </button>
      <button type="button" class="icon-btn" aria-label="Zoom in" title="Zoom in" @click="changeZoom(1)">
        <AppIcon name="plus" :size="14" />
      </button>
      <button type="button" class="btn small" aria-label="Close compare" title="Close compare" @click="emit('close')">
        <AppIcon name="close" :size="16" /><span class="bar-word">Close compare</span>
      </button>
    </header>
    <div class="split">
      <div class="side">
        <h3 class="clip" :title="ed.tab.title">{{ ed.tab.title }}</h3>
        <div ref="leftPane" class="pane scroll" tabindex="0" aria-label="This document pages" @scroll.passive="moved('left')">
          <div v-for="(p, i) in ed.info.value.pages" :key="i" class="hold">
            <TileSurface
              :session="ed.id"
              :version="ed.tab.session.version"
              :page="i"
              :width="p.width"
              :height="p.height"
              :zoom="shown"
              :root="leftPane"
              :label="`${ed.tab.title}, page ${i + 1}`"
            />
            <span class="num pnum">Page {{ p.label ?? i + 1 }}</span>
          </div>
        </div>
      </div>
      <div class="side">
        <h3 class="clip" :title="other?.tab.title">{{ other?.tab.title ?? 'Other document' }}</h3>
        <div
          v-if="other"
          ref="rightPane"
          class="pane scroll"
          tabindex="0"
          aria-label="Other document pages"
          @scroll.passive="moved('right')"
        >
          <div v-for="(p, i) in other.info.value.pages" :key="i" class="hold">
            <TileSurface
              :session="other.id"
              :version="other.tab.session.version"
              :page="i"
              :width="p.width"
              :height="p.height"
              :zoom="shown"
              :root="rightPane"
              :label="`${other.tab.title}, page ${i + 1}`"
            />
            <span class="num pnum">Page {{ p.label ?? i + 1 }}</span>
          </div>
        </div>
        <p v-else class="muted pad">That document was closed. Close this view or open it again.</p>
      </div>
    </div>
  </section>
</template>
<style scoped>
.linked {
  position: absolute;
  inset: 0;
  z-index: 2;
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  background: var(--stage);
}
.bar {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 12px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
}
.small {
  min-height: 28px;
  padding: 0 9px;
  font-size: 12.5px;
}
.split {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 1px;
  min-height: 0;
  background: var(--line);
}
.side {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  min-width: 0;
  min-height: 0;
  background: var(--stage);
  padding: 8px 8px 0;
}
.side h3 {
  font-size: 13px;
  padding: 0 2px 6px;
}
.pane {
  min-height: 0;
  overflow: auto;
  padding: 4px 6px 24px;
}
.hold {
  display: grid;
  justify-items: center;
  gap: 5px;
  margin-bottom: 14px;
}
.pnum {
  font-size: 12px;
  color: var(--muted);
}
.pad {
  padding: 16px;
}
</style>
