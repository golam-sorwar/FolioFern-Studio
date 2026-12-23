<script setup lang="ts">
/** Reads the document, a page or chosen words aloud with voices already on this computer. */
import { computed, inject, onMounted, onUnmounted, ref, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import AppIcon from '@/components/AppIcon.vue';
import SliderField from '@/components/SliderField.vue';
import { editorKey, readingOrderBlocks, sentenceArea, splitSentences } from '@/lib/editor';
import { union } from '@/lib/objects';
const ed = inject(editorKey)!;
const emit = defineEmits<{ recognise: [] }>();

type Part = { page: number; text: string; area: Area };
type State = 'idle' | 'loading' | 'playing' | 'paused';

const supported = ref(
    typeof window !== 'undefined' && 'speechSynthesis' in window && typeof SpeechSynthesisUtterance !== 'undefined',
  ),
  voices = ref<SpeechSynthesisVoice[]>([]),
  scope = ref<'selection' | 'page' | 'forward' | 'document'>('page'),
  voiceName = ref(''),
  rate = ref(1),
  state = ref<State>('idle'),
  current = ref<Part | null>(null),
  message = ref(''),
  noText = ref(false),
  language = computed(() => ed.info.value.language ?? '');

let run = 0,
  queue: Part[] = [],
  plan: number[] = [],
  at = 0,
  readAny = false;

function loadVoices() {
  if (!supported.value) return;
  try {
    voices.value = window.speechSynthesis.getVoices();
  } catch {
    voices.value = [];
  }
}
function speechProblem(code: string): string {
  if (code === 'not-allowed')
    return 'The system didn’t allow reading aloud just now. Check the window’s sound permission and try again.';
  if (code === 'synthesis-unavailable' || code === 'synthesis-failed')
    return 'No voice is installed for reading aloud on this computer.';
  if (code === 'language-unavailable' || code === 'voice-unavailable')
    return 'The chosen voice isn’t available for this text. Try the system default voice or another one.';
  return 'Reading aloud stopped. Try again or choose another voice.';
}
async function pageParts(page: number): Promise<Part[]> {
  const c = ed.contents.get(page) ?? (await ed.load(page));
  if (!c) return [];
  const out: Part[] = [];
  for (const b of readingOrderBlocks(c.blocks)) {
    if (!b.text.trim()) continue;
    for (const s of splitSentences(b.text)) out.push({ page, text: s.text, area: sentenceArea(b, s.from, s.to) });
  }
  return out;
}
async function nextPart(): Promise<Part | null> {
  if (queue.length) return queue.shift()!;
  while (at < plan.length) {
    const page = plan[at++]!,
      parts = await pageParts(page);
    if (parts.length) {
      queue = parts.slice(1);
      return parts[0]!;
    }
  }
  return null;
}
function finish(empty: boolean) {
  state.value = 'idle';
  current.value = null;
  ed.speechMark.value = null;
  if (empty) {
    message.value = 'No readable text was found here. Scanned pages need text recognition first.';
    noText.value = true;
  }
}
async function speakNext(mine: number) {
  if (mine !== run) return;
  const part = await nextPart();
  if (mine !== run) return;
  if (!part) {
    finish(!readAny);
    return;
  }
  readAny = true;
  current.value = part;
  ed.speechMark.value = { page: part.page, area: part.area, text: part.text };
  if (part.page !== ed.current.value) ed.reveal(part.page, Math.max(0, part.area.y - 100));
  const u = new SpeechSynthesisUtterance(part.text),
    voice = voices.value.find((v) => v.voiceURI === voiceName.value || v.name === voiceName.value);
  u.rate = rate.value;
  if (voice) {
    u.voice = voice;
    u.lang = voice.lang;
  } else if (language.value) u.lang = language.value;
  u.onend = () => {
    if (mine !== run) return;
    void speakNext(mine);
  };
  u.onerror = (ev) => {
    if (mine !== run) return;
    if (ev.error === 'canceled' || ev.error === 'interrupted') return;
    state.value = 'idle';
    current.value = null;
    ed.speechMark.value = null;
    message.value = speechProblem(ev.error);
  };
  state.value = 'playing';
  try {
    window.speechSynthesis.speak(u);
  } catch {
    state.value = 'idle';
    ed.speechMark.value = null;
    message.value = speechProblem('synthesis-failed');
  }
}
function start() {
  if (!supported.value) return;
  loadVoices();
  const mine = ++run;
  try {
    window.speechSynthesis.cancel();
  } catch {
    // Nothing is being spoken.
  }
  queue = [];
  plan = [];
  at = 0;
  readAny = false;
  current.value = null;
  message.value = '';
  noText.value = false;
  ed.speechMark.value = null;
  if (scope.value === 'selection') {
    const s = ed.selected.value;
    if (!s || !s.text.trim()) {
      state.value = 'idle';
      message.value = 'Select some words on the page first, or choose a page or the document.';
      return;
    }
    const box = union(s.areas);
    queue = splitSentences(s.text).map((x) => ({ page: s.page, text: x.text, area: box }));
    if (!queue.length) {
      state.value = 'idle';
      message.value = 'There is no readable text in the selection.';
      return;
    }
  } else {
    const count = ed.info.value.pages.length;
    if (!count) return;
    if (scope.value === 'page') plan = [Math.min(ed.current.value, count - 1)];
    else if (scope.value === 'forward') plan = Array.from({ length: count - ed.current.value }, (_, i) => ed.current.value + i);
    else plan = Array.from({ length: count }, (_, i) => i);
  }
  state.value = 'loading';
  void speakNext(mine);
}
function pause() {
  if (state.value !== 'playing') return;
  try {
    window.speechSynthesis.pause();
    state.value = 'paused';
  } catch {
    // Leave the state as it was when the system refuses to pause.
  }
}
function resume() {
  if (state.value !== 'paused') return;
  try {
    window.speechSynthesis.resume();
    state.value = 'playing';
  } catch {
    // Leave paused.
  }
}
function stop() {
  run++;
  try {
    window.speechSynthesis?.cancel();
  } catch {
    // Nothing is being spoken.
  }
  queue = [];
  plan = [];
  at = 0;
  current.value = null;
  ed.speechMark.value = null;
  state.value = 'idle';
  message.value = '';
  noText.value = false;
}
watch(scope, () => {
  if (state.value !== 'idle') stop();
});
watch(
  () => ed.tab.session.version,
  () => {
    if (state.value !== 'idle') stop();
  },
);
onMounted(() => {
  if (!supported.value) return;
  loadVoices();
  try {
    window.speechSynthesis.addEventListener('voiceschanged', loadVoices);
  } catch {
    // Older systems list their voices once.
  }
});
onUnmounted(() => {
  try {
    window.speechSynthesis?.removeEventListener('voiceschanged', loadVoices);
  } catch {
    // No listener was added.
  }
  stop();
});
defineExpose({ stop, playing: () => state.value !== 'idle' });
</script>
<template>
  <section class="aloud stack" aria-label="Read aloud">
    <div class="row">
      <h3 class="grow">Read aloud</h3>
      <span class="hint">Offline</span>
    </div>
    <div v-if="!supported" class="note warn" role="status">
      <AppIcon name="info" :size="18" />
      <span>Reading aloud isn’t available in this window. Use your computer’s own read-aloud tool, or export the text.</span>
    </div>
    <template v-else>
      <label class="field">
        <span class="label">Read</span>
        <select v-model="scope" class="select">
          <option v-if="ed.selected.value" value="selection">Selected text</option>
          <option value="page">This page</option>
          <option value="forward">From this page to the end</option>
          <option value="document">Whole document</option>
        </select>
      </label>
      <label class="field">
        <span class="label">Voice</span>
        <select v-model="voiceName" class="select">
          <option value="">System default{{ language ? ` (${language})` : '' }}</option>
          <option v-for="v in voices" :key="v.voiceURI || v.name" :value="v.voiceURI || v.name">
            {{ v.name }} — {{ v.lang }}{{ v.default ? ' (default)' : '' }}
          </option>
        </select>
      </label>
      <p v-if="!voices.length" class="hint">
        No installed voices were listed. Playing uses the system voice{{ language ? ` for ${language}` : '' }}.
      </p>
      <p v-else-if="language" class="hint">Document language: {{ language }}</p>
      <SliderField v-model="rate" label="Speaking speed" :min="0.5" :max="2" :step="0.1" unit="×" />
      <div class="row">
        <button v-if="state === 'idle'" type="button" class="btn primary" @click="start">
          <AppIcon name="play" :size="16" />Read aloud
        </button>
        <button v-else-if="state === 'paused'" type="button" class="btn primary" @click="resume">
          <AppIcon name="play" :size="16" />Resume
        </button>
        <button v-else type="button" class="btn primary" :disabled="state === 'loading'" @click="pause">
          <AppIcon name="pause" :size="16" />Pause
        </button>
        <button type="button" class="btn" :disabled="state === 'idle'" @click="stop">
          <AppIcon name="close" :size="16" />Stop
        </button>
      </div>
      <p v-if="state === 'loading'" class="hint" role="status">Getting the text ready…</p>
      <p v-else-if="message" class="note warn" role="status">
        <span>{{ message }}</span>
        <button v-if="noText" type="button" class="link" @click="emit('recognise')">Recognise text</button>
      </p>
      <p v-else-if="state !== 'idle' && current" class="sentence" role="status">
        <mark>{{ current.text }}</mark>
        <span class="hint">Page {{ ed.info.value.pages[current.page]?.label ?? current.page + 1 }}</span>
      </p>
      <p v-else class="hint">Reads in the document’s order. Scanned pages need text recognition first.</p>
    </template>
  </section>
</template>
<style scoped>
.aloud {
  gap: 9px;
}
.sentence {
  display: grid;
  gap: 3px;
  font-size: 13px;
  line-height: 1.45;
}
.sentence mark {
  background: rgb(255 216 77 / 0.45);
  color: inherit;
  padding: 0 2px;
  border-radius: 3px;
  overflow-wrap: anywhere;
}
</style>
