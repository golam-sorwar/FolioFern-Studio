<script setup lang="ts">
/** Only the visible clip gets a decoder. Media stays behind the broker's handle-based range protocol. */
import { computed, ref, useTemplateRef, watch } from 'vue';
import { convertFileSrc } from '@tauri-apps/api/core';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { OutputFile } from '@/bindings/OutputFile';
import type { Values } from '@/lib/tools';
import { call } from '@/lib/bridge';
import { bytes } from '@/lib/format';
import { useVisible } from '@/lib/shortcuts';

const props = defineProps<{ file: OpenedFile; output?: OutputFile; video: boolean; locked: boolean; batch: boolean }>();
const settings = defineModel<Values>({ required: true });
const on = useVisible();
const source = useTemplateRef<HTMLMediaElement>('source');
const frames = useTemplateRef<HTMLCanvasElement>('frames');
const details = computed(() => (props.file.info?.type === 'media' ? props.file.info.details : null));
const video = computed(() => (details.value ? !!details.value.width : props.video));
const src = computed(() => convertFileSrc(props.file.handle, 'ffmedia'));
const result = ref('');
watch(
  () => [props.output?.handle, props.output?.saved],
  async (_, __, cleanup) => {
    result.value = '';
    if (!props.output) return;
    let live = true;
    let h = '';
    const release = () => {
      if (h) void call('forget', { handles: [h] }).catch(() => undefined);
    };
    cleanup(() => {
      live = false;
      release();
    });
    try {
      h = (await call('useOutput', { handle: props.output.handle })).handle;
      if (live) result.value = convertFileSrc(h, 'ffmedia');
      else release();
    } catch {
      if (live) result.value = '';
    }
  },
  { immediate: true },
);
const gif = computed(() => /\.gif$/i.test(props.file.name));
const original = computed(() => settings.value.preset === 'original');
const failed = ref(false),
  outputFailed = ref(false),
  playingClip = ref(false);
watch(result, () => {
  outputFailed.value = false;
});
const measured = ref(0);
const duration = computed(() => details.value?.duration || measured.value);
const start = computed(() => (original.value ? 0 : Number(settings.value.start ?? 0)));
const end = computed(() =>
  original.value || !settings.value.duration
    ? duration.value
    : Math.min(duration.value, start.value + Number(settings.value.duration)),
);
const seconds = computed(() => Math.max(0, end.value - start.value));
const estimate = computed(() => {
  const v = settings.value;
  if (!seconds.value || v.format === 'gif') return '';
  if (original.value) return v.mute ? '' : 'About ' + bytes(props.file.bytes);
  if (v.limit) return 'Target ' + bytes(Number(v.limit));
  if (!props.video && (v.format === 'flac' || v.format === 'wav')) return '';
  if (props.video && !v.bitrateKbps) return 'Size depends on motion and detail';
  const tracks = props.video ? (v.mute ? 0 : (details.value?.audioTracks ?? 0)) : 1;
  const rates: Record<string, number> = { high: 192, small: 96, maximum: 64, email: 64, messaging: 80 };
  const audio = Number(v.audioKbps ?? rates[String(v.preset)] ?? 128) * tracks;
  return 'About ' + bytes(Math.round(((Number(v.bitrateKbps ?? 0) + audio) * 125 * seconds.value) / Number(v.speed ?? 1)));
});
function clock(time: number) {
  const whole = Math.floor(time);
  return (
    Math.floor(whole / 60) +
    ':' +
    String(whole % 60).padStart(2, '0') +
    '.' +
    String(Math.floor(time * 100) % 100).padStart(2, '0')
  );
}
function seek(time: number) {
  const player = source.value;
  if (player?.readyState) player.currentTime = Math.max(0, Math.min(time, player.duration));
}
function trim(side: 'start' | 'end', event: Event) {
  const value = (event.target as HTMLInputElement).valueAsNumber;
  const a = side === 'start' ? value : start.value;
  const b = side === 'end' ? value : end.value;
  if (a >= b) return;
  settings.value = { ...settings.value, start: a || null, duration: b === duration.value ? null : Number((b - a).toFixed(3)) };
  source.value?.pause();
  seek(value);
}
async function playClip() {
  const player = source.value;
  if (!player) return;
  if (playingClip.value) {
    player.pause();
    return;
  }
  seek(start.value);
  playingClip.value = true;
  try {
    await player.play();
  } catch {
    playingClip.value = false;
  }
}
function checkEnd() {
  const player = source.value;
  if (player && playingClip.value && player.currentTime >= end.value) player.pause();
}
function readDuration() {
  const t = source.value?.duration;
  if (t && Number.isFinite(t)) measured.value = t;
}
const thumbCount = 8;
const drawn = ref(false);
// Decode sequentially, painting scaled frames directly onto a single canvas. No frame data leaves the view.
watch([frames, duration, on], ([canvas, total, visible], _, cleanup) => {
  if (!canvas || !total || !visible || failed.value) return;
  drawn.value = false;
  const context = canvas.getContext('2d');
  if (!context) return;
  const decoder = document.createElement('video');
  decoder.muted = true;
  decoder.preload = 'metadata';
  let next = 0;
  const stop = () => {
    decoder.onloadedmetadata = decoder.onseeked = decoder.onerror = null;
    decoder.removeAttribute('src');
    decoder.load();
  };
  cleanup(stop);
  const sample = () => {
    decoder.currentTime = ((next + 0.5) * total) / thumbCount;
  };
  decoder.onloadedmetadata = sample;
  decoder.onerror = stop;
  decoder.onseeked = () => {
    const w = decoder.videoWidth,
      h = decoder.videoHeight;
    if (!w || !h) {
      stop();
      return;
    }
    const cw = canvas.width / thumbCount,
      ch = canvas.height;
    const scale = Math.max(cw / w, ch / h);
    context.drawImage(decoder, (w - cw / scale) / 2, (h - ch / scale) / 2, cw / scale, ch / scale, next * cw, 0, cw, ch);
    drawn.value = true;
    if (++next === thumbCount) stop();
    else sample();
  };
  decoder.src = src.value;
});
</script>

<template>
  <section class="preview" v-if="on" aria-label="Media preview">
    <div class="players">
      <figure>
        <figcaption class="num"><strong>Original</strong> {{ bytes(file.bytes) }}</figcaption>
        <p v-if="failed" class="muted">This player cannot preview this file. You can still try processing it.</p>
        <img v-else-if="gif" :src="src" alt="Original animation" @error="failed = true" />
        <component
          v-else
          :is="video ? 'video' : 'audio'"
          ref="source"
          :src="src"
          controls
          playsinline
          preload="metadata"
          aria-label="Original media"
          @error="failed = true"
          @loadedmetadata="readDuration"
          @timeupdate="checkEnd"
          @pause="playingClip = false"
        />
      </figure>
      <figure v-if="output && result">
        <figcaption class="num"><strong>Result</strong> {{ bytes(output.facts.bytes) }}</figcaption>
        <p v-if="outputFailed" class="muted">Open the result in a compatible player to review it.</p>
        <img v-else-if="/\.gif$/i.test(output.name)" :src="result" alt="Converted animation" @error="outputFailed = true" />
        <component
          v-else
          :is="props.video ? 'video' : 'audio'"
          :src="result"
          controls
          playsinline
          preload="metadata"
          aria-label="Converted media"
          @error="outputFailed = true"
        />
      </figure>
    </div>
    <div v-if="details?.hdr && props.video" class="note warn">HDR video needs Original quality to preserve its colour.</div>
    <div class="row num" v-if="duration">
      <strong>{{ clock(seconds) }}</strong>
      <span v-if="!output" class="muted grow">{{ estimate }}</span>
      <button v-if="!gif && !failed && seconds" type="button" class="link" @click="playClip">
        {{ playingClip ? 'Pause' : 'Play selection' }}
      </button>
    </div>
    <template v-if="!locked && !original && duration > 0.001">
      <div class="film" v-if="video && !gif && !failed">
        <canvas ref="frames" width="1280" height="90" :class="{ drawn }" aria-hidden="true" />
        <div class="region" :style="{ left: (100 * start) / duration + '%', right: 100 * (1 - end / duration) + '%' }"></div>
        <button
          v-for="i in thumbCount"
          :key="i"
          type="button"
          :aria-label="'Seek to ' + clock(((i - 0.5) * duration) / thumbCount)"
          @click="seek(((i - 0.5) * duration) / thumbCount)"
        ></button>
      </div>
      <label v-for="side in ['start', 'end'] as const" :key="side" class="mark num">
        {{ side === 'start' ? 'Start' : 'End' }}
        <input
          type="range"
          :min="side === 'start' ? 0 : start + 0.001"
          :max="side === 'start' ? Math.max(0, end - 0.001) : duration"
          step="0.001"
          :value="side === 'start' ? start : end"
          :aria-valuetext="clock(side === 'start' ? start : end)"
          @input="trim(side, $event)"
        />
        {{ clock(side === 'start' ? start : end) }}
      </label>
      <div class="row">
        <span class="hint grow">{{
          batch ? 'Trim settings apply to every file.' : 'Adjust the range or enter exact seconds in More options.'
        }}</span>
        <button type="button" class="link" @click="settings = { ...settings, start: null, duration: null }">Reset trim</button>
      </div>
    </template>
  </section>
</template>

<style scoped>
.preview {
  display: grid;
  gap: 10px;
  padding: 16px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r-l);
}
.players {
  display: flex;
  gap: 12px;
  align-items: center;
}
figure {
  margin: 0;
  min-width: 0;
  flex: 1;
}
figcaption {
  display: flex;
  justify-content: space-between;
  margin-bottom: 8px;
}
video,
audio,
img {
  display: block;
  width: 100%;
  border-radius: 8px;
}
video,
img {
  height: clamp(140px, 28vh, 360px);
  object-fit: contain;
  background: #101613;
}
.film {
  position: relative;
  display: grid;
  grid-template-columns: repeat(8, 1fr);
  height: 44px;
  background: var(--stage);
  overflow: hidden;
  border-radius: 6px;
}
canvas,
.region {
  position: absolute;
  height: 100%;
  pointer-events: none;
}
canvas {
  width: 100%;
  opacity: 0;
}
.drawn {
  opacity: 1;
}
.region {
  border: 3px solid var(--action);
  box-shadow: 0 0 0 100vw #0008;
}
.film button {
  position: relative;
  cursor: pointer;
  background: transparent;
}
.film button:hover,
.film button:focus-visible {
  box-shadow: inset 0 0 0 2px white;
}
.mark {
  display: grid;
  grid-template-columns: 42px minmax(0, 1fr) max-content;
  align-items: center;
  gap: 10px;
}
input {
  width: 100%;
  cursor: pointer;
  accent-color: var(--action);
}
</style>
