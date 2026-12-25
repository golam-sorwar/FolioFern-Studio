<script setup lang="ts" generic="M extends string">
/** Underlined mode row for the redesigned developer workspaces, with keyboard navigation and compact More menu. */
import { nextTick, onBeforeUnmount, onMounted, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import type { ModeTabSpec } from '@/lib/devtools/navigation';

const props = defineProps<{
  modes: readonly ModeTabSpec<M>[];
  active: M;
  label: string;
}>();

const emit = defineEmits<{ select: [mode: M] }>();

const root = ref<HTMLElement>();
const moreBtn = ref<HTMLButtonElement>();
const moreOpen = ref(false);
const compact = ref(false);
let observer: ResizeObserver | null = null;

function measure() {
  const el = root.value;
  if (!el) return;
  compact.value = el.clientWidth > 0 && el.clientWidth <= 560;
  if (!compact.value && moreOpen.value) moreOpen.value = false;
}

onMounted(() => {
  measure();
  if (typeof ResizeObserver !== 'undefined' && root.value) {
    observer = new ResizeObserver(measure);
    observer.observe(root.value);
  }
});

onBeforeUnmount(() => {
  observer?.disconnect();
  observer = null;
});

function closeMore(returnFocus = true) {
  if (!moreOpen.value) return;
  moreOpen.value = false;
  if (returnFocus) void nextTick(() => moreBtn.value?.focus());
}

function choose(mode: M, fromMenu = false) {
  emit('select', mode);
  if (fromMenu) {
    moreOpen.value = false;
    void nextTick(() => {
      const target = root.value?.querySelector<HTMLButtonElement>(`[data-mode-id="${mode}"]`);
      if (target && target.offsetParent !== null) target.focus();
      else moreBtn.value?.focus();
    });
  }
}

function onTabKeydown(event: KeyboardEvent, index: number) {
  const list = props.modes;
  if (!list.length) return;
  let nextIndex: number | null = null;
  if (event.key === 'ArrowRight') nextIndex = (index + 1) % list.length;
  else if (event.key === 'ArrowLeft') nextIndex = (index - 1 + list.length) % list.length;
  else if (event.key === 'Home') nextIndex = 0;
  else if (event.key === 'End') nextIndex = list.length - 1;
  if (nextIndex === null) return;
  event.preventDefault();
  const next = list[nextIndex];
  if (!next) return;
  emit('select', next.id);
  void nextTick(() => {
    root.value?.querySelector<HTMLButtonElement>(`[data-mode-id="${next.id}"]`)?.focus();
  });
}

function onMenuKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    event.preventDefault();
    event.stopPropagation();
    closeMore(true);
  }
}

defineExpose({
  closeOverlays() {
    if (moreOpen.value) {
      closeMore(true);
      return true;
    }
    return false;
  },
});
</script>

<template>
  <div ref="root" class="dt-modes-wrap">
    <nav class="dt-modes" role="tablist" :aria-label="label">
      <button
        v-for="(mode, index) in modes"
        :key="mode.id"
        type="button"
        role="tab"
        class="dt-mode-tab"
        :class="{ 'hide-compact': compact && mode.id !== active }"
        :data-mode-id="mode.id"
        :data-testid="`mode-tab-${mode.id}`"
        :aria-selected="mode.id === active"
        :aria-label="mode.label"
        :title="mode.label"
        :tabindex="mode.id === active ? 0 : -1"
        @click="choose(mode.id)"
        @keydown="onTabKeydown($event, index)"
      >
        <AppIcon :name="mode.icon" :size="16" />
        <span class="dt-mode-word">{{ mode.label }}</span>
      </button>
      <div v-if="compact" class="dt-more-wrap" @keydown="onMenuKeydown">
        <button
          ref="moreBtn"
          type="button"
          class="dt-mode-tab dt-more-btn"
          :aria-expanded="moreOpen"
          aria-haspopup="menu"
          aria-label="More modes"
          title="More modes"
          data-testid="mode-more-btn"
          @click="moreOpen = !moreOpen"
        >
          <AppIcon name="more" :size="16" />
          <span>More</span>
        </button>
        <div v-if="moreOpen" class="dt-more-menu" role="menu" aria-label="More modes">
          <button
            v-for="mode in modes"
            :key="mode.id"
            type="button"
            role="menuitemradio"
            class="dt-more-item"
            :aria-checked="mode.id === active"
            @click="choose(mode.id, true)"
          >
            <AppIcon :name="mode.icon" :size="15" />
            <span>{{ mode.label }}</span>
          </button>
        </div>
      </div>
    </nav>
  </div>
</template>

<style scoped>
.dt-modes-wrap {
  position: relative;
  border-bottom: 1px solid var(--line);
}

.dt-modes {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 2px;
  padding: 6px 8px 0;
}

.dt-mode-tab {
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  min-height: 34px;
  padding: 4px 11px 9px;
  border: 0;
  border-radius: 8px 8px 0 0;
  background: transparent;
  color: var(--muted);
  font: inherit;
  font-size: 13px;
  font-weight: 400;
  cursor: pointer;
  white-space: nowrap;
}

.dt-mode-tab:hover {
  color: var(--ink);
  background: transparent;
}

.dt-mode-tab[aria-selected='true'] {
  color: var(--action);
  background: transparent;
}

.dt-mode-tab[aria-selected='true']::after {
  content: '';
  position: absolute;
  inset: auto 8px -1px;
  height: 2.5px;
  border-radius: 3px 3px 0 0;
  background: var(--action);
}

.dt-mode-tab:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: -2px;
}

.hide-compact {
  display: none;
}

.dt-more-wrap {
  position: relative;
  margin-left: auto;
}

.dt-more-menu {
  position: absolute;
  right: 0;
  top: calc(100% + 4px);
  z-index: 20;
  display: grid;
  gap: 2px;
  min-width: 180px;
  padding: 6px;
  border-radius: 10px;
  background: var(--panel);
  border: 1px solid var(--line-strong);
  box-shadow: var(--shadow-2, var(--shadow-1));
}

.dt-more-item {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  min-height: 32px;
  padding: 5px 10px;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: var(--ink);
  font: inherit;
  font-size: 12.5px;
  text-align: left;
  cursor: pointer;
}

.dt-more-item:hover {
  background: var(--sunken);
}

.dt-more-item[aria-checked='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}

.dt-more-item:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: -1px;
}

@container dtws (max-width: 680px) {
  .dt-mode-tab {
    padding-inline: 10px;
  }
  .dt-mode-tab[aria-selected='false'] .dt-mode-word {
    display: none;
  }
}
</style>
