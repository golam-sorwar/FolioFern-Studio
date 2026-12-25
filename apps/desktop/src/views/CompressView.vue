<script setup lang="ts">
/** Compress one picture and judge the result against the original before saving. */
import { computed, reactive, ref, watch } from 'vue';
import type { ImageFormat } from '@/bindings/ImageFormat';
import type { ImageInfo } from '@/bindings/ImageInfo';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import AppIcon from '@/components/AppIcon.vue';
import CompareSplit from '@/components/CompareSplit.vue';
import CopyResult from '@/components/CopyResult.vue';
import FileList from '@/components/FileList.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import SizeLimit from '@/components/SizeLimit.vue';
import SliderField from '@/components/SliderField.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import { usePictureSide } from '@/components/StudioCompare.vue';
import { useCandidate } from '@/lib/candidate';
import { bytes, change, exact, explain, note } from '@/lib/format';
import { hint, useShortcuts } from '@/lib/shortcuts';
import { openTool } from '@/lib/store';
const props = defineProps<{ files: OpenedFile[] }>();
const files = ref<OpenedFile[]>(props.files.slice(0, 1)),
  file = computed(() => files.value.find((f) => f.handle && !f.error && f.info?.type === 'image') ?? null);
const info = computed(() => (file.value?.info?.type === 'image' ? (file.value.info as ImageInfo) : null));
const more = ref(false);
type Goal = 'smart' | 'limit' | 'lossless';
const v = reactive({
  goal: 'smart' as Goal,
  format: 'same' as ImageFormat | 'same',
  quality: 80,
  limit: 200_000 as number | null,
  floor: 45,
  shrink: false,
  background: '#ffffff',
  chroma: false,
  details: true,
});
const encodable: Partial<Record<string, ImageFormat>> = {
  jpeg: 'jpeg',
  png: 'png',
  webp: 'webp',
  avif: 'avif',
  tiff: 'tiff',
  gif: 'gif',
  bmp: 'png',
};
const format = computed<ImageFormat>(() => {
  if (v.format !== 'same') return v.format;
  const f = encodable[info.value?.format ?? ''] ?? 'jpeg';
  return f;
});
/** Formats that can hold exactly the same pixels; a JPG can only be repacked as a JPG. */
const holds = computed(
  () => !(format.value === 'avif' || (format.value === 'jpeg' && info.value?.format !== 'jpeg' && !!info.value)),
);
const goals: { value: Goal; label: string }[] = [
  { value: 'smart', label: 'Quality' },
  { value: 'limit', label: 'Size limit' },
  { value: 'lossless', label: 'Lossless' },
];
const steps = computed<Operation[]>(() => [
  { op: 'orient', mode: 'auto' },
  { op: 'metadata', policy: v.details ? 'remove-personal' : 'preserve' },
  {
    op: 'encode',
    format: format.value,
    background: v.background,
    fullChroma: v.chroma || undefined,
    ...(v.goal === 'lossless'
      ? { lossless: true }
      : v.goal === 'limit'
        ? { maxBytes: v.limit ?? undefined, minQuality: v.floor, allowResize: v.shrink }
        : { quality: v.quality }),
  },
]);
const blocked = computed(() =>
  v.goal === 'limit' && !v.limit
    ? 'Enter a size limit.'
    : v.goal === 'lossless' && !holds.value
      ? `${format.value === 'avif' ? 'AVIF' : 'JPG'} can’t be saved without loss here. Choose WebP or PNG.`
      : '',
);
const {
  output: draft,
  error,
  working,
  saving,
  touch,
  save,
  ready,
  stop,
} = useCandidate(() =>
  file.value && !blocked.value ? { file: file.value, steps: steps.value, pattern: '{stem}-compressed.{ext}' } : null,
);
watch(file, () => {
  if (info.value && !encodable[info.value.format] && v.goal === 'lossless') v.goal = 'smart';
});
watch(
  [file, steps, blocked],
  () => {
    if (blocked.value || !file.value) {
      stop();
      draft.value = null;
      error.value = null;
    } else touch();
  },
  { immediate: true },
);
const output = computed(() => (working.value || error.value ? null : draft.value));
const { side: left, problem: beforeError } = usePictureSide(() => file.value, 'Original');
const { side: right, problem: afterError } = usePictureSide(() => output.value, 'Export preview');
useShortcuts({
  save: () => {
    if (ready.value) void save();
  },
  'save-as': () => {
    if (ready.value) void save();
  },
});
</script>
<template>
  <div class="compress split">
    <h1 v-if="file" class="sr">Compress image</h1>
    <div v-if="!file" class="start">
      <header>
        <h1>Compress image</h1>
        <p class="muted">Make a picture smaller and compare it closely before you save.</p>
      </header>
      <FileList v-model="files" :kinds="['image']" title="Add an image" />
    </div>
    <CompareSplit v-else-if="left" :before="left" :after="right" />
    <div v-else class="wait" />
    <aside v-if="file && info" class="panel">
      <div class="settings scroll stack">
        <div class="stack tight">
          <h2 class="clip" :title="file.name">{{ file.name }}</h2>
          <p class="muted num">{{ info.width }} × {{ info.height }}, {{ bytes(file.bytes) }}</p>
          <button type="button" class="link start" @click="files = []">Choose another image</button>
        </div>
        <SegmentedControl v-model="v.goal" label="Compression goal" :options="goals" />
        <SliderField v-if="v.goal === 'smart'" v-model="v.quality" label="Quality" :min="10" :max="100" :rest="80" />
        <div v-else-if="v.goal === 'limit'" class="field">
          <span class="label">Largest file allowed</span
          ><SizeLimit v-model="v.limit" label="Largest file allowed" :invalid="!v.limit" />
        </div>
        <p v-else class="muted">Every pixel stays identical. JPG files are repacked without decoding them again.</p>
        <label class="field"
          ><span class="label">Format</span
          ><select v-model="v.format" class="select">
            <option value="same">Keep {{ format === 'jpeg' && !encodable[info.format] ? 'as JPG' : 'the same' }}</option>
            <option value="jpeg">JPG</option>
            <option value="png">PNG</option>
            <option value="webp">WebP</option>
            <option value="avif">AVIF</option>
          </select></label
        >
        <button type="button" class="link start" :aria-expanded="more" @click="more = !more">
          {{ more ? 'Fewer options' : 'More options' }}
        </button>
        <template v-if="more">
          <SliderField
            v-if="v.goal === 'limit'"
            v-model="v.floor"
            label="Lowest quality allowed"
            :min="10"
            :max="95"
            :rest="45"
          />
          <ToggleSwitch
            v-if="v.goal === 'limit'"
            v-model="v.shrink"
            label="Allow smaller dimensions"
            hint="Only if quality alone can’t meet the limit"
          />
          <ToggleSwitch
            v-if="format === 'jpeg' && v.goal !== 'lossless'"
            v-model="v.chroma"
            label="Keep full colour detail"
            hint="Sharper coloured text, larger file"
          />
          <ToggleSwitch v-model="v.details" label="Remove personal details" hint="Location, camera and author information" />
        </template>
        <div v-if="beforeError || afterError" class="note bad" role="alert">{{ beforeError || afterError }}</div>
        <div v-if="blocked" class="note warn"><AppIcon name="info" :size="18" />{{ blocked }}</div>
        <div v-if="error && !working" class="note bad" role="alert">
          <AppIcon name="warning" :size="18" />
          <div>
            <strong>{{ explain(error).title }}</strong><br />{{ explain(error).next }}
          </div>
        </div>
        <div v-for="w in output?.facts.warnings ?? []" :key="w.code" class="note">
          <AppIcon name="info" :size="18" />{{ note(w) }}
        </div>
      </div>
      <footer class="stack">
        <div class="total" aria-live="polite">
          <div class="grow">
            <div class="big num">{{ output ? bytes(output.facts.bytes) : working ? 'Updating preview…' : 'No result' }}</div>
            <div class="muted num">
              {{ output ? `${exact(output.facts.bytes)}, ${change(file.bytes, output.facts.bytes).toLowerCase()}` : '\u00a0' }}
            </div>
          </div>
        </div>
        <div class="progress unknown" :class="{ hide: !working }"><i /></div>
        <button type="button" class="btn primary big wide" :disabled="!ready" :title="hint('save')" @click="save">
          <AppIcon name="save" />{{ saving ? 'Saving…' : 'Save a copy' }}
        </button>
        <CopyResult v-if="output" :handle="output.handle" :disabled="!ready" />
        <button type="button" class="link centre" @click="openTool('batch')">Compress many images at once</button>
      </footer>
    </aside>
  </div>
</template>
<style scoped>
.compress {
  height: 100%;
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
}
.start {
  display: flex;
  flex-direction: column;
  gap: 20px;
  padding: 28px 32px 32px;
  min-height: 0;
}
.start.link {
  padding: 0;
  display: inline;
  justify-self: start;
}
.wait {
  background: var(--stage);
}
.panel {
  width: 312px;
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--panel);
  border-left: 1px solid var(--line);
}
.settings {
  flex: 1;
  padding: 22px 20px;
  gap: 18px;
}
.tight {
  gap: 2px;
}
footer {
  padding: 16px 20px 20px;
  border-top: 1px solid var(--line);
}
.big.num {
  font: 600 26px/1.15 var(--display);
  letter-spacing: -0.015em;
}
.progress {
  height: 3px;
}
.hide {
  visibility: hidden;
}
.centre {
  justify-self: center;
}
@media (max-width: 1100px) {
  .panel {
    width: 284px;
  }
}
</style>
