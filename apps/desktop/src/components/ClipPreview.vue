<script setup lang="ts">
/** Only the visible clip gets a decoder. Media stays behind the broker's handle-based range protocol. */
import { computed, onUnmounted, ref, useTemplateRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { OutputFile } from '@/bindings/OutputFile';
import type { Operation } from '@/bindings/Operation';
import type { Values } from '@/lib/tools';
import { asError, call } from '@/lib/bridge';
import { brief, mediaUrl, type Shown } from '@/lib/clip';
import { bytes, explain } from '@/lib/format';
import { readParts, readTime, writeParts, writeTime } from '@/lib/media';
import { useVisible } from '@/lib/shortcuts';
import AppIcon from './AppIcon.vue';

const props = defineProps<{
  file: OpenedFile;
  output?: OutputFile;
  video: boolean;
  locked: boolean;
  batch: boolean;
  /** The settings hold a range, and parts to remove. */
  range: boolean;
  cuts: boolean;
  /** The request as it stands, when a short sample of it makes sense. */
  request: { step: Operation; extras: OpenedFile[] } | null;
}>();
const settings = defineModel<Values>({ required: true });
const on = useVisible();
const source = useTemplateRef<HTMLMediaElement>('source');
const loud = useTemplateRef<HTMLCanvasElement>('loud');
const details = computed(() => (props.file.info?.type === 'media' ? props.file.info.details : null));
const video = computed(() => (details.value ? !!details.value.videoTracks : props.video));
/** A light copy stands in for a file the player refuses. It begins at `from` and may cover only a stretch. */
const light = ref<(Shown & { from: number }) | null>(null);
const src = computed(() => light.value?.url ?? mediaUrl(props.file.handle));
const offset = computed(() => light.value?.from ?? 0);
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
      if (live) result.value = mediaUrl(h);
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
const removed = computed(() => (props.cuts && !original.value ? (readParts(String(settings.value.cuts ?? '')) ?? []) : []));
const end = computed(() =>
  original.value || !settings.value.duration
    ? duration.value
    : Math.min(duration.value, start.value + Number(settings.value.duration)),
);
/** How much of the source is kept from a moment on. */
function keptFrom(begin: number): number {
  let left = end.value - begin;
  let at = begin;
  for (const [a, b] of [...removed.value].sort((x, y) => x[0] - y[0])) {
    const [from, to] = [Math.max(a, at), Math.min(b, end.value)];
    if (to > from) left -= to - from;
    at = Math.max(at, b);
  }
  return Math.max(0, left);
}
const seconds = computed(() => keptFrom(start.value));
const estimate = computed(() => {
  const v = settings.value;
  if (!seconds.value || v.format === 'gif') return '';
  if (!props.range) return '';
  if (original.value) return v.mute ? '' : 'About ' + bytes(props.file.bytes);
  const step = props.request?.step;
  const limit = step?.op === 'media' ? step.settings.maxBytes : undefined;
  if (typeof limit === 'number' && limit > 0) return 'Target ' + bytes(limit);
  if (!props.video && ['flac', 'wav', 'aiff'].includes(String(v.format))) return '';
  if (props.video && !v.bitrateKbps) return 'Size depends on motion and detail';
  const tracks = props.video ? (v.mute ? 0 : (details.value?.audioTracks ?? 0)) : 1;
  const rates: Record<string, number> = { high: 192, small: 96, maximum: 64, email: 64, messaging: 80 };
  const audio = Number(v.audioKbps ?? rates[String(v.preset)] ?? 128) * tracks;
  return 'About ' + bytes(Math.round(((Number(v.bitrateKbps ?? 0) + audio) * 125 * seconds.value) / Number(v.speed ?? 1)));
});
const place = (time: number) => `${(100 * Math.min(time, duration.value)) / (duration.value || 1)}%`;
function seek(time: number) {
  const player = source.value;
  if (!player?.readyState) return;
  if (light.value && (time < offset.value || time > offset.value + player.duration)) {
    void lighten(time);
    return;
  }
  player.currentTime = Math.max(0, Math.min(time - offset.value, player.duration));
}
function setRange(a: number, b: number) {
  if (a >= b) return false;
  settings.value = { ...settings.value, start: a || null, duration: b === duration.value ? null : Number((b - a).toFixed(3)) };
  source.value?.pause();
  return true;
}
function trim(side: 'start' | 'end', value: number) {
  if (setRange(side === 'start' ? value : start.value, side === 'end' ? value : end.value)) seek(value);
}
/** Typing a time is the exact way; what makes no sense is put back. */
function typed(side: 'start' | 'end', event: Event) {
  const field = event.target as HTMLInputElement;
  const value = readTime(field.value);
  if (value !== null && value <= duration.value) trim(side, value);
  field.value = writeTime(side === 'start' ? start.value : end.value);
}
function removeRange() {
  const parts = [...removed.value, [start.value, end.value] as [number, number]].sort((a, b) => a[0] - b[0]);
  settings.value = { ...settings.value, cuts: writeParts(parts), start: null, duration: null };
}
function keep(i: number) {
  settings.value = { ...settings.value, cuts: writeParts(removed.value.filter((_, n) => n !== i)) };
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
/** Plays over the removed parts, as the result will. */
function checkEnd() {
  const player = source.value;
  if (!player || !playingClip.value) return;
  const now = player.currentTime + offset.value;
  if (now >= end.value) player.pause();
  else {
    const part = removed.value.find(([a, b]) => now >= a && now < b);
    if (part) seek(part[1]);
  }
}
function readDuration() {
  const player = source.value;
  // Some players run the sound of a picture they can't show.
  if (player instanceof HTMLVideoElement && details.value?.videoTracks && !player.videoWidth) failed.value = true;
  const t = player?.duration;
  if (t && Number.isFinite(t) && !light.value) measured.value = t;
}

/** Work that is only looked at: a light copy for the player, and a sample of the result. */
const busy = ref<'' | 'light' | 'sample'>(''),
  problem = ref('');
let job = '',
  generation = 0;
const release = (s: Shown | null) => s?.release();
async function look(kind: 'light' | 'sample', step: Operation, extras: OpenedFile[] = []): Promise<Shown | null> {
  const mine = ++generation;
  busy.value = kind;
  problem.value = '';
  try {
    const made = await brief(props.file, step, extras, (id) => {
      if (mine === generation) job = id;
      else cancel(id);
    });
    if (mine === generation) return made;
    release(made);
    return null;
  } catch (e) {
    const info = asError(e);
    if (mine === generation && info.code !== 'cancelled') problem.value = explain(info).title;
    return null;
  } finally {
    if (mine === generation) {
      busy.value = '';
      job = '';
    }
  }
}
const cancel = (job: string) => void call('cancel', { job }).catch(() => undefined);
const stop = () => {
  generation++;
  if (job) cancel(job);
  job = '';
  busy.value = '';
};
async function lighten(from: number) {
  if (busy.value) return;
  const begin = Math.max(0, Math.min(from, duration.value - 1));
  const made = await look('light', { op: 'media', format: 'webm', settings: { task: 'proxy', start: begin } });
  if (!made) return;
  release(light.value);
  light.value = { ...made, from: begin };
  failed.value = false;
}
const sample = ref<Shown | null>(null);
const sampleFailed = ref(false);
const pace = computed(() => Number(settings.value.speed ?? 1));
/** Rough, because one stretch of a film differs from another. */
const guess = ref('');
async function trySample() {
  const r = props.request;
  if (busy.value || !seconds.value || r?.step.op !== 'media') return;
  const now = (source.value?.currentTime ?? 0) + offset.value;
  const at = now > start.value && keptFrom(now) >= 5 * pace.value ? now : start.value;
  const length = Math.min(5, keptFrom(at) / pace.value);
  const step = { ...r.step, settings: { ...r.step.settings, preview: 5, previewAt: at } };
  invalidateSample();
  const mine = sampleVersion;
  const made = await look('sample', step, r.extras);
  if (!made) return;
  if (mine !== sampleVersion) return release(made);
  sampleFailed.value = false;
  sample.value = made;
  guess.value = `About ${bytes(Math.round((made.bytes / length) * (seconds.value / pace.value)))}`;
}
let sampleVersion = 0;
function invalidateSample() {
  sampleVersion++;
  if (busy.value === 'sample') stop();
  release(sample.value);
  sample.value = null;
}
const identity = (f: OpenedFile) => [f.handle, f.revision];
watch(() => JSON.stringify([identity(props.file), props.request?.step, props.request?.extras.map(identity)]), invalidateSample);
onUnmounted(() => {
  stop();
  release(light.value);
  invalidateSample();
});

const thumbCount = 12;
const film = ref<string[]>([]);
const wave = ref<number[]>([]);
watch(
  [() => props.file.handle, on],
  ([handle, visible]) => {
    if (!visible || gif.value) return;
    if (video.value && !film.value.length)
      void call('lookAtMedia', { handle, ask: { look: 'film', count: thumbCount, start: 0, end: 0 } })
        .then((v) => {
          film.value = v as string[];
        })
        .catch(() => undefined);
    if (details.value?.audioTracks && !wave.value.length)
      void call('lookAtMedia', { handle, ask: { look: 'wave', points: 600 } })
        .then((v) => {
          wave.value = v as number[];
        })
        .catch(() => undefined);
  },
  { immediate: true },
);
watch([loud, wave, on], ([canvas, levels]) => {
  const context = canvas?.getContext('2d');
  if (!canvas || !context || !levels.length) return;
  const { width, height } = canvas;
  context.clearRect(0, 0, width, height);
  context.fillStyle = getComputedStyle(canvas).color;
  const step = width / levels.length;
  levels.forEach((v, i) => {
    const h = Math.max(1, (v / 100) * height);
    context.fillRect(i * step, (height - h) / 2, Math.max(1, step - 0.6), h);
  });
});
</script>

<template>
  <section class="preview" v-if="on" aria-label="Media preview">
    <div class="players">
      <figure>
        <figcaption class="num"><strong>Original</strong> {{ bytes(file.bytes) }}</figcaption>
        <div v-if="failed" class="stack">
          <p class="muted">
            {{
              details?.readable === false
                ? `This player can’t show ${details.codec.toUpperCase()} video, and it can only be copied here.`
                : 'This player can’t show the file as it is. It can still be processed.'
            }}
          </p>
          <button
            v-if="!light && details?.readable !== false"
            type="button"
            class="btn"
            :disabled="!!busy"
            @click="lighten(start)"
          >
            {{ busy === 'light' ? 'Preparing…' : 'Prepare a preview' }}
          </button>
        </div>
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
      <figure v-if="!output && sample">
        <figcaption class="num"><strong>Estimated full file from sample</strong> {{ guess }}</figcaption>
        <p v-if="sampleFailed" class="muted">This player can’t show the sample. The size is an estimate from it.</p>
        <img v-else-if="settings.format === 'gif'" :src="sample.url" alt="Sample animation" />
        <component
          v-else
          :is="props.video ? 'video' : 'audio'"
          :src="sample.url"
          controls
          playsinline
          preload="metadata"
          aria-label="Sample of the result"
          @error="sampleFailed = true"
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
    <p v-if="light" class="hint">
      A light copy is shown{{ offset ? `, from ${writeTime(offset)}` : '' }}. The original is used for the result.
    </p>
    <p v-if="problem" class="note warn" role="status"><AppIcon name="warning" :size="18" />{{ problem }}</p>
    <div class="row num" v-if="duration">
      <strong>{{ writeTime(seconds) }}</strong>
      <span v-if="!output" class="muted grow">{{ estimate }}</span>
      <button v-if="!gif && !failed && seconds" type="button" class="link" @click="playClip">
        {{ playingClip ? 'Pause' : 'Play selection' }}
      </button>
      <button v-if="busy" type="button" class="link" @click="stop">Cancel</button>
      <button v-if="!output && !locked && request" type="button" class="link" :disabled="!!busy" @click="trySample">
        {{ busy === 'sample' ? 'Making a sample…' : 'Try 5 seconds' }}
      </button>
    </div>
    <div v-if="duration > 0.001 && (film.length || wave.length)" class="line">
      <div v-if="film.length" class="film">
        <img v-for="(p, i) in film" :key="i" :src="p || undefined" alt="" />
      </div>
      <canvas v-if="wave.length" ref="loud" class="loud" width="1200" height="60" aria-hidden="true" />
      <template v-if="!locked && !original">
        <span v-for="(p, i) in removed" :key="i" class="gone" :style="{ left: place(p[0]), width: place(p[1] - p[0]) }"></span>
        <span
          v-if="range"
          class="region"
          :style="{ left: place(start), right: 100 * (1 - Math.min(end, duration) / duration) + '%' }"
        ></span>
      </template>
      <div v-if="!gif && !failed" class="stops">
        <button
          v-for="i in thumbCount"
          :key="i"
          type="button"
          :aria-label="'Seek to ' + writeTime(((i - 0.5) * duration) / thumbCount)"
          @click="seek(((i - 0.5) * duration) / thumbCount)"
        ></button>
      </div>
    </div>
    <template v-if="range && !locked && !original && duration > 0.001">
      <div v-for="side in ['start', 'end'] as const" :key="side" class="mark num">
        <span aria-hidden="true">{{ side === 'start' ? 'Start' : 'End' }}</span>
        <input
          type="range"
          :aria-label="side === 'start' ? 'Start' : 'End'"
          :min="side === 'start' ? 0 : start + 0.001"
          :max="side === 'start' ? Math.max(0, end - 0.001) : duration"
          step="0.001"
          :value="side === 'start' ? start : end"
          :aria-valuetext="writeTime(side === 'start' ? start : end)"
          @input="trim(side, ($event.target as HTMLInputElement).valueAsNumber)"
        />
        <input
          class="input time"
          :aria-label="side === 'start' ? 'Start time' : 'End time'"
          :value="writeTime(side === 'start' ? start : end)"
          @change="typed(side, $event)"
        />
      </div>
      <ul v-if="removed.length" class="parts" aria-label="Removed parts">
        <li v-for="(p, i) in removed" :key="i" class="num">
          {{ writeTime(p[0]) }} – {{ writeTime(p[1])
          }}<button type="button" class="icon-btn" :aria-label="`Keep ${writeTime(p[0])} to ${writeTime(p[1])}`" @click="keep(i)">
            <AppIcon name="close" :size="14" />
          </button>
        </li>
      </ul>
      <div class="row">
        <span class="hint grow">{{
          batch ? 'These times apply to every file.' : cuts ? 'Keep this range, or take it out and mark the next one.' : ''
        }}</span>
        <button v-if="cuts" type="button" class="link" :disabled="start === 0 && end === duration" @click="removeRange">
          Remove this range
        </button>
        <button type="button" class="link" @click="settings = { ...settings, start: null, duration: null }">Reset range</button>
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
.line {
  position: relative;
  overflow: hidden;
  border-radius: 6px;
  background: var(--stage);
}
.film {
  display: grid;
  grid-template-columns: repeat(12, minmax(0, 1fr));
  height: 44px;
}
.film img {
  width: 100%;
  height: 44px;
  object-fit: cover;
  border-radius: 0;
  background: none;
}
.loud {
  display: block;
  width: 100%;
  height: 34px;
  color: var(--action);
}
.region,
.gone,
.stops {
  position: absolute;
  inset-block: 0;
}
.region {
  border: 3px solid var(--action);
  border-radius: 6px;
  box-shadow: 0 0 0 100vw #0008;
  pointer-events: none;
}
.gone {
  background: repeating-linear-gradient(135deg, var(--danger) 0 3px, transparent 3px 8px);
  opacity: 0.75;
  pointer-events: none;
}
.stops {
  inset-inline: 0;
  display: grid;
  grid-template-columns: repeat(12, 1fr);
}
.stops button {
  cursor: pointer;
  background: transparent;
}
.stops button:hover,
.stops button:focus-visible {
  box-shadow: inset 0 0 0 2px var(--focus);
}
.parts {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.parts li {
  display: flex;
  align-items: center;
  gap: 2px;
  padding-left: 10px;
  font-size: 12.5px;
  background: var(--sunken);
  border-radius: 99px;
}
.mark {
  display: grid;
  grid-template-columns: 42px minmax(0, 1fr) 92px;
  align-items: center;
  gap: 10px;
}
input[type='range'] {
  width: 100%;
  cursor: pointer;
  accent-color: var(--action);
}
.time {
  min-height: 28px;
  padding: 2px 8px;
  text-align: right;
}
</style>
