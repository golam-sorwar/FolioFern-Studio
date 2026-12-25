<script setup lang="ts">
/** Screen pictures and recordings, and reading, measuring and covering up what is in a picture. */
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import type { Point } from '@/bindings/Point';
import AreaDraw from '@/components/AreaDraw.vue';
import LanguageField from '@/components/LanguageField.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import ToolShell from '@/components/ToolShell.vue';
import { call, draw } from '@/lib/bridge';
import {
  application,
  colourAt,
  createRecorder,
  distance,
  duration,
  mediaProblem,
  support,
  takePicture,
  textOf,
  webview,
  type Colour,
  type Host,
  type Sink,
} from '@/lib/capture';
import { exportOnce } from '@/lib/candidate';
import { mediaUrl } from '@/lib/clip';
import { bytes, explain } from '@/lib/format';
import { unsure } from '@/lib/review';
import {
  dropJob,
  finished,
  identify,
  notify,
  openFiles,
  openTool,
  rememberLanguages,
  report,
  settings,
  tabs,
  track,
  unsaved,
} from '@/lib/store';

const props = defineProps<{ id: string; files?: OpenedFile[]; host?: Host; sink?: Sink }>();
const host = props.host ?? webview(),
  sink = props.sink ?? application,
  can = support(host);
const section = ref<'screen' | 'picture'>(props.files?.length ? 'picture' : 'screen');
let gone = false;
/** Files that another tool now works on stay until the application closes. */
const handed = new Set<string>();
const saved = (file: OpenedFile) =>
  notify('Saved', file.name, 'info', {
    label: 'Show in folder',
    run: () => void call('revealFile', { handle: file.handle }).catch(report),
  });

/* ── A picture of the screen ── */

const delay = ref(0),
  shooting = ref(false),
  countdown = ref(0),
  shotProblem = ref('');
let abandon = false;
async function shoot() {
  if (shooting.value || unsavedShot.value) return;
  shooting.value = true;
  abandon = false;
  shotProblem.value = '';
  try {
    const shot = await takePicture(
      host,
      sink,
      delay.value,
      (left) => (countdown.value = left),
      () => abandon || gone,
    );
    if (!shot) return;
    if (gone) return void sink.drop(shot.take);
    await show(shot.file, shot.take);
    section.value = 'picture';
  } catch (e) {
    const ours = typeof e === 'object' && e !== null && 'info' in e;
    if (ours) report(e);
    else shotProblem.value = mediaProblem(e, 'screen');
  } finally {
    shooting.value = false;
  }
}

/* ── Recording ── */

const recorder = createRecorder(host, sink),
  rec = recorder.state,
  microphone = ref(false),
  computer = ref(false),
  onlyArea = ref(false),
  videoArea = ref<Area | null>(null),
  recordingSaved = ref(false),
  unplayable = ref(false),
  never = ref(false);
const running = computed(() => ['asking', 'choosing', 'starting', 'recording', 'paused', 'saving'].includes(rec.phase));
/** What the choice in the system's chooser really gave. */
const sound = computed(() => {
  if (rec.phase === 'idle' || rec.phase === 'asking') return null;
  const over = rec.phase === 'saving' || rec.phase === 'done',
    data = rec.phase === 'recording' || rec.phase === 'paused';
  const computerSound = {
    off: 'off',
    on: over ? 'recorded' : data ? 'being recorded' : 'shared',
    missing: over
      ? 'not recorded'
      : 'not being recorded. The choice came without sound: share a whole screen and turn on its sound option',
  }[rec.computer];
  return { computerSound, microphone: rec.microphone ? 'on' : 'off', missing: rec.computer === 'missing' };
});
const says = computed(
  () =>
    ({
      idle: 'Nothing is being recorded.',
      asking: 'Waiting for you to choose what to share…',
      choosing: 'Choose the area to record.',
      starting: 'Starting…',
      recording: 'Recording',
      paused: 'Paused',
      saving: 'Finishing the recording…',
      done: 'Recorded',
    })[rec.phase],
);
let timer = 0;
/** Set while the person is asked whether what was recorded may go. */
const dropping = ref(false);
function cancelRecording() {
  if (rec.phase === 'recording' || rec.phase === 'paused') dropping.value = true;
  else void recorder.cancel();
}
function dropRecording() {
  dropping.value = false;
  void recorder.cancel();
}
watch(
  () => rec.phase,
  (phase) => {
    clearInterval(timer);
    // It can end by itself while the question is up, and is then kept.
    if (phase !== 'recording' && phase !== 'paused') dropping.value = false;
    if (phase === 'recording') timer = window.setInterval(recorder.tick, 250);
    // The tab says so too, because recording goes on while another tab is in front.
    const tab = tabs.find((t) => t.id === props.id);
    if (tab) tab.title = phase === 'recording' ? '● Recording' : phase === 'paused' ? 'Recording paused' : 'Capture and record';
  },
);
function record() {
  const last = rec.result?.take;
  recordingSaved.value = false;
  unplayable.value = false;
  videoArea.value = null;
  void recorder.start({
    microphone: microphone.value && !can.microphone,
    computer: computer.value && !can.sound,
    area: onlyArea.value && !can.area,
  });
  // It has been saved, and a long recording is large. Another tool may still be using it.
  if (last && !handed.has(last)) void sink.drop(last).catch(() => undefined);
}
const savingTakes = ref(new Set<string>());
async function saveTake(take: string | undefined) {
  if (!take || savingTakes.value.has(take)) return;
  savingTakes.value.add(take);
  try {
    const file = await sink.save(take);
    if (!file) return;
    // The chooser may return after the person discarded this capture and made another.
    if (rec.result?.take === take) recordingSaved.value = true;
    if (picture.value?.take === take) pictureSaved.value = true;
    saved(file);
  } catch (e) {
    report(e);
  } finally {
    savingTakes.value.delete(take);
  }
}
function handOn(tool: 'convert-video' | 'repair-media', values: Record<string, string> = {}) {
  if (!rec.result) return;
  handed.add(rec.result.take);
  openTool(tool, [rec.result.file], values);
}
const middle = ([w, h]: [number, number]): Area => ({
  x: Math.round(w / 4),
  y: Math.round(h / 4),
  w: Math.max(1, Math.round(w / 2)),
  h: Math.max(1, Math.round(h / 2)),
});
function discardRecording() {
  // A tool that was given the recording still needs it.
  if (rec.result && handed.has(rec.result.take)) recorder.reset();
  else void recorder.cancel();
}

/* ── The picture ── */

interface Shown {
  file: OpenedFile;
  session: string;
  full: [number, number];
  width: number;
  data: Uint8ClampedArray;
  /** Set for a picture of the screen, which is only kept once it is saved. */
  take?: string;
}
const picture = shallowRef<Shown | null>(null),
  pictureSaved = ref(false),
  opening = ref(false),
  problem = ref(''),
  canvas = useTemplateRef<HTMLCanvasElement>('canvas');
const unsavedShot = computed(() => !!picture.value?.take && !pictureSaved.value);
const close = (session: string) => void call('close', { session }).catch(() => undefined);
function forget() {
  const p = picture.value;
  if (!p) return;
  close(p.session);
  if (p.take && !handed.has(p.take)) void sink.drop(p.take).catch(() => undefined);
  picture.value = null;
  problem.value = '';
  clearTools();
}
async function show(file: OpenedFile, take?: string) {
  opening.value = true;
  problem.value = '';
  try {
    const known = await identify(file);
    if (known.error) {
      const x = explain(known.error);
      problem.value = `${known.name}: ${x.title}. ${x.next}`;
      return;
    }
    if (known.info?.type !== 'image') {
      problem.value = `${known.name} is not a picture.`;
      return;
    }
    const { session } = await call('open', { handle: known.handle });
    let pixels;
    try {
      pixels = await draw('preview', { session, steps: [], max: 4096, extras: [] });
    } catch (e) {
      close(session);
      throw e;
    }
    if (gone) return close(session);
    forget();
    pictureSaved.value = false;
    picture.value = { file: known, session, full: pixels.full, width: pixels.width, data: pixels.data, take };
    await nextTick();
    const c = canvas.value;
    if (c) {
      c.width = pixels.width;
      c.height = pixels.height;
      c.getContext('2d')?.putImageData(new ImageData(pixels.data, pixels.width, pixels.height), 0, 0);
    }
  } catch (e) {
    report(e);
  } finally {
    opening.value = false;
  }
}
async function pick() {
  try {
    const file = (await call('pickFiles', { many: false, kinds: ['image'] }))[0];
    if (file) await show(file);
  } catch (e) {
    report(e);
  }
}
/** The picture studio does the marking, so that covered parts are removed by the same code everywhere. */
async function edit(mode: 'mark' | 'crop') {
  const p = picture.value;
  if (!p) return;
  if (p.take) handed.add(p.take);
  await openFiles([p.file], mode);
}
/* ── A part of the picture ── */

const area = ref<Area | null>(null),
  cutting = ref(false);
/** The picture engine cuts the area out, so the rest of the picture is in neither result. */
const areaSteps = (a: Area): Operation[] => [
  { op: 'orient', mode: 'auto' },
  { op: 'crop', x: a.x, y: a.y, width: a.w, height: a.h },
  { op: 'metadata', policy: 'remove-personal' },
  { op: 'encode', format: 'png' },
];
const areaName = (name: string) => `${name.replace(/(.)\.[^.]{1,8}$/, '$1')}-area.png`;
async function saveArea() {
  const p = picture.value;
  if (!p || !area.value || cutting.value) return;
  cutting.value = true;
  await exportOnce(p.file.handle, areaSteps(area.value), areaName(p.file.name));
  cutting.value = false;
}
async function annotateArea() {
  const p = picture.value;
  if (!p || !area.value || cutting.value) return;
  cutting.value = true;
  let job = '';
  try {
    job = await call('start', {
      request: {
        schema: 1,
        inputs: [{ handle: p.file.handle, revision: '' }],
        steps: areaSteps(area.value),
        pattern: areaName(p.file.name).replace(/[{}]/g, ''),
        resource: settings.resource,
      },
    });
    await track(job);
    const item = (await finished(job)).items[0],
      output = item?.outputs[0];
    if (output) await openFiles([await call('useOutput', { handle: output.handle, keep: true })], 'mark');
    else if (item?.error) report(item.error);
  } catch (e) {
    report(e);
  } finally {
    if (job) void dropJob(job);
    cutting.value = false;
  }
}

/* ── Colour and distance, in the pixels of the picture ── */

const tool = ref<'colour' | 'measure' | 'area'>('colour'),
  pointer = ref<Point | null>(null),
  picked = ref<Colour | null>(null),
  marks = ref<Point[]>([]);
const measured = computed(() => (marks.value.length === 2 ? distance(marks.value[0]!, marks.value[1]!) : null));
function place(at: Point) {
  const p = picture.value;
  if (!p || tool.value === 'area') return;
  pointer.value = at;
  if (tool.value === 'measure') {
    marks.value = marks.value.length === 1 ? [marks.value[0]!, at] : [at];
    return;
  }
  // A very large picture is shown reduced, and its colours are read from what is shown.
  const k = p.width / p.full[0];
  picked.value = colourAt(p.data, p.width, Math.floor(at.x * k), Math.floor(at.y * k));
}
function clicked(e: MouseEvent) {
  const p = picture.value,
    r = canvas.value?.getBoundingClientRect();
  if (!p || !r?.width || !r.height) return;
  const clamp = (v: number, size: number) => Math.min(size - 1, Math.max(0, Math.floor(v * size)));
  place({ x: clamp((e.clientX - r.left) / r.width, p.full[0]), y: clamp((e.clientY - r.top) / r.height, p.full[1]) });
}
function key(e: KeyboardEvent) {
  const p = picture.value;
  if (!p) return;
  const by = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
  const at = pointer.value ?? { x: Math.floor(p.full[0] / 2), y: Math.floor(p.full[1] / 2) };
  if (by) {
    const n = e.shiftKey ? 10 : 1;
    pointer.value = {
      x: Math.min(p.full[0] - 1, Math.max(0, at.x + by[0]! * n)),
      y: Math.min(p.full[1] - 1, Math.max(0, at.y + by[1]! * n)),
    };
  } else if (e.key === 'Enter' || e.key === ' ') place(at);
  else return;
  e.preventDefault();
}
async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    notify('Copied', text.length > 80 ? `${text.slice(0, 80)}…` : text);
  } catch {
    notify('Not copied', 'The system did not allow it. Select the text and copy it.', 'error');
  }
}

/* ── Reading the text ── */

const languages = ref([...settings.ocrLanguages]),
  reading = ref(false),
  words = ref<string | null>(null),
  doubtful = ref(0);
let turn = 0;
async function read() {
  const p = picture.value;
  if (!p || reading.value || !languages.value.length) return;
  const mine = ++turn;
  reading.value = true;
  words.value = null;
  try {
    const page = await call('recognise', {
      handle: p.file.handle,
      page: 0,
      languages: languages.value,
      profile: settings.ocrProfile,
      detect: true,
    });
    void rememberLanguages({ languages: languages.value, profile: settings.ocrProfile });
    if (mine !== turn) return;
    words.value = textOf(page);
    doubtful.value = page.words.filter(unsure).length;
  } catch (e) {
    if (mine === turn) report(e);
  } finally {
    if (mine === turn) reading.value = false;
  }
}
function clearTools() {
  turn++;
  reading.value = false;
  words.value = null;
  pointer.value = null;
  picked.value = null;
  marks.value = [];
  area.value = null;
}
watch(tool, () => {
  marks.value = [];
  if (tool.value === 'area') pointer.value = null;
});

unsaved.set(props.id, () => unsavedShot.value || running.value || (rec.phase === 'done' && !recordingSaved.value));
onBeforeUnmount(() => {
  gone = true;
  clearInterval(timer);
  forget();
  if (rec.result && handed.has(rec.result.take)) recorder.reset();
  else void recorder.cancel();
});
if (props.files?.[0]) void show(props.files[0]);
</script>

<template>
  <ToolShell title="Capture and record" summary="Take or record what is on the screen, and work with a picture">
    <div class="pages">
      <SegmentedControl
        v-model="section"
        label="What to work on"
        :options="[
          { value: 'screen', label: 'Screen' },
          { value: 'picture', label: 'Picture' },
        ]"
      />
    </div>

    <div v-show="section === 'screen'" class="stack scroll fill" data-testid="screen-section">
      <p v-if="can.picture" class="note warn" data-testid="capture-unavailable">{{ can.picture }}</p>
      <p v-if="can.record && can.record !== can.picture" class="note warn" data-testid="record-unavailable">{{ can.record }}</p>
      <p v-if="shotProblem" class="note bad" role="alert" data-testid="shot-problem">{{ shotProblem }}</p>
      <p v-if="countdown" class="countdown num" role="status">The picture is taken in {{ countdown }} s</p>

      <p class="state" data-testid="recording-state" :data-phase="rec.phase">
        <span v-if="rec.phase === 'recording' || rec.phase === 'paused'" class="dot" :class="rec.phase" aria-hidden="true" />
        <strong role="status">{{ says }}</strong>
        <span
          v-if="['recording', 'paused', 'saving', 'done'].includes(rec.phase)"
          class="num"
          role="timer"
          data-testid="recording-timer"
          >{{ duration(rec.elapsed) }}</span
        >
        <span v-if="rec.bytes" class="muted num">{{ bytes(rec.bytes) }}</span>
      </p>
      <p v-if="sound" class="muted" :class="{ 'note warn': sound.missing }" role="status" data-testid="recording-sound">
        Computer sound: {{ sound.computerSound }} · Microphone: {{ sound.microphone }}
      </p>
      <p v-if="rec.problem" class="note bad" role="alert" data-testid="recording-problem">{{ rec.problem }}</p>
      <p v-if="rec.note" class="note warn" role="alert" data-testid="recording-note">{{ rec.note }}</p>

      <template v-if="rec.phase === 'choosing' && rec.live && rec.size">
        <p class="muted">Nothing is recorded yet. Drag over the picture, or use the middle and adjust it.</p>
        <div class="row">
          <button type="button" class="btn primary" :disabled="!videoArea" @click="videoArea && recorder.choose(videoArea)">
            Record this area
          </button>
          <button type="button" class="btn" @click="videoArea = middle(rec.size)">Use the middle</button>
        </div>
        <div class="chooser">
          <video :srcObject.prop="rec.live" autoplay muted playsinline aria-label="The shared screen" />
          <AreaDraw v-model="videoArea" :size="rec.size" label="Area to record" />
        </div>
      </template>
      <video
        v-else-if="rec.live"
        class="film"
        :srcObject.prop="rec.live"
        autoplay
        muted
        playsinline
        aria-label="What is recorded"
      />
      <template v-if="rec.result">
        <!-- The web view on Linux can't play from the application, and writes a file that needs repair to be edited. -->
        <p v-if="unplayable" class="note" data-testid="recording-unplayable">
          This window can’t play it here. Save it and open it in your video player. Repair it before you trim or convert it.
        </p>
        <video
          v-else
          class="film"
          :src="mediaUrl(rec.result.file.handle)"
          controls
          preload="metadata"
          aria-label="The recording"
          @error="unplayable = true"
        />
        <div class="row">
          <button
            type="button"
            class="btn primary"
            data-testid="save-recording"
            :disabled="savingTakes.has(rec.result.take)"
            @click="saveTake(rec.result.take)"
          >
            Save recording…
          </button>
          <button v-if="unplayable" type="button" class="btn" @click="handOn('repair-media')">Repair</button>
          <template v-else>
            <button type="button" class="btn" @click="handOn('convert-video')">Convert or trim</button>
            <button type="button" class="btn" @click="handOn('convert-video', { format: 'gif' })">Make a GIF</button>
          </template>
          <button type="button" class="btn quiet" data-testid="discard-recording" @click="discardRecording">Discard</button>
        </div>
      </template>
    </div>

    <div v-show="section === 'picture'" class="board" data-testid="picture-section">
      <p v-if="problem" class="note bad" role="alert">{{ problem }}</p>
      <div v-if="picture" class="stage scroll">
        <div
          class="frame"
          tabindex="0"
          role="application"
          aria-label="The picture. Arrow keys move the pointer and Enter picks"
          data-testid="picture-frame"
          @click="clicked"
          @keydown="key"
        >
          <canvas ref="canvas" />
          <svg :viewBox="`0 0 ${picture.full[0]} ${picture.full[1]}`" preserveAspectRatio="none" aria-hidden="true">
            <line
              v-if="marks.length === 2"
              :x1="marks[0]!.x + 0.5"
              :y1="marks[0]!.y + 0.5"
              :x2="marks[1]!.x + 0.5"
              :y2="marks[1]!.y + 0.5"
            />
            <path
              v-for="(m, i) in [...marks, ...(pointer ? [pointer] : [])]"
              :key="i"
              :d="`M${m.x + 0.5} ${m.y + 0.5}h0`"
              class="spot"
            />
          </svg>
          <AreaDraw v-if="tool === 'area'" v-model="area" :size="picture.full" label="Area of the picture" />
        </div>
      </div>
      <p v-else class="muted">
        {{ opening ? 'Opening…' : 'Open a picture, or take one of the screen, to mark, read and measure it.' }}
      </p>
    </div>

    <template #side>
      <div v-show="section === 'screen'" class="stack side">
        <h2>Screen picture</h2>
        <label class="stack"
          >Wait before taking it
          <select v-model.number="delay" class="select">
            <option :value="0">Not at all</option>
            <option :value="3">3 seconds</option>
            <option :value="5">5 seconds</option>
            <option :value="10">10 seconds</option>
          </select></label
        >
        <button
          type="button"
          class="btn primary"
          data-testid="take-picture"
          :disabled="!!can.picture || shooting || unsavedShot"
          @click="shoot"
        >
          Take a screen picture
        </button>
        <button v-if="shooting && countdown" type="button" class="btn" @click="abandon = true">Cancel</button>
        <p v-if="unsavedShot" class="muted">Save or discard the last screen picture first.</p>
        <p class="muted">
          The system’s own chooser asks for a whole screen or a single window. To keep only a part, take the picture, then choose
          “Area”.
        </p>
        <button type="button" class="btn" disabled>Scrolling picture</button>
        <p class="muted">QuireHut can’t scroll another program. Take several pictures instead.</p>

        <h2>Recording</h2>
        <ToggleSwitch
          v-model="onlyArea"
          label="Record only an area"
          :hint="can.area || 'You draw the area after choosing what to share.'"
          :disabled="!!can.area || running"
        />
        <ToggleSwitch
          v-model="computer"
          label="Record computer sound"
          :hint="can.sound || 'The system’s chooser must be asked to share the sound too.'"
          :disabled="!!can.sound || running"
        />
        <ToggleSwitch
          v-model="microphone"
          label="Record the microphone"
          :hint="can.microphone || undefined"
          :disabled="!!can.microphone || running"
        />
        <button
          v-if="!running"
          type="button"
          class="btn primary"
          data-testid="record-start"
          :disabled="!!can.record || (rec.phase === 'done' && !recordingSaved)"
          @click="record"
        >
          Start recording
        </button>
        <div v-else class="row">
          <button
            v-if="rec.phase === 'recording'"
            type="button"
            class="btn grow"
            data-testid="record-pause"
            @click="recorder.pause"
          >
            Pause
          </button>
          <button
            v-if="rec.phase === 'paused'"
            type="button"
            class="btn grow"
            data-testid="record-resume"
            @click="recorder.resume"
          >
            Resume
          </button>
          <button
            v-if="rec.phase === 'recording' || rec.phase === 'paused'"
            type="button"
            class="btn danger grow"
            data-testid="record-stop"
            @click="recorder.stop"
          >
            Stop
          </button>
          <button
            v-if="rec.phase !== 'saving'"
            type="button"
            class="btn quiet"
            data-testid="record-cancel"
            @click="cancelRecording"
          >
            Cancel
          </button>
        </div>
        <p v-if="rec.phase === 'done' && !recordingSaved" class="muted">Save or discard this recording before the next one.</p>
        <ToggleSwitch
          v-model="never"
          label="Leave out the pointer"
          hint="Not here: the system decides whether the pointer is in the picture."
          disabled
        />
        <ToggleSwitch
          v-model="never"
          label="Shortcut from other programs"
          hint="Not built in. To capture another program, set a wait before the picture."
          disabled
        />
        <p class="muted">
          A recording is written to the temporary folder while it runs, up to 4 GB, and is lost if the application closes before
          you save it.
        </p>
      </div>

      <div v-show="section === 'picture'" class="stack side">
        <button type="button" class="btn" data-testid="open-picture" :disabled="opening || unsavedShot" @click="pick">
          Open a picture…
        </button>
        <template v-if="picture">
          <p class="clip" :title="picture.file.name">
            <strong>{{ picture.file.name }}</strong>
          </p>
          <p class="muted num">{{ picture.full[0] }} × {{ picture.full[1] }} pixels</p>
          <template v-if="picture.take">
            <div class="row">
              <button
                type="button"
                class="btn grow"
                data-testid="save-picture"
                :disabled="savingTakes.has(picture.take)"
                @click="saveTake(picture.take)"
              >
                Save picture…
              </button>
              <button type="button" class="btn quiet" data-testid="discard-picture" @click="forget">Discard</button>
            </div>
          </template>
          <button type="button" class="btn primary" data-testid="annotate" @click="edit('mark')">Annotate or redact</button>
          <button type="button" class="btn" @click="edit('crop')">Crop</button>

          <h2>Colour, distance and area</h2>
          <SegmentedControl
            v-model="tool"
            label="What a click on the picture does"
            :options="[
              { value: 'colour', label: 'Colour' },
              { value: 'measure', label: 'Measure' },
              { value: 'area', label: 'Area' },
            ]"
          />
          <p v-if="pointer && tool !== 'area'" class="muted num">Pointer at {{ pointer.x }}, {{ pointer.y }}</p>
          <template v-if="tool === 'colour'">
            <p v-if="picture.width < picture.full[0]" class="muted">
              This picture is shown reduced, and colours are read from what is shown.
            </p>
            <p v-if="!picked" class="muted">Click the picture to read a colour.</p>
            <div v-else class="stack" data-testid="colour">
              <span class="swatch" :style="{ background: picked.hex }" aria-hidden="true" />
              <div v-for="value in [picked.hex, picked.rgb, picked.hsl]" :key="value" class="row">
                <code class="grow selectable">{{ value }}</code>
                <button type="button" class="btn" :aria-label="`Copy ${value}`" @click="copy(value)">Copy</button>
              </div>
            </div>
          </template>
          <template v-else-if="tool === 'measure'">
            <p v-if="!measured" class="muted">{{ marks.length ? 'Click the other end.' : 'Click both ends.' }}</p>
            <p v-else class="num" data-testid="distance">
              <strong>{{ measured.length }} px</strong> · {{ measured.dx }} across, {{ measured.dy }} down
            </p>
          </template>
          <template v-else>
            <p class="muted num" data-testid="area">
              {{ area ? `${area.w} × ${area.h} pixels at ${area.x}, ${area.y}` : 'Drag over the picture.' }}
            </p>
            <button type="button" class="btn" @click="area = middle(picture.full)">Use the middle</button>
            <button type="button" class="btn primary" :disabled="!area || cutting" @click="saveArea">Save area…</button>
            <button type="button" class="btn" :disabled="!area || cutting" @click="annotateArea">Annotate area</button>
          </template>
          <p class="muted">For a table in a saved picture: open Scan, insert the picture and choose “Tables as Excel (OCR)”.</p>

          <h2>Text</h2>
          <LanguageField v-model="languages" label="Languages in the picture" />
          <button type="button" class="btn" data-testid="read-text" :disabled="reading || !languages.length" @click="read">
            {{ reading ? 'Reading…' : 'Read the text' }}
          </button>
          <p v-if="words === ''" class="muted" role="status">No text was found.</p>
          <template v-else-if="words">
            <textarea class="input" rows="8" readonly aria-label="The text that was read" :value="words" />
            <p v-if="doubtful" class="note warn">{{ doubtful }} {{ doubtful === 1 ? 'word' : 'words' }} may be wrong.</p>
            <button type="button" class="btn" @click="copy(words)">Copy the text</button>
          </template>
        </template>
      </div>
    </template>
  </ToolShell>
  <ModalDialog v-if="dropping" title="Discard this recording?" @close="dropping = false">
    <p class="muted">What was recorded so far will be deleted.</p>
    <div class="actions">
      <button type="button" class="btn danger" @click="dropRecording">Discard it</button
      ><button type="button" class="btn primary" autofocus @click="dropping = false">Keep recording</button>
    </div>
  </ModalDialog>
</template>

<style scoped>
.pages {
  flex: none;
}
.fill,
.board {
  flex: 1;
  min-height: 0;
}
.board {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.stage {
  flex: 1;
  min-height: 0;
  background: var(--stage);
  border-radius: var(--r);
  padding: 12px;
}
.frame {
  position: relative;
  width: fit-content;
  max-width: 100%;
  margin: auto;
  cursor: crosshair;
}
.frame canvas {
  max-width: 100%;
  height: auto;
}
.frame svg {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  pointer-events: none;
}
.frame line {
  stroke: var(--focus);
  stroke-width: 2;
  vector-effect: non-scaling-stroke;
}
.spot {
  stroke: var(--focus);
  stroke-width: 9;
  stroke-linecap: round;
  vector-effect: non-scaling-stroke;
}
.chooser {
  position: relative;
  width: fit-content;
  max-width: 100%;
  margin-inline: auto;
  flex: none;
}
.chooser video {
  display: block;
  max-width: 100%;
  max-height: 46vh;
  background: #000;
}
.film {
  width: 100%;
  max-height: 46vh;
  background: #000;
  border-radius: var(--r);
}
.state {
  display: flex;
  align-items: center;
  gap: 8px;
}
.dot {
  width: 10px;
  height: 10px;
  border-radius: 50%;
  background: var(--danger);
}
.dot.paused {
  background: var(--warn);
}
.countdown {
  font-weight: 600;
}
.side {
  padding: 20px;
}
.swatch {
  height: 36px;
  border: 1px solid var(--line-strong);
  border-radius: var(--r);
}
</style>
