<script setup lang="ts">
/** Redesigned QR & Barcodes workspace: Create, Check image, and Batch sheet planner. */
import { computed, onBeforeUnmount, onDeactivated, reactive, ref, watch } from 'vue';
import { encodings, type ReadEncoding } from '@/lib/devtools/files';
import AppIcon from '@/components/AppIcon.vue';
import ModeBar from './ModeBar.vue';
import type { ModeTabSpec } from '@/lib/devtools/navigation';
import {
  buildCalendarQrPayload,
  buildEmailQrPayload,
  buildPhoneQrPayload,
  buildSmsQrPayload,
  calculateMissingEan13Digit,
  calculateSheetCapacity,
  computePrintDimensions,
  parseBatchInput,
  type BatchSymbology,
} from '@/lib/devtools/codes';
import { buildVCardPayload, buildWifiPayload, copyToClipboard, invokeDevTool, validateEan13 } from '@/lib/devtools';
import { asError, call } from '@/lib/bridge';
import { explain } from '@/lib/format';

type CodesSection = 'create' | 'check' | 'batch';
type CreateType = 'ean13' | 'code128' | 'wifi' | 'vcard' | 'url' | 'email' | 'phone' | 'sms' | 'calendar';

const CODE_SECTIONS: readonly ModeTabSpec<CodesSection>[] = [
  { id: 'create', label: 'Create', icon: 'grid', owner: 'codes', description: 'Generate QR codes and barcodes' },
  { id: 'check', label: 'Check image', icon: 'scan-text', owner: 'codes', description: 'Read a local PNG or JPEG' },
  { id: 'batch', label: 'Batch', icon: 'table', owner: 'codes', description: 'Validate CSV/JSON rows and sheet layout' },
];

const emit = defineEmits<{ dirty: [value: boolean] }>();

const section = ref<CodesSection>('create');
const createType = ref<CreateType>('ean13');
const status = ref('');
const saving = ref(false);

const eanInput = ref('');
const barText = ref('');
const urlPlain = ref('');
const wifi = reactive({ ssid: '', password: '', security: 'WPA' as 'WPA' | 'WEP' | 'nopass', hidden: false });
const vcard = reactive({ name: '', org: '', email: '', phone: '' });
const emailQr = reactive({ to: '', subject: '', body: '' });
const phoneQr = ref('');
const smsQr = reactive({ phone: '', message: '' });
const calQr = reactive({ summary: '', start: '', end: '', location: '' });

// Print sizing reference (mm / DPI).
const printWidthMm = ref(40);
const printDpi = ref(300);
// The generated SVG viewBox includes the clear border in module units.
const printSize = computed(() => {
  const modules = Number(/viewBox="0 0 (\d+) /.exec(svg.value)?.[1]);
  if (
    !modules ||
    !Number.isFinite(printWidthMm.value) ||
    !Number.isFinite(printDpi.value) ||
    printWidthMm.value < 10 ||
    printWidthMm.value > 300 ||
    printDpi.value < 72 ||
    printDpi.value > 1200
  )
    return null;
  return computePrintDimensions(printWidthMm.value, printDpi.value, modules);
});

const eanResult = computed(() => validateEan13(eanInput.value));
const eanSuggestion = computed(() => calculateMissingEan13Digit(eanInput.value));

const payloadText = computed(() => {
  if (createType.value === 'ean13') {
    if (!eanInput.value.trim()) return '';
    return eanResult.value.valid
      ? `EAN-13 valid: ${eanResult.value.digits} (check digit ${eanResult.value.actualCheckDigit})`
      : `EAN-13 invalid: ${eanResult.value.error ?? 'check digit mismatch'}`;
  }
  if (createType.value === 'code128') return barText.value;
  if (createType.value === 'wifi') return wifi.ssid ? buildWifiPayload(wifi.ssid, wifi.password, wifi.security, wifi.hidden) : '';
  if (createType.value === 'vcard') return vcard.name.trim() ? buildVCardPayload(vcard) : '';
  if (createType.value === 'email')
    return emailQr.to.trim() ? buildEmailQrPayload(emailQr.to, emailQr.subject, emailQr.body) : '';
  if (createType.value === 'phone') return buildPhoneQrPayload(phoneQr.value);
  if (createType.value === 'sms') return buildSmsQrPayload(smsQr.phone, smsQr.message);
  if (createType.value === 'calendar') return buildCalendarQrPayload(calQr);
  return urlPlain.value.trim();
});

const hiddenWifi = computed(() => createType.value === 'wifi' && wifi.security !== 'nopass' && !!wifi.password);
const displayText = computed(() =>
  hiddenWifi.value ? buildWifiPayload(wifi.ssid, '••••••', wifi.security, wifi.hidden) : payloadText.value,
);
const activeCode = computed(() => {
  if (createType.value === 'ean13') {
    return eanResult.value.valid ? { symbology: 'ean13', payload: eanResult.value.digits } : null;
  }
  const symbology = createType.value === 'code128' ? 'code128' : 'qr';
  return payloadText.value ? { symbology, payload: payloadText.value } : null;
});

const svg = ref('');
const codeError = ref('');
let drawSeq = 0;

watch(
  () => JSON.stringify([section.value, activeCode.value]),
  async () => {
    const turn = ++drawSeq;
    const code = activeCode.value;
    svg.value = '';
    codeError.value = '';
    if (!code || section.value !== 'create') return;
    try {
      const made = await invokeDevTool<{ svg: string }>('devtools.code', code);
      if (turn === drawSeq) svg.value = made.svg;
    } catch (e) {
      if (turn === drawSeq) codeError.value = explain(asError(e)).title;
    }
  },
  { immediate: true },
);

/* ─────────────────────────── Batch ─────────────────────────── */
const batchRaw = ref('');
const batchSymbology = ref<BatchSymbology>('ean13');
const sheetCols = ref(2);
const sheetRows = ref(3);
const sheetMargin = ref(10);
const sheetGap = ref(4);

const batchResult = computed(() => (batchRaw.value.trim() ? parseBatchInput(batchRaw.value, batchSymbology.value) : null));
const paper = ref('a4');
const paperW = ref(210),
  paperH = ref(297),
  startSlot = ref(1);
const downFirst = ref(false);
const allowSkipped = ref(false);
const sheetJob = ref('');
const batchEncoding = ref<ReadEncoding>('auto');
const batchHandles = new Set<string>();
const page = ref(1);
const layout = computed(() => ({
  pageWidthMm: paper.value === 'a4' ? 210 : paper.value === 'letter' ? 215.9 : paperW.value,
  pageHeightMm: paper.value === 'a4' ? 297 : paper.value === 'letter' ? 279.4 : paperH.value,
  marginMm: sheetMargin.value,
  gapMm: sheetGap.value,
  columns: sheetCols.value,
  rows: sheetRows.value,
  startSlot: startSlot.value,
  downFirst: downFirst.value,
}));
const summary = computed(() => (batchResult.value?.ok ? batchResult.value.summary : null));
const sheetCapacity = computed(() => calculateSheetCapacity({ ...layout.value, totalLabels: summary.value?.totalLabels ?? 0 }));
watch(
  [batchResult, layout],
  () => {
    allowSkipped.value = false;
    page.value = 1;
  },
  { flush: 'sync' },
);
const canExport = computed(
  () =>
    batchResult.value?.ok &&
    !batchResult.value.truncated &&
    sheetCapacity.value.fits &&
    summary.value?.totalLabels &&
    (!summary.value.invalidCount || allowSkipped.value),
);
const cells = computed(() => {
  const s = sheetCapacity.value;
  if (!s.fits || !summary.value) return [];
  const items = summary.value.rows.filter((r) => r.valid).flatMap((r) => Array<number>(r.copies).fill(r.row));
  return Array.from({ length: s.perPage }, (_, index) => {
    const col = index % sheetCols.value,
      row = Math.floor(index / sheetCols.value);
    const order = downFirst.value ? col * sheetRows.value + row : index;
    return items[(page.value - 1) * s.perPage + order - startSlot.value + 1];
  });
});
async function openBatch() {
  const before = batchRaw.value;
  try {
    const [f] = await call('pickFiles', { many: false, kinds: ['file'], any: true });
    if (!f) return;
    const data = await invokeDevTool<{ text: string }>('devtools.open', { encoding: batchEncoding.value }, [f.handle]);
    if (section.value !== 'batch' || batchRaw.value !== before || saving.value) return;
    batchHandles.add(f.handle);
    batchRaw.value = data.text;
    status.value = 'Opened ' + f.name + '.';
  } catch (e) {
    status.value = explain(asError(e)).title;
  }
}
async function cancelSheet() {
  const job = sheetJob.value;
  if (!job) return;
  try {
    const stopped = await invokeDevTool<boolean>('devtools.cancelSheet', { job });
    if (job === sheetJob.value) status.value = stopped ? 'Stopping PDF export…' : 'Finishing the current save…';
  } catch (e) {
    status.value = explain(asError(e)).title;
  }
}
onBeforeUnmount(() => void cancelSheet());
async function exportSheet() {
  const batch = summary.value;
  if (!batch || !canExport.value || saving.value) return;
  const settings = layout.value;
  const symbology = batchSymbology.value;
  const records = batch.rows
    .filter((r) => r.valid)
    .map(({ row, payload, label, copies }) => ({
      row,
      payload: symbology === 'ean13' ? validateEan13(payload).digits : payload,
      label,
      copies,
    }));
  saving.value = true;
  try {
    const grant = await call('pickSave', { name: 'Untitled.pdf' });
    if (!grant) {
      status.value = 'Save cancelled.';
      return;
    }
    if (section.value !== 'batch' || batch !== summary.value || settings !== layout.value || !canExport.value) {
      status.value = 'The batch changed. Review it and export again.';
      return;
    }
    sheetJob.value = grant.grant;
    status.value = 'Preparing ' + batch.totalLabels + ' labels…';
    const saved = await invokeDevTool<{ labels: number; pages: number }>(
      'devtools.sheet',
      { ...settings, symbology, records },
      [...batchHandles],
      grant.grant,
    );
    status.value =
      'Saved ' +
      saved.labels +
      (saved.labels === 1 ? ' label' : ' labels') +
      ' on ' +
      saved.pages +
      (saved.pages === 1 ? ' PDF page.' : ' PDF pages.') +
      ' Excluded rows: ' +
      batch.invalidCount +
      '.';
  } catch (e) {
    status.value = explain(asError(e)).title;
  } finally {
    saving.value = false;
    sheetJob.value = '';
  }
}

type Reading = { symbology: string; payload: string };
const readings = ref<Reading[]>([]);
const showReading = ref(false);
const truncated = ref(false);
const checking = ref(false);
let request = 0;
function resetReading() {
  request++;
  readings.value = [];
  showReading.value = false;
  truncated.value = false;
  checking.value = false;
}
onDeactivated(() => {
  resetReading();
});
watch([section, createType], () => {
  resetReading();
  status.value = '';
});
async function checkImage() {
  resetReading();
  const id = request;
  checking.value = true;
  status.value = '';
  try {
    const [file] = await call('pickFiles', { many: false, kinds: ['image'] });
    if (!file || request !== id) return;
    const result = await invokeDevTool<{ codes: Reading[]; truncated: boolean }>('devtools.decode', {}, [file.handle]);
    if (request !== id) return;
    readings.value = result.codes;
    truncated.value = result.truncated;
    status.value = result.codes.length ? 'Decoded locally.' : 'Could not read a supported code. Try a clear, upright picture.';
  } catch (e) {
    if (request === id) status.value = explain(asError(e)).title;
  } finally {
    if (request === id) checking.value = false;
  }
}
const dirty = computed(() =>
  Boolean(
    eanInput.value ||
    barText.value ||
    urlPlain.value ||
    wifi.ssid ||
    wifi.password ||
    Object.values(vcard).some(Boolean) ||
    Object.values(emailQr).some(Boolean) ||
    phoneQr.value ||
    Object.values(smsQr).some(Boolean) ||
    Object.values(calQr).some(Boolean) ||
    batchRaw.value,
  ),
);
watch(dirty, (v) => emit('dirty', v), { immediate: true });

function loadExample() {
  if (saving.value) return;
  if (section.value === 'batch') {
    batchSymbology.value = 'ean13';
    batchRaw.value = 'payload,label,copies\n4006381333931,Item A,1\n4006381333932,Bad check digit,1\n5901234123457,Item B,2';
    status.value = 'Loaded synthetic batch sample.';
  } else {
    section.value = 'create';
    createType.value = 'ean13';
    eanInput.value = '4006381333931';
    status.value = 'Loaded example: Sample EAN-13.';
  }
}

function clear() {
  if (saving.value) return;
  status.value = '';
  if (section.value === 'check') return resetReading();
  if (section.value === 'batch') {
    batchRaw.value = '';
    return;
  }
  eanInput.value = '';
  barText.value = '';
  urlPlain.value = '';
  Object.assign(wifi, { ssid: '', password: '', security: 'WPA', hidden: false });
  Object.assign(vcard, { name: '', org: '', email: '', phone: '' });
  Object.assign(emailQr, { to: '', subject: '', body: '' });
  phoneQr.value = '';
  Object.assign(smsQr, { phone: '', message: '' });
  Object.assign(calQr, { summary: '', start: '', end: '', location: '' });
}

function resetAppearance() {
  printWidthMm.value = 40;
  printDpi.value = 300;
  status.value = 'Reset appearance to defaults.';
}

async function copyOutput() {
  if (section.value !== 'create') return;
  if (!payloadText.value) return;
  const res = await copyToClipboard(payloadText.value, true);
  status.value = res.ok ? 'Copied payload to clipboard.' : (res.reason ?? 'Could not copy.');
}

async function saveOutput() {
  if (section.value === 'batch') return exportSheet();
  if (section.value !== 'create') return;
  if (!payloadText.value || saving.value) return;
  saving.value = true;
  try {
    const grant = await call('pickSave', { name: 'codes-output.txt' });
    if (!grant) {
      status.value = 'Save cancelled.';
      return;
    }
    await invokeDevTool('devtools.save', { tool: 'codes', content: payloadText.value }, [], grant.grant);
    status.value = 'Saved output locally.';
  } catch (e) {
    status.value = explain(asError(e)).title;
  } finally {
    saving.value = false;
  }
}

async function saveCode(format: 'svg' | 'png') {
  const code = activeCode.value;
  if (!code || saving.value) return;
  saving.value = true;
  try {
    const grant = await call('pickSave', { name: `${code.symbology === 'qr' ? 'qr-code' : code.symbology}.${format}` });
    if (!grant) {
      status.value = 'Save cancelled.';
      return;
    }
    await invokeDevTool('devtools.code', { ...code, format }, [], grant.grant);
    status.value = `Saved ${format.toUpperCase()} locally.`;
  } catch (e) {
    status.value = explain(asError(e)).title;
  } finally {
    saving.value = false;
  }
}

defineExpose({ section, createType, loadExample, clear, copyOutput, saveOutput });
</script>

<template>
  <section class="dt-ws" aria-label="QR & Barcodes">
    <div class="dt-bar dt-head fit-560">
      <span class="dt-emblem"><AppIcon name="grid" :size="20" /></span>
      <div class="dt-name">
        <h2 id="devtool-title">QR &amp; Barcodes</h2>
        <p>Create codes, check images and print PDF label sheets</p>
      </div>
      <button
        type="button"
        class="dt-btn"
        v-if="section !== 'check'"
        aria-label="Load example"
        :disabled="saving"
        title="Load example"
        data-testid="load-example-btn"
        @click="loadExample"
      >
        <AppIcon name="doc" :size="15" /><span class="bar-word">Load example</span>
      </button>
      <button
        type="button"
        class="dt-btn"
        aria-label="Clear"
        :disabled="saving"
        :title="section === 'create' ? 'Clear all Create fields' : 'Clear'"
        @click="clear"
      >
        <AppIcon name="trash" :size="15" /><span class="bar-word">Clear</span>
      </button>
      <slot name="size" />
    </div>

    <div class="dt-deck">
      <ModeBar :modes="CODE_SECTIONS" :active="section" label="Code workspace" @select="!saving && (section = $event)" />
      <div v-if="section === 'create'" class="dt-bar dt-actions">
        <div class="dt-seg" role="group" aria-label="Code type">
          <button
            v-for="t in [
              { id: 'ean13', label: 'EAN-13' },
              { id: 'code128', label: 'Code 128' },
              { id: 'wifi', label: 'Wi-Fi' },
              { id: 'vcard', label: 'vCard' },
              { id: 'url', label: 'Link or text' },
              { id: 'email', label: 'Email' },
              { id: 'phone', label: 'Phone' },
              { id: 'sms', label: 'SMS' },
              { id: 'calendar', label: 'Calendar' },
            ] as const"
            :key="t.id"
            type="button"
            class="dt-btn"
            :aria-pressed="createType === t.id"
            @click="createType = t.id"
          >
            {{ t.label }}
          </button>
        </div>
        <span class="dt-grow" />
        <button type="button" class="dt-btn framed" @click="resetAppearance">Reset appearance</button>
      </div>
      <div v-else-if="section === 'batch'" class="dt-bar dt-actions">
        <select
          class="dt-select"
          v-model="batchEncoding"
          :disabled="saving"
          aria-label="Batch file encoding"
          title="Encoding for the next file you open"
        >
          <option value="auto">Auto · Unicode</option>
          <option v-for="(label, id) in encodings" :key="id" :value="id">{{ label }}</option>
        </select>
        <button class="dt-btn framed" :disabled="saving" @click="openBatch">Open CSV or JSON…</button>
        <span class="dt-hint">Print at actual size. Test one sheet before printing the batch.</span>
        <span class="dt-grow" />
        <button v-if="sheetJob" class="dt-btn framed" @click="cancelSheet">Cancel export</button>
        <button v-else class="dt-btn accent" :disabled="saving || !canExport" @click="exportSheet">Export PDF…</button>
      </div>
      <div v-else class="dt-bar dt-actions">
        <span class="dt-chip warn" data-testid="codes-privacy-badge"
          >Preview only — links &amp; Wi-Fi never opened automatically</span
        >
      </div>
    </div>

    <!-- Create -->
    <div v-if="section === 'create'" class="dt-panes">
      <div class="dt-pane">
        <div class="dt-bar dt-title"><strong>Content</strong></div>
        <div class="code-form">
          <template v-if="createType === 'ean13'">
            <label class="util-field"
              ><span>13-digit EAN-13 barcode</span
              ><input id="u08-ean" v-model="eanInput" class="dt-input full mono" type="text" placeholder="4006381333931"
            /></label>
            <button v-if="eanSuggestion" type="button" class="dt-btn framed" @click="eanInput = eanSuggestion">
              Add check digit → {{ eanSuggestion }}
            </button>
          </template>
          <label v-else-if="createType === 'code128'" class="util-field"
            ><span>Text for the barcode (up to 80 ASCII)</span
            ><input id="u08-bar" v-model="barText" class="dt-input full mono" type="text"
          /></label>
          <template v-else-if="createType === 'wifi'">
            <label class="util-field"
              ><span>Network SSID</span><input id="u08-ssid" v-model="wifi.ssid" class="dt-input full" type="text"
            /></label>
            <label class="util-field"
              ><span>Password</span
              ><input id="u08-pass" v-model="wifi.password" class="dt-input full" type="password" autocomplete="off"
            /></label>
            <label class="util-field"
              ><span>Security</span>
              <select id="u08-sec" v-model="wifi.security" class="dt-select">
                <option value="WPA">WPA/WPA2</option>
                <option value="WEP">WEP</option>
                <option value="nopass">Open (none)</option>
              </select>
            </label>
            <label class="dt-label"><input type="checkbox" v-model="wifi.hidden" /> Hidden network</label>
            <p class="dt-option-note">The code, copied payload and saved text can reveal the password. Keep them private.</p>
          </template>
          <template v-else-if="createType === 'vcard'">
            <label class="util-field"
              ><span>Full name</span><input id="u08-vname" v-model="vcard.name" class="dt-input full" type="text"
            /></label>
            <label class="util-field"
              ><span>Organisation</span><input id="u08-vorg" v-model="vcard.org" class="dt-input full" type="text"
            /></label>
            <label class="util-field"
              ><span>Email</span><input id="u08-vemail" v-model="vcard.email" class="dt-input full" type="text"
            /></label>
            <label class="util-field"
              ><span>Phone</span><input id="u08-vphone" v-model="vcard.phone" class="dt-input full" type="tel"
            /></label>
          </template>
          <template v-else-if="createType === 'email'">
            <label class="util-field"
              ><span>Recipient email</span><input v-model="emailQr.to" class="dt-input full" type="email"
            /></label>
            <label class="util-field"
              ><span>Subject</span><input v-model="emailQr.subject" class="dt-input full" type="text"
            /></label>
            <label class="util-field"
              ><span>Body</span><textarea v-model="emailQr.body" class="dt-textarea bordered" rows="3" />
            </label>
          </template>
          <label v-else-if="createType === 'phone'" class="util-field"
            ><span>Phone number</span><input v-model="phoneQr" class="dt-input full" type="tel"
          /></label>
          <template v-else-if="createType === 'sms'">
            <label class="util-field"
              ><span>Phone number</span><input v-model="smsQr.phone" class="dt-input full" type="tel"
            /></label>
            <label class="util-field"
              ><span>Message</span><textarea v-model="smsQr.message" class="dt-textarea bordered" rows="3" />
            </label>
          </template>
          <template v-else-if="createType === 'calendar'">
            <label class="util-field"
              ><span>Event title</span><input v-model="calQr.summary" class="dt-input full" type="text"
            /></label>
            <label class="util-field"
              ><span>Start (ISO date/time)</span
              ><input v-model="calQr.start" class="dt-input full mono" type="text" placeholder="2026-06-01T09:00:00Z"
            /></label>
            <label class="util-field"
              ><span>End (optional)</span><input v-model="calQr.end" class="dt-input full mono" type="text"
            /></label>
            <label class="util-field"
              ><span>Location</span><input v-model="calQr.location" class="dt-input full" type="text"
            /></label>
          </template>
          <label v-else class="util-field"
            ><span>Link or text</span
            ><input id="u08-url" v-model="urlPlain" class="dt-input full mono" type="text" placeholder="https://example.test"
          /></label>

          <div class="print-box">
            <strong>Print sizing guide</strong>
            <div class="design-row">
              <label class="util-field"
                ><span>Target mm</span
                ><input v-model.number="printWidthMm" class="dt-input num-w" type="number" min="10" max="300"
              /></label>
              <label class="util-field"
                ><span>DPI</span><input v-model.number="printDpi" class="dt-input num-w" type="number" min="72" max="1200"
              /></label>
            </div>
            <span v-if="printSize" class="dt-option-note"
              >Estimated width: {{ printSize.achievedWidthMm }} mm ({{ printSize.moduleScalePx }} px/module,
              {{ printSize.targetPixels }} px total). Guide only. Image size stays unchanged.</span
            >
          </div>
        </div>
      </div>

      <div class="dt-divider" aria-hidden="true" />

      <div class="dt-pane">
        <div class="dt-bar dt-title">
          <strong>Code and what it holds</strong>
          <span class="dt-grow" />
          <button type="button" class="dt-btn accent" :disabled="!payloadText" data-testid="copy-output-btn" @click="copyOutput">
            Copy payload
          </button>
          <button
            type="button"
            class="dt-btn"
            :disabled="!payloadText || saving"
            data-testid="save-output-btn"
            @click="saveOutput"
          >
            Save…
          </button>
        </div>
        <div class="code-preview">
          <p class="dt-hint">Nothing is opened, visited or joined.</p>
          <p v-if="codeError" class="dt-alert-bar danger" role="alert">{{ codeError }}</p>
          <template v-if="svg">
            <img
              class="code-img"
              data-testid="code-image"
              :src="`data:image/svg+xml,${encodeURIComponent(svg)}`"
              :alt="activeCode?.symbology === 'qr' ? 'QR code' : 'Barcode'"
            />
            <div class="dt-bar">
              <button type="button" class="dt-btn framed" :disabled="saving" data-testid="save-svg-btn" @click="saveCode('svg')">
                Save SVG…
              </button>
              <button type="button" class="dt-btn framed" :disabled="saving" data-testid="save-png-btn" @click="saveCode('png')">
                Save PNG…
              </button>
            </div>
          </template>
          <pre class="dt-textarea bordered mono selectable" data-testid="preview-output">{{
            displayText || 'Enter a code or load an example.'
          }}</pre>
        </div>
      </div>
    </div>

    <!-- Check image -->
    <div v-else-if="section === 'check'" class="dt-pane check-panel">
      <div class="dt-bar dt-title">
        <strong>Check image</strong>
        <button type="button" class="dt-btn accent" :disabled="checking" @click="checkImage">
          {{ checking ? 'Reading…' : 'Open image' }}
        </button>
      </div>
      <div class="code-form">
        <p>
          Choose a PNG or JPEG up to 8 MiB and 4 megapixels. Decoded text stays hidden until you reveal it. Links never open
          automatically.
        </p>
        <template v-if="readings.length">
          <label class="dt-label"><input type="checkbox" v-model="showReading" /> Show decoded text</label>
          <div v-for="(reading, index) in readings" :key="index">
            <strong>{{ reading.symbology.toUpperCase() }}</strong> ·
            <span data-testid="reading-status">{{
              !activeCode
                ? 'Decoded'
                : reading.symbology === activeCode.symbology && reading.payload === activeCode.payload
                  ? 'Matches Create'
                  : 'Different from Create'
            }}</span>
            <pre v-if="showReading" class="selectable">{{ reading.payload }}</pre>
          </div>
          <p v-if="truncated">Showing the first 32 results.</p>
        </template>
        <p class="dt-hint">Try the printed code at its intended size before sharing.</p>
      </div>
    </div>

    <!-- Batch -->
    <div v-else class="dt-panes" :inert="saving">
      <div class="dt-pane">
        <div class="dt-bar dt-title"><strong>Batch CSV or JSON</strong></div>
        <div class="code-form">
          <select v-model="batchSymbology" class="dt-select" aria-label="Batch code type">
            <option value="ean13">EAN-13</option>
            <option value="code128">Code 128</option>
            <option value="qr">QR</option>
          </select>
          <textarea
            v-model="batchRaw"
            aria-label="Batch records"
            class="dt-textarea bordered mono selectable batch-box"
            placeholder="payload,label,copies&#10;4006381333931,Item A,1"
          />
          <div class="print-box">
            <div class="design-row">
              <label class="util-field"
                >Paper<select v-model="paper" class="dt-select">
                  <option value="a4">A4</option>
                  <option value="letter">US Letter</option>
                  <option value="custom">Custom</option>
                </select></label
              >
              <template v-if="paper === 'custom'">
                <label class="util-field"
                  >Width mm<input v-model.number="paperW" type="number" min="50" max="500" class="dt-input num-w"
                /></label>
                <label class="util-field"
                  >Height mm<input v-model.number="paperH" type="number" min="50" max="500" class="dt-input num-w"
                /></label>
              </template>
              <label class="util-field"
                >Fill order<select class="dt-select" v-model="downFirst">
                  <option :value="false">Across first</option>
                  <option :value="true">Down first</option>
                </select></label
              >
              <label class="util-field"
                >First slot<input
                  class="dt-input num-w"
                  type="number"
                  min="1"
                  :max="sheetRows * sheetCols"
                  v-model.number="startSlot"
              /></label>
            </div>
            <div class="design-row">
              <label class="util-field"
                ><span>Cols</span><input v-model.number="sheetCols" class="dt-input num-w" type="number" min="1"
              /></label>
              <label class="util-field"
                ><span>Rows</span><input v-model.number="sheetRows" class="dt-input num-w" type="number" min="1"
              /></label>
              <label class="util-field"
                ><span>Margin mm</span><input v-model.number="sheetMargin" class="dt-input num-w" type="number" min="0"
              /></label>
              <label class="util-field"
                ><span>Gap mm</span><input v-model.number="sheetGap" class="dt-input num-w" type="number" min="0"
              /></label>
            </div>
          </div>
        </div>
      </div>
      <div class="dt-divider" aria-hidden="true" />
      <div class="dt-pane">
        <div class="dt-bar dt-title"><strong>Sheet layout &amp; validation</strong></div>
        <div v-if="batchResult && !batchResult.ok" class="dt-alert-bar danger" role="alert">{{ batchResult.error }}</div>
        <div v-else-if="batchResult && batchResult.ok" class="code-form">
          <p v-if="batchResult.truncated" class="dt-alert-bar warning" role="alert">
            Only the first 500 rows are shown. Split the batch before exporting.
          </p>
          <p class="dt-hint">
            Valid: {{ batchResult.summary.validCount }} · Invalid: {{ batchResult.summary.invalidCount }} · Total labels:
            {{ batchResult.summary.totalLabels }} ·
            {{
              sheetCapacity.fits
                ? `${sheetCapacity.perPage} per sheet · ${sheetCapacity.cellWidthMm} × ${sheetCapacity.cellHeightMm} mm`
                : sheetCapacity.reason
            }}
          </p>
          <label v-if="batchResult.summary.invalidCount" class="dt-label dt-alert-bar warning"
            ><input v-model="allowSkipped" type="checkbox" /> Export valid rows only (exclude
            {{ batchResult.summary.invalidCount }})</label
          >
          <div class="sheet-sample" v-if="sheetCapacity.fits && sheetCapacity.pageCount">
            <div
              class="sheet-map"
              aria-hidden="true"
              :style="{
                aspectRatio: layout.pageWidthMm + '/' + layout.pageHeightMm,
                gridTemplateColumns: 'repeat(' + sheetCols + ',1fr)',
                gridTemplateRows: 'repeat(' + sheetRows + ',1fr)',
                padding: (sheetMargin * 150) / layout.pageWidthMm + 'px',
                gap: (sheetGap * 150) / layout.pageWidthMm + 'px',
              }"
            >
              <span v-for="(n, i) in cells" :key="i" :class="{ filled: n }">{{ n }}</span>
            </div>
            <div>
              <strong>Page {{ page }} of {{ sheetCapacity.pageCount }}</strong>
              <p class="dt-hint">Numbers show source rows. Empty slots stay blank. Labels print below the codes.</p>
              <div class="design-row" v-if="sheetCapacity.pageCount > 1">
                <button class="dt-btn framed" :disabled="page === 1" @click="page--">Previous</button
                ><button class="dt-btn framed" :disabled="page === sheetCapacity.pageCount" @click="page++">Next</button>
              </div>
            </div>
          </div>
          <table class="diag-table">
            <thead>
              <tr>
                <th>Row</th>
                <th>Label</th>
                <th>Copies</th>
                <th>Status</th>
                <th>Note</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="r in batchResult.summary.rows" :key="r.row">
                <td>{{ r.row }}</td>
                <td>{{ r.label || '—' }}</td>
                <td>{{ r.copies }}</td>
                <td>
                  <span class="dt-chip" :class="r.valid ? 'valid' : 'invalid'">{{ r.valid ? 'Valid' : 'Invalid' }}</span>
                </td>
                <td>{{ r.error || (r.warning?.startsWith('JSON') ? r.warning : '—') }}</td>
              </tr>
            </tbody>
          </table>
        </div>
        <div v-else class="dt-blank">
          <b>Paste CSV or JSON records</b
          ><span>Enter up to 500 rows with payload, label and copies. Choose Load example to try a two-column sheet.</span>
        </div>
      </div>
    </div>

    <footer class="dt-bar dt-status" role="status" aria-live="polite" data-testid="devtools-status">
      <span v-if="status">{{ status }}</span>
      <span v-else class="dt-chip valid">Local only</span>
    </footer>
  </section>
</template>

<style scoped src="./workspace.css"></style>
<style scoped>
.code-form,
.code-preview {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px;
  flex: 1;
  min-height: 0;
  overflow: auto;
}
.code-img {
  align-self: center;
  max-width: 100%;
  max-height: 220px;
}
.util-field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 12px;
  color: var(--muted);
}
.full {
  width: 100% !important;
}
.num-w {
  width: 72px !important;
}
.mono {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
}
.bordered {
  border: 1px solid var(--line) !important;
  border-radius: 8px !important;
  background: var(--sunken) !important;
}
.sheet-sample {
  display: flex;
  align-items: center;
  gap: 14px;
  flex-wrap: wrap;
  background: var(--sunken);
  border: 1px solid var(--line);
  border-radius: 10px;
  padding: 12px;
}
.sheet-sample > div:last-child {
  flex: 1;
  min-width: 120px;
}
.sheet-map {
  width: 150px;
  max-width: 100%;
  display: grid;
  background: white;
  box-shadow: var(--shadow-1);
  box-sizing: border-box;
}
.sheet-map span {
  min-height: 0;
  min-width: 0;
  display: grid;
  place-items: center;
  overflow: hidden;
  font-size: 10px;
  color: #114832;
  border: 1px dashed #cfd7d2;
  border-radius: 2px;
}
.sheet-map span.filled {
  background: #e2f5e9;
  border: 1px solid #9cceb3;
}
.diag-table {
  overflow-wrap: anywhere;
  table-layout: fixed;
}
.batch-box {
  flex: 1;
  min-height: 160px;
}
.print-box {
  margin-top: auto;
  padding: 10px;
  border-radius: 8px;
  border: 1px solid var(--line);
  background: var(--sunken);
  display: grid;
  gap: 6px;
}
.design-row {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.check-panel {
  flex: 1;
}
.diag-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12px;
}
.diag-table th,
.diag-table td {
  padding: 5px 8px;
  border-bottom: 1px solid var(--line);
  text-align: left;
}
</style>
