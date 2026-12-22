<script setup lang="ts">
/** Scans sheets from a connected device, sorts them, and turns them into a PDF. */
import { computed, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { ScannerAbilities } from '@/bindings/ScannerAbilities';
import type { Scanners } from '@/bindings/Scanners';
import AppIcon from '@/components/AppIcon.vue';
import FileThumb from '@/components/FileThumb.vue';
import ResultPanel from '@/components/ResultPanel.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import { asError, call } from '@/lib/bridge';
import { explain, plural } from '@/lib/format';
import { bothSides, fromFeeder, interleave, modeName, sourceName, usual, type Sheet } from '@/lib/scan';
import { dropJob, ended, finished, jobs, openTool, report, scanned, settings, track, unsaved } from '@/lib/store';
import { papers } from '@/lib/tools';
const props = defineProps<{ id: string }>();
const list = shallowRef<Scanners | null>(null),
  can = shallowRef<ScannerAbilities | null>(null),
  device = ref(''),
  source = ref(''),
  mode = ref(''),
  resolution = ref(0),
  paper = ref('a4'),
  ocr = ref(false),
  sheets = ref<Sheet[]>([]),
  /** How many pages there were before the last pile, and whether its backs may follow. */
  pile = ref<{ from: number; count: number } | null>(null),
  busy = ref<'' | 'looking' | 'scanning' | 'stopping'>(''),
  problem = ref(''),
  again = ref(-1),
  job = ref('');
const feeder = computed(() => fromFeeder(source.value)),
  empty = computed(() => sheets.value.filter((s) => s.blank).length);
const saved = computed(() => {
  const s = job.value ? jobs.get(job.value) : undefined;
  return !!s && ended(s.state) && s.items.flatMap((i) => i.outputs).some((o) => o.saved);
});
unsaved.set(props.id, () => sheets.value.length > 0 && !saved.value);

async function look() {
  if (busy.value) return;
  busy.value = 'looking';
  problem.value = '';
  try {
    list.value = await call('scanners');
    if (!list.value.devices.some((d) => d.id === device.value)) device.value = list.value.devices[0]?.id ?? '';
  } catch (e) {
    problem.value = said(e);
  } finally {
    busy.value = '';
  }
}
const said = (e: unknown) => {
  const x = explain(asError(e));
  return x.next ? `${x.title}. ${x.next}` : x.title;
};
watch(device, async (d) => {
  can.value = null;
  if (!d) return;
  try {
    const a = await call('scannerAbilities', { device: d });
    if (device.value !== d) return;
    can.value = a;
    source.value = a.sources[0] ?? '';
    mode.value = a.modes.find((m) => modeName(m) === 'Colour') ?? a.modes[0] ?? '';
    resolution.value = usual(a.resolutions);
  } catch (e) {
    problem.value = said(e);
  }
});
const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));
/** Scans what is in the device. Pages arrive one by one and stay when the scan ends early. */
async function scan(what: 'more' | 'backs' | 'again') {
  if (busy.value || !device.value) return;
  busy.value = 'scanning';
  problem.value = '';
  const got: Sheet[] = [],
    from = sheets.value.length,
    place = again.value;
  scanned.value = (file, blank) => {
    if (!file.handle) return;
    got.push({ file, blank });
    if (what === 'more') sheets.value.push({ file, blank });
  };
  try {
    const p = papers[paper.value];
    const sent = await call('scan', {
      order: {
        device: device.value,
        source: source.value || undefined,
        mode: mode.value || undefined,
        resolution: resolution.value || undefined,
        paper: p,
        feeder: feeder.value && what !== 'again',
      },
    });
    // The answer can overtake the last pages.
    for (let i = 0; i < 100 && got.length < sent; i++) await pause(50);
  } catch (e) {
    await pause(400);
    const x = asError(e);
    problem.value = x.code === 'cancelled' ? 'The scan was stopped. Finished pages are kept.' : said(e);
  } finally {
    scanned.value = null;
    busy.value = '';
  }
  if (what === 'again' && got[0] && sheets.value[place]) {
    drop(sheets.value[place].file);
    sheets.value[place] = got[0];
    again.value = -1;
  } else if (what === 'backs' && pile.value) {
    const { from: a, count: n } = pile.value;
    sheets.value.splice(
      a,
      n,
      ...interleave(
        sheets.value.slice(a, a + n),
        got.map((g) => g),
      ),
    );
    if (got.length && got.length !== n)
      problem.value = `There are ${n} fronts but ${got.length} backs. Check the order of the pages.`;
    pile.value = null;
  } else if (what === 'more')
    pile.value = feeder.value && !bothSides(source.value) && got.length ? { from, count: sheets.value.length - from } : null;
}
async function stop() {
  busy.value = 'stopping';
  await call('cancelScan').catch(report);
}
const drop = (f: OpenedFile) => void call('forget', { handles: [f.handle] }).catch(() => undefined);
function remove(i: number) {
  drop(sheets.value[i]!.file);
  sheets.value.splice(i, 1);
  pile.value = null;
  again.value = -1;
}
function removeEmpty() {
  sheets.value.filter((s) => s.blank).forEach((s) => drop(s.file));
  sheets.value = sheets.value.filter((s) => !s.blank);
  pile.value = null;
  again.value = -1;
}
function move(i: number, by: number) {
  const [s] = sheets.value.splice(i, 1);
  if (s) sheets.value.splice(i + by, 0, s);
  pile.value = null;
  again.value = -1;
}
async function create() {
  if (busy.value || !sheets.value.length) return;
  try {
    const id = await call('start', {
      request: {
        schema: 1,
        inputs: sheets.value.map((s) => ({ handle: s.file.handle, revision: s.file.revision })),
        steps: [
          { op: 'assemble', items: sheets.value.map((_, input) => ({ input, pages: 'all', rotate: 0 })) },
          ...(ocr.value
            ? [{ op: 'ocr' as const, languages: settings.ocrLanguages, profile: settings.ocrProfile, mode: 'missing' as const }]
            : []),
        ],
        combine: true,
        pattern: 'Scan.pdf',
        resource: settings.resource,
      },
    });
    await track(id);
    job.value = id;
    void finished(id).catch(report);
  } catch (e) {
    report(e);
  }
}
function back() {
  if (job.value) void dropJob(job.value);
  job.value = '';
}
async function pick() {
  try {
    const f = await call('pickFiles', { many: true, kinds: ['image'] });
    if (f.length) openTool('images-to-pdf', f);
  } catch (e) {
    report(e);
  }
}
onMounted(look);
onUnmounted(() => {
  if (busy.value === 'scanning') void call('cancelScan').catch(() => undefined);
  scanned.value = null;
  back();
  if (sheets.value.length) void call('forget', { handles: sheets.value.map((s) => s.file.handle) }).catch(() => undefined);
});
</script>
<template>
  <div class="scan">
    <div class="work">
      <header>
        <h1>Scan from a device</h1>
        <p class="muted">Pages stay on this computer until you save them</p>
      </header>
      <ol v-if="sheets.length" class="sheets scroll" aria-label="Scanned pages">
        <li v-for="(s, i) in sheets" :key="s.file.handle" :class="{ empty: s.blank, on: again === i }">
          <FileThumb :handle="s.file.handle" :name="s.file.name" :size="132" />
          <span class="num">Page {{ i + 1 }}</span>
          <span v-if="s.blank" class="tag"><AppIcon name="warning" :size="14" />Looks empty</span>
          <span class="tools"
            ><button type="button" class="icon-btn" :aria-label="`Move page ${i + 1} back`" :disabled="!i" @click="move(i, -1)">
              <AppIcon name="left" :size="16" /></button
            ><button
              type="button"
              class="icon-btn"
              :aria-label="`Move page ${i + 1} forward`"
              :disabled="i + 1 === sheets.length"
              @click="move(i, 1)"
            >
              <AppIcon name="chevron" :size="16" /></button
            ><button
              type="button"
              class="icon-btn"
              :aria-label="`Scan page ${i + 1} again`"
              :aria-pressed="again === i"
              :disabled="!!busy"
              @click="again = again === i ? -1 : i"
            >
              <AppIcon name="retry" :size="16" /></button
            ><button type="button" class="icon-btn" :aria-label="`Remove page ${i + 1}`" @click="remove(i)">
              <AppIcon name="trash" :size="16" /></button
          ></span>
        </li>
      </ol>
      <div v-else class="stage">
        <AppIcon name="scan" :size="40" />
        <p>
          {{
            busy === 'looking'
              ? 'Looking for scanners…'
              : busy
                ? 'Scanning…'
                : list?.devices.length
                  ? 'Put the paper into the scanner, then choose Scan.'
                  : 'No pages yet'
          }}
        </p>
      </div>
    </div>
    <aside class="inspector scroll" aria-label="Settings">
      <ResultPanel v-if="job" :job="job" @again="back" />
      <div v-else class="stack form">
        <template v-if="list && !list.possible">
          <div class="note">
            <AppIcon name="info" :size="18" />Scanning from a device isn’t available on this system yet. Scan with the program
            that came with your scanner or system, then add the pictures here.
          </div>
        </template>
        <template v-else-if="list && !list.installed">
          <div class="note">
            <AppIcon name="info" :size="18" />Scanning needs the SANE scanner software, which isn’t on this computer. On most
            Linux systems the package is called sane-utils or sane-backends.
          </div>
          <button type="button" class="btn wide" :disabled="!!busy" @click="look">Look again</button>
        </template>
        <template v-else-if="list && !list.devices.length">
          <div class="note">
            <AppIcon name="info" :size="18" />No scanner was found. Connect it with a cable and switch it on. Scanners on a
            network aren’t searched, because this application never uses the network.
          </div>
          <button type="button" class="btn wide" :disabled="!!busy" @click="look">Look again</button>
        </template>
        <template v-else-if="list">
          <label class="field"
            ><span class="label">Scanner</span
            ><select v-model="device" class="select" :disabled="!!busy">
              <option v-for="d in list.devices" :key="d.id" :value="d.id">{{ d.name || d.id }}</option>
            </select></label
          >
          <template v-if="can">
            <label v-if="can.sources.length" class="field"
              ><span class="label">Paper source</span
              ><select v-model="source" class="select" :disabled="!!busy">
                <option v-for="s in can.sources" :key="s" :value="s">{{ sourceName(s) }}</option>
              </select></label
            >
            <label v-if="can.modes.length" class="field"
              ><span class="label">Colour</span
              ><select v-model="mode" class="select" :disabled="!!busy">
                <option v-for="m in can.modes" :key="m" :value="m">{{ modeName(m) }}</option>
              </select></label
            >
            <label v-if="can.resolutions.length" class="field"
              ><span class="label">Resolution</span
              ><select v-model="resolution" class="select" :disabled="!!busy">
                <option v-for="r in can.resolutions" :key="r" :value="r">{{ r }} DPI</option>
              </select></label
            >
            <label v-if="can.width" class="field"
              ><span class="label">Paper size</span
              ><select v-model="paper" class="select" :disabled="!!busy">
                <option value="">Whole scan area</option>
                <option value="a4">A4</option>
                <option value="letter">US Letter</option>
                <option value="legal">US Legal</option>
                <option value="a5">A5</option>
              </select></label
            >
          </template>
          <button
            v-if="busy === 'scanning' || busy === 'stopping'"
            type="button"
            class="btn big wide"
            :disabled="busy === 'stopping'"
            @click="stop"
          >
            Stop scanning
          </button>
          <button
            v-else
            type="button"
            class="btn big wide"
            :class="{ primary: !sheets.length || again >= 0 }"
            :disabled="!!busy || !can"
            @click="scan(again >= 0 ? 'again' : 'more')"
          >
            {{ again >= 0 ? `Scan page ${again + 1} again` : sheets.length ? 'Scan more' : 'Scan' }}
          </button>
          <template v-if="pile && !busy">
            <button type="button" class="btn wide" @click="scan('backs')">Scan the backs</button>
            <p class="hint">
              For printed backs: take the {{ plural(pile.count, 'sheet') }} out, turn the whole pile over, put it back and choose
              Scan the backs. They are sorted between the fronts.
            </p>
          </template>
        </template>
        <p role="status" class="muted">
          {{
            busy === 'scanning'
              ? `Scanning… ${sheets.length ? plural(sheets.length, 'page') : ''}`
              : busy === 'stopping'
                ? 'Stopping…'
                : sheets.length
                  ? `${plural(sheets.length, 'page')}${empty ? `, ${empty} may be empty` : ''}`
                  : ''
          }}
        </p>
        <div v-if="problem" class="note warn" role="alert"><AppIcon name="warning" :size="18" />{{ problem }}</div>
        <template v-if="sheets.length">
          <button v-if="empty" type="button" class="btn wide" :disabled="!!busy" @click="removeEmpty">
            Remove {{ plural(empty, 'empty page') }}
          </button>
          <ToggleSwitch v-model="ocr" label="Recognise text" hint="Makes the PDF searchable" />
          <button type="button" class="btn primary big wide" :disabled="!!busy" @click="create">Create PDF</button>
        </template>
        <button type="button" class="link" @click="pick">Use picture files instead</button>
      </div>
    </aside>
  </div>
</template>
<style scoped>
.scan {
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
.stage {
  flex: 1;
  display: grid;
  place-content: center;
  justify-items: center;
  gap: 12px;
  border-radius: var(--r-l);
  background: var(--stage);
  color: var(--muted);
}
.sheets {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(168px, 1fr));
  align-content: start;
  gap: 16px;
  padding: 16px;
  border-radius: var(--r-l);
  background: var(--stage);
}
.sheets li {
  display: grid;
  justify-items: center;
  gap: 6px;
  padding: 12px 8px 8px;
  border-radius: var(--r-m, 8px);
  background: var(--panel);
}
.sheets li.on {
  outline: 2px solid var(--focus);
}
.sheets li.empty {
  background: color-mix(in srgb, var(--panel) 80%, #ffa028);
}
.tag {
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: 12px;
}
.tools {
  display: flex;
}
@media (max-width: 1100px) {
  .scan {
    grid-template-columns: minmax(0, 1fr) 288px;
  }
  .work {
    padding: 20px;
  }
  .inspector {
    padding: 20px 16px;
  }
}
</style>
