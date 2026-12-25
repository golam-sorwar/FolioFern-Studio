<script setup lang="ts">
/** Recognises one page at a time and lets every uncertain word be corrected before it is saved. */
import { computed, nextTick, onUnmounted, reactive, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { OcrPage } from '@/bindings/OcrPage';
import type { OcrProfile } from '@/bindings/OcrProfile';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { PdfInfo } from '@/bindings/PdfInfo';
import type { Session } from '@/bindings/Session';
import AppIcon from '@/components/AppIcon.vue';
import FileList from '@/components/FileList.vue';
import LanguageField from '@/components/LanguageField.vue';
import ResultPanel from '@/components/ResultPanel.vue';
import TileSurface from '@/components/TileSurface.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import { call } from '@/lib/bridge';
import { plural } from '@/lib/format';
import { sourceReady } from '@/lib/job';
import { isReady, languageName, profiles } from '@/lib/languages';
import { addWord, checked, nextUnsure, settle, unsure } from '@/lib/review';
import {
  dropJob,
  ended,
  finished,
  jobs,
  notify,
  rememberLanguages,
  report,
  running,
  settings,
  track,
  underWay,
  unsaved,
} from '@/lib/store';
import { forget, tile } from '@/lib/tiles';
const props = defineProps<{ id: string; files: OpenedFile[] }>();
const files = ref<OpenedFile[]>(props.files.slice(0, 1)),
  languages = ref<string[]>([...settings.ocrLanguages]),
  profile = ref<OcrProfile>(settings.ocrProfile),
  detect = ref(true),
  session = shallowRef<Session | null>(null),
  page = ref(0),
  read = reactive(new Map<number, OcrPage>()),
  own = reactive(new Map<number, { languages: string[]; turn: string }>()),
  corrected = reactive(new Set<number>()),
  word = ref(-1),
  text = ref(''),
  busy = ref(''),
  adding = ref(false),
  drawn = ref<Area | null>(null),
  job = ref(''),
  pane = ref<HTMLElement | null>(null),
  crop = useTemplateRef<HTMLCanvasElement>('crop'),
  field = useTemplateRef<HTMLInputElement>('field');
const file = computed(() => files.value.find((f) => f.handle && !f.error)),
  pages = computed(() => (session.value?.info as PdfInfo | undefined)?.pages ?? []),
  now = computed(() => read.get(page.value)),
  current = computed(() => now.value?.words[word.value]),
  left = computed(() => now.value?.words.filter(unsure).length ?? 0),
  choice = computed(() => own.get(page.value) ?? { languages: languages.value, turn: '' });
const saved = computed(() => {
  const s = job.value ? jobs.get(job.value) : undefined;
  return !!s && ended(s.state) && s.items.flatMap((i) => i.outputs).some((o) => o.saved);
});
unsaved.set(props.id, () => corrected.size > 0 && !saved.value);
running.set(props.id, () => underWay(job.value));

const room = ref(800),
  zoom = computed(() => Math.min(2, Math.max(0.3, (room.value - 40) / (pages.value[page.value]?.width ?? 600))));
const sizes = new ResizeObserver((e) => {
  const w = e[0]?.contentRect.width;
  if (w) room.value = w;
});
watch(pane, (p) => {
  sizes.disconnect();
  if (p) sizes.observe(p);
});

let gone = false,
  turn = 0;
async function begin() {
  if (!file.value || busy.value || !languages.value.length || !sourceReady(file.value)) return;
  busy.value = 'Opening';
  try {
    const s = await call('open', { handle: file.value.handle });
    if (gone) {
      void call('close', { session: s.session }).catch(() => undefined);
      return;
    }
    session.value = s;
    void rememberLanguages({ languages: languages.value, profile: profile.value });
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
  if (session.value) await go(0);
}
/** Recognises a page, unless that was done before. */
async function go(n: number, again = false) {
  if (!file.value || n < 0 || n >= pages.value.length || !sourceReady(file.value)) return;
  page.value = n;
  pane.value?.scrollTo(0, 0);
  if (again) {
    read.delete(n);
    corrected.delete(n);
  }
  const mine = ++turn;
  word.value = -1;
  adding.value = false;
  if (!read.has(n)) {
    const c = choice.value;
    busy.value = `Reading page ${n + 1}`;
    try {
      const r = await call('recognise', {
        handle: file.value.handle,
        page: n,
        languages: c.languages,
        profile: profile.value,
        detect: detect.value,
        turn: c.turn === '' ? undefined : Number(c.turn),
      });
      read.set(n, r);
    } catch (e) {
      if (mine === turn) report(e);
    } finally {
      if (mine === turn) busy.value = '';
    }
  } else busy.value = '';
  if (mine === turn && !gone) step(1);
}
function step(by: 1 | -1) {
  if (now.value) select(nextUnsure(now.value, word.value < 0 && by < 0 ? 0 : word.value, by));
}
function select(i: number) {
  word.value = i;
  text.value = current.value?.text ?? '';
  if (i < 0) return;
  void nextTick(() => {
    field.value?.focus();
    field.value?.select();
    pane.value?.querySelector('.word.on')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  });
}
function accept() {
  const p = now.value,
    w = current.value;
  if (!p || !w) return;
  read.set(page.value, settle(p, word.value, text.value));
  corrected.add(page.value);
  step(1);
}
let from: { x: number; y: number } | null = null;
const place = (e: PointerEvent) => {
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  return { x: (e.clientX - r.left) / zoom.value, y: (e.clientY - r.top) / zoom.value };
};
function draw(e: PointerEvent) {
  const p = place(e);
  if (e.type === 'pointerdown') {
    from = p;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  if (from)
    drawn.value = { x: Math.min(from.x, p.x), y: Math.min(from.y, p.y), w: Math.abs(p.x - from.x), h: Math.abs(p.y - from.y) };
}
const giveUp = () => (from = drawn.value = null);
function drawnNow() {
  const a = drawn.value,
    p = now.value;
  giveUp();
  if (!a || !p || a.w < 2 || a.h < 2) return;
  adding.value = false;
  const added = addWord(p, a);
  read.set(page.value, added.page);
  select(added.at);
}
/** The word as it stands on the page, turned upright and enlarged. */
watch([current, crop], async ([w]) => {
  const c = crop.value,
    s = session.value,
    p = pages.value[page.value],
    degrees = now.value?.turn ?? 0;
  if (!w || !c || !s || !p) return;
  const pad = 4,
    x = Math.max(0, w.area.x - pad),
    y = Math.max(0, w.area.y - pad),
    wide = Math.min(p.width, w.area.x + w.area.w + pad) - x,
    high = Math.min(p.height, w.area.y + w.area.h + pad) - y,
    side = degrees % 180 !== 0;
  const k = Math.min(520 / (side ? high : wide), 140 / (side ? wide : high), 6);
  try {
    const t = await tile(
      {
        session: s.session,
        version: s.version,
        page: page.value,
        scale: k,
        x: Math.floor(x * k),
        y: Math.floor(y * k),
        w: Math.max(1, Math.floor(wide * k)),
        h: Math.max(1, Math.floor(high * k)),
      },
      () => current.value === w,
    );
    if (!t || current.value !== w) return;
    c.width = side ? t.height : t.width;
    c.height = side ? t.width : t.height;
    const g = c.getContext('2d');
    g?.translate(c.width / 2, c.height / 2);
    g?.rotate((degrees * Math.PI) / 180);
    g?.drawImage(t, -t.width / 2, -t.height / 2);
  } catch {
    // The word is still marked on the page itself.
  }
});
function choose(patch: Partial<{ languages: string[]; turn: string }>) {
  own.set(page.value, { ...choice.value, ...patch });
}
async function suggest() {
  if (!file.value || busy.value || !sourceReady(file.value)) return;
  const mine = page.value;
  busy.value = 'Trying the installed languages';
  try {
    const g = await call('guessLanguage', { handle: file.value.handle, page: mine, prefer: languages.value });
    const best = g.ranked[0];
    if (!best) notify('No suggestion', 'None of the installed languages reads this page well.');
    else if (mine === page.value) {
      choose({ languages: [best.id], turn: String(g.turn) });
      notify(`${languageName(best.id)} reads this page best`, 'Read the page again to use it. A suggestion can be wrong.');
    }
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}
async function save() {
  if (!file.value || busy.value || !sourceReady(file.value)) return;
  busy.value = 'Starting';
  try {
    const id = await call('start', {
      request: {
        schema: 1,
        inputs: [{ handle: file.value.handle, revision: file.value.revision }],
        steps: [
          {
            op: 'ocr',
            languages: languages.value,
            mode: 'missing',
            profile: profile.value,
            detect: detect.value,
            reviewed: checked(read.values()),
          },
        ],
        pattern: '{stem}-searchable.pdf',
        resource: settings.resource,
      },
    });
    await track(id);
    job.value = id;
    void finished(id).catch(report);
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}
function back() {
  if (job.value) void dropJob(job.value);
  job.value = '';
}
onUnmounted(() => {
  gone = true;
  sizes.disconnect();
  back();
  const s = session.value;
  if (s) {
    forget(s.session);
    void call('close', { session: s.session }).catch(() => undefined);
  }
});
</script>
<template>
  <div v-if="!session" class="pick">
    <div class="work">
      <header>
        <h1>Check recognised text</h1>
        <p class="muted">Correct uncertain words before they become part of the PDF</p>
      </header>
      <FileList v-model="files" :kinds="['pdf']" />
    </div>
    <aside class="inspector scroll" aria-label="Settings">
      <form class="stack form" @submit.prevent="begin">
        <div class="field">
          <span class="label">Languages in the document</span
          ><LanguageField v-model="languages" label="Languages in the document" />
        </div>
        <ToggleSwitch v-model="detect" label="Find the direction of each page" hint="For pages scanned sideways or upside down" />
        <label class="field"
          ><span class="label">Language files</span
          ><select v-model="profile" class="select">
            <option v-for="[v, l] in profiles" :key="v" :value="v">{{ l }}</option>
          </select></label
        >
        <button
          type="submit"
          class="btn primary big wide"
          :disabled="!file || !!busy || !languages.length || !languages.every((l) => isReady(l, profile))"
        >
          Read the first page
        </button>
        <p class="hint centre">{{ file ? 'Runs on this computer. Your original stays unchanged.' : 'Add a file to begin' }}</p>
      </form>
    </aside>
  </div>
  <div v-else class="review">
    <div ref="pane" class="pane scroll" tabindex="0" role="region" aria-label="Page">
      <TileSurface
        v-if="pages[page]"
        :key="page"
        :session="session.session"
        :version="session.version"
        :page="page"
        :width="pages[page]!.width"
        :height="pages[page]!.height"
        :zoom="zoom"
        :root="pane"
        :label="`Page ${page + 1}`"
        ><button
          v-for="(w, i) in now?.words ?? []"
          :key="i"
          type="button"
          class="word"
          tabindex="-1"
          :class="{ on: i === word, unsure: unsure(w), empty: !w.text }"
          :aria-label="w.text || 'Left out'"
          :title="w.text || 'Left out'"
          :style="{
            left: `${w.area.x * zoom - 1}px`,
            top: `${w.area.y * zoom - 1}px`,
            width: `${w.area.w * zoom + 2}px`,
            height: `${w.area.h * zoom + 2}px`,
          }"
          @click="select(i)"
        />
        <div
          v-if="adding"
          class="draw"
          @pointerdown.prevent="draw"
          @pointermove="draw"
          @pointerup="drawnNow"
          @pointercancel="giveUp"
        >
          <span
            v-if="drawn"
            :style="{
              left: `${drawn.x * zoom}px`,
              top: `${drawn.y * zoom}px`,
              width: `${drawn.w * zoom}px`,
              height: `${drawn.h * zoom}px`,
            }"
          />
        </div>
      </TileSurface>
    </div>
    <aside class="inspector scroll" aria-label="Words">
      <ResultPanel v-if="job" :job="job" @again="back" />
      <div v-else class="stack form">
        <div class="row pager">
          <button
            type="button"
            class="icon-btn"
            aria-label="Previous page"
            title="Previous page"
            :disabled="page === 0"
            @click="go(page - 1)"
          >
            <AppIcon name="left" /></button
          ><strong class="num grow">Page {{ page + 1 }} of {{ pages.length }}</strong
          ><button
            type="button"
            class="icon-btn"
            aria-label="Next page"
            title="Next page"
            :disabled="page + 1 >= pages.length"
            @click="go(page + 1)"
          >
            <AppIcon name="chevron" />
          </button>
        </div>
        <p role="status" class="muted">
          {{
            busy
              ? `${busy}…`
              : !now
                ? 'This page hasn’t been read.'
                : !now.words.length
                  ? 'No words were found on this page.'
                  : left
                    ? `${plural(left, 'uncertain word')} of ${now.words.length}`
                    : `${plural(now.words.length, 'word')}, none uncertain`
          }}
        </p>
        <form v-if="current" class="stack" @submit.prevent="accept">
          <canvas ref="crop" class="crop" role="img" aria-label="The word on the page" />
          <label class="field"
            ><span class="label">Text of this word</span
            ><input
              ref="field"
              v-model="text"
              class="input"
              dir="auto"
              autocomplete="off"
              spellcheck="false"
              @keydown.enter.shift.prevent="step(-1)"
            /><span class="hint">Leave it empty to drop the word.</span></label
          >
          <div class="row">
            <button type="button" class="btn" :disabled="!left" @click="step(-1)">Previous</button
            ><button type="submit" class="btn primary grow">Confirm and go on</button>
          </div>
          <p class="hint">Enter confirms. Shift and Enter goes back. Click any word on the page to change it.</p>
        </form>
        <p v-else-if="now?.words.length" class="hint">Click any word on the page to change it.</p>
        <button v-if="now" type="button" class="btn quiet" :aria-pressed="adding" @click="adding = !adding">
          {{ adding ? 'Drag over the missed word…' : 'Add a missed word' }}
        </button>
        <details>
          <summary>This page is different</summary>
          <div class="stack">
            <LanguageField
              :model-value="choice.languages"
              label="Languages of this page"
              @update:model-value="choose({ languages: $event })"
            /><label class="field"
              ><span class="label">Direction</span
              ><select class="select" :value="choice.turn" @change="choose({ turn: ($event.target as HTMLSelectElement).value })">
                <option value="">{{ detect ? 'Find it' : 'As it is' }}</option>
                <option value="0">Upright</option>
                <option value="90">Turn right</option>
                <option value="180">Upside down</option>
                <option value="270">Turn left</option>
              </select></label
            >
            <div class="row">
              <button type="button" class="btn" :disabled="!!busy || !choice.languages.length" @click="go(page, true)">
                Read again</button
              ><button type="button" class="btn quiet" :disabled="!!busy" @click="suggest">Suggest a language</button>
            </div>
            <p v-if="corrected.has(page)" class="hint">Reading again replaces your corrections on this page.</p>
          </div>
        </details>
        <hr class="rule" />
        <button type="button" class="btn primary big wide" :disabled="!!busy || !read.size" @click="save">
          Create searchable PDF
        </button>
        <p v-if="read.size && read.size < pages.length" class="hint">
          {{ plural(read.size, 'page') }} read here. The other pages are recognised without a check.
        </p>
      </div>
    </aside>
  </div>
</template>
<style scoped>
.pick,
.review {
  height: 100%;
  display: grid;
  grid-template-columns: minmax(0, 1fr) 320px;
}
.work {
  display: flex;
  flex-direction: column;
  gap: 20px;
  min-height: 0;
  padding: 28px 32px 32px;
}
header {
  display: grid;
  gap: 4px;
}
.inspector {
  padding: 28px 20px;
  background: var(--panel);
  border-left: 1px solid var(--line);
}
.form {
  gap: 18px;
}
.centre {
  text-align: center;
}
.pane {
  padding: 20px;
  background: var(--stage);
}
.word {
  position: absolute;
  border-radius: 2px;
}
.word:hover {
  background: rgb(26 127 212 / 0.16);
}
.word.unsure {
  background: rgb(255 160 40 / 0.28);
  box-shadow: inset 0 -2px 0 #c25e00;
}
.word.empty {
  background: rgb(60 60 60 / 0.35);
}
.word.on {
  outline: 2px solid #1a7fd4;
  outline-offset: 1px;
}
.draw {
  position: absolute;
  inset: 0;
  cursor: crosshair;
  touch-action: none;
}
.draw span {
  position: absolute;
  outline: 2px solid #1a7fd4;
  background: rgb(26 127 212 / 0.16);
}
.crop {
  max-width: 100%;
  max-height: 140px;
  justify-self: center;
  border-radius: var(--r-s);
  border: 1px solid var(--line);
  background: #fff;
}
.pager {
  text-align: center;
}
summary {
  cursor: pointer;
  font-weight: 550;
}
details[open] > .stack {
  margin-top: 12px;
}
@media (max-width: 1100px) {
  .pick,
  .review {
    grid-template-columns: minmax(0, 1fr) 288px;
  }
  .work {
    padding: 20px;
  }
}
</style>
