<script setup lang="ts">
/** Compact, draggable, always-on-top recording bar synchronized with the main Capture & Record session. */
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { nativeCaptureControl, nativeCaptureState, onCaptureState, type CaptureSessionSnapshot } from '@/lib/bridge';
import { duration } from '@/lib/capture';

const state = ref<CaptureSessionSnapshot>({
  phase: 'idle',
  elapsedMs: 0,
  bytes: 0,
  micOn: false,
  micMuted: false,
  computerAudio: 'off',
  cameraOn: false,
  drawMode: false,
  sourceLabel: '',
  controllerOpen: true,
  excludedFromCapture: false,
});
const compact = ref(false);
const menuOpen = ref(false);
const confirmingDiscard = ref(false);
let stopListen: (() => void) | undefined;

const active = computed(() => state.value.phase === 'recording' || state.value.phase === 'paused');
const statusLabel = computed(() => {
  if (state.value.phase === 'recording') return 'Recording';
  if (state.value.phase === 'paused') return 'Paused';
  if (state.value.phase === 'countdown') return 'Starting…';
  if (state.value.phase === 'saving') return 'Saving…';
  return 'Ready';
});

async function send(action: string) {
  menuOpen.value = false;
  confirmingDiscard.value = false;
  await nativeCaptureControl(action, state.value.sessionId);
}

onMounted(async () => {
  const current = await nativeCaptureState();
  if (current) state.value = current;
  stopListen = await onCaptureState((next) => {
    state.value = next;
    if (next.phase !== 'recording' && next.phase !== 'paused') {
      confirmingDiscard.value = false;
      menuOpen.value = false;
    }
  });
});

onBeforeUnmount(() => {
  stopListen?.();
});
</script>

<template>
  <div class="bar" data-tauri-drag-region role="region" aria-label="Recording controls">
    <div class="status" data-tauri-drag-region>
      <span class="dot" :class="state.phase" aria-hidden="true" />
      <strong class="phase" role="status" aria-live="polite">{{ statusLabel }}</strong>
      <span class="timer num" role="timer" aria-label="Elapsed recording time">{{ duration(state.elapsedMs) }}</span>
    </div>

    <div v-if="confirmingDiscard" class="controls">
      <span class="confirm-text">Discard take?</span>
      <button type="button" class="ctrl danger" @click="send('discard')">Discard</button>
      <button type="button" class="ctrl" @click="confirmingDiscard = false">Keep</button>
    </div>

    <div v-else class="controls">
      <button
        v-if="!compact && state.micOn"
        type="button"
        class="ctrl"
        :class="{ active: !state.micMuted }"
        :aria-pressed="!state.micMuted"
        :title="state.micMuted ? 'Unmute microphone' : 'Mute microphone'"
        @click="send('toggle-mic')"
      >
        {{ state.micMuted ? 'Mic off' : 'Mic' }}
      </button>
      <button
        v-if="!compact && active"
        type="button"
        class="ctrl"
        title="Add a bookmark at the current time"
        @click="send('bookmark')"
      >
        Mark
      </button>
      <button v-if="state.phase === 'recording'" type="button" class="ctrl" @click="send('pause')">Pause</button>
      <button v-else-if="state.phase === 'paused'" type="button" class="ctrl primary" @click="send('resume')">Resume</button>
      <button v-if="active" type="button" class="ctrl danger" @click="send('stop')">Stop</button>
      <button
        type="button"
        class="ctrl"
        :aria-expanded="menuOpen"
        aria-label="More recording controls"
        @click="menuOpen = !menuOpen"
      >
        More
      </button>
    </div>

    <div v-if="menuOpen" class="popover" role="menu">
      <button
        type="button"
        class="pop-item"
        role="menuitem"
        @click="
          compact = !compact;
          menuOpen = false;
        "
      >
        {{ compact ? 'Expand bar' : 'Compact bar' }}
      </button>
      <button type="button" class="pop-item" role="menuitem" @click="send('show-main')">Show QuireHut</button>
      <button
        v-if="active"
        type="button"
        class="pop-item danger"
        role="menuitem"
        @click="
          confirmingDiscard = true;
          menuOpen = false;
        "
      >
        Discard recording…
      </button>
      <button type="button" class="pop-item" role="menuitem" @click="send('hide-controller')">Hide bar</button>
    </div>
  </div>
</template>

<style scoped>
.bar {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  height: 100vh;
  padding: 0 12px;
  background: var(--panel);
  color: var(--ink);
  border: 1px solid var(--line);
  border-radius: var(--r);
  user-select: none;
  font-size: 13px;
}
.status {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.dot {
  width: 9px;
  height: 9px;
  border-radius: 50%;
  background: var(--muted);
  flex: none;
}
.dot.recording {
  background: var(--danger);
}
.dot.paused {
  background: var(--warn);
}
.phase {
  font-weight: 600;
  white-space: nowrap;
}
.timer {
  color: var(--muted);
  font-variant-numeric: tabular-nums;
}
.controls {
  display: flex;
  align-items: center;
  gap: 6px;
}
.ctrl {
  height: 30px;
  padding: 0 10px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--raised);
  color: var(--ink);
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
}
.ctrl:hover {
  border-color: var(--line-strong);
}
.ctrl.primary {
  background: var(--action);
  color: var(--on-action);
  border-color: var(--action);
}
.ctrl.active {
  background: var(--tint);
  color: var(--tint-ink);
  border-color: var(--action);
}
.ctrl.danger {
  background: var(--danger);
  color: #fff;
  border-color: var(--danger);
}
.confirm-text {
  font-size: 12px;
  color: var(--muted);
}
.popover {
  position: absolute;
  right: 8px;
  bottom: 48px;
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 150px;
  padding: 4px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  box-shadow: var(--shadow-2);
  z-index: 10;
}
.pop-item {
  text-align: left;
  padding: 6px 8px;
  border: none;
  border-radius: 4px;
  background: transparent;
  color: var(--ink);
  font-size: 12px;
  cursor: pointer;
}
.pop-item:hover {
  background: var(--sunken);
}
.pop-item.danger {
  color: var(--danger);
}
</style>
