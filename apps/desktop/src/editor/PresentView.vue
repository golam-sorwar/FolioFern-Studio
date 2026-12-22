<script setup lang="ts">
/** One page at a time on the whole screen, for reading aloud or presenting. */
import { computed, onMounted, onUnmounted, ref, useTemplateRef } from 'vue';
import type { PageInfo } from '@/bindings/PageInfo';
import TileSurface from '@/components/TileSurface.vue';
import { modals } from '@/lib/shortcuts';
const props = defineProps<{ session: string; version: number; pages: PageInfo[]; from: number }>();
const emit = defineEmits<{ close: [number] }>();
const at = ref(props.from),
  box = useTemplateRef<HTMLElement>('box'),
  room = ref<[number, number]>([innerWidth, innerHeight]),
  quiet = ref(false);
const page = computed(() => props.pages[at.value]!),
  zoom = computed(() => Math.min(room.value[0] / page.value.width, room.value[1] / page.value.height));
let idle = 0,
  full = false;
const before = document.activeElement as HTMLElement | null;
const go = (n: number) => {
  at.value = Math.min(props.pages.length - 1, Math.max(0, n));
};
function key(e: KeyboardEvent) {
  const to = {
    ArrowRight: at.value + 1,
    ArrowDown: at.value + 1,
    PageDown: at.value + 1,
    ' ': at.value + (e.shiftKey ? -1 : 1),
    ArrowLeft: at.value - 1,
    ArrowUp: at.value - 1,
    PageUp: at.value - 1,
    Home: 0,
    End: props.pages.length - 1,
  }[e.key];
  if (e.key === 'Escape') emit('close', at.value);
  else if (to !== undefined) go(to);
  else return;
  e.preventDefault();
  e.stopPropagation();
}
const size = () => {
  room.value = [innerWidth, innerHeight];
};
/** The pointer and the page number fade while nothing moves. */
function stir() {
  quiet.value = false;
  clearTimeout(idle);
  idle = window.setTimeout(() => {
    quiet.value = true;
  }, 2000);
}
const left = () => {
  if (full && !document.fullscreenElement) emit('close', at.value);
};
onMounted(async () => {
  modals.open++;
  addEventListener('resize', size);
  document.addEventListener('fullscreenchange', left);
  box.value?.focus();
  stir();
  try {
    // Where the system view cannot go full screen, the window is filled instead.
    await box.value?.requestFullscreen();
    full = true;
  } catch {
    full = false;
  }
});
onUnmounted(() => {
  modals.open--;
  clearTimeout(idle);
  removeEventListener('resize', size);
  document.removeEventListener('fullscreenchange', left);
  if (document.fullscreenElement) void document.exitFullscreen();
  before?.focus();
});
</script>
<template>
  <Teleport to="body">
    <div
      ref="box"
      class="present"
      :class="{ quiet }"
      role="dialog"
      aria-modal="true"
      aria-label="Full screen"
      tabindex="-1"
      @keydown="key"
      @pointermove="stir"
      @click="go(at + 1)"
      @contextmenu.prevent="go(at - 1)"
    >
      <TileSurface
        :key="at"
        :session="session"
        :version="version"
        :page="at"
        :width="page.width"
        :height="page.height"
        :zoom="zoom"
        :label="`Page ${at + 1}`"
      />
      <div class="bar num" role="status">
        <span>{{ at + 1 }} of {{ pages.length }}</span
        ><button type="button" @click.stop="emit('close', at)">Leave full screen</button>
      </div>
    </div>
  </Teleport>
</template>
<style scoped>
.present {
  position: fixed;
  inset: 0;
  z-index: 60;
  display: grid;
  place-items: center;
  overflow: hidden;
  background: #0b0f0d;
  outline: none;
}
.quiet {
  cursor: none;
}
.bar {
  position: absolute;
  bottom: 18px;
  left: 50%;
  translate: -50% 0;
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 7px 8px 7px 16px;
  border-radius: 20px;
  color: #f0f5f2;
  background: rgb(20 25 23 / 0.86);
  transition: opacity var(--slow);
}
.bar button {
  padding: 4px 12px;
  border-radius: 14px;
  color: inherit;
  background: rgb(255 255 255 / 0.14);
}
.quiet .bar:not(:focus-within) {
  opacity: 0;
}
</style>
