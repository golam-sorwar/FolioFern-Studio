<script setup lang="ts">
/** Redesigned Design & Web Helpers workspace: Color, alpha WCAG Contrast, Multi-stop Gradient, CSS Units and isolated HTML/CSS preview. */
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModeBar from './ModeBar.vue';
import type { ModeTabSpec } from '@/lib/devtools/navigation';
import {
  buildMultiStopGradient,
  buildPaletteSwatches,
  evaluateContrastAlpha,
  paletteToCssVars,
  parseAnyColor,
  rgbaToHex,
  rgbaToHsl,
  rgbaToOklch,
  sanitizeCssForPreview,
  type GradientKind,
  type MultiGradientStop,
} from '@/lib/devtools/design';
import {
  convertCssUnitsAll,
  copyToClipboard,
  htmlCheckReport,
  htmlFacts,
  htmlPreviewDocument,
  htmlTextContent,
  invokeDevTool,
  sanitizeInertMarkup,
  splitEmailSource,
  type CssUnit,
} from '@/lib/devtools';
import { asError, call } from '@/lib/bridge';
import { explain } from '@/lib/format';

type DesignMode = 'color' | 'contrast' | 'gradient' | 'units' | 'html-render';

const DESIGN_MODES: readonly ModeTabSpec<DesignMode>[] = [
  { id: 'color', label: 'Color', icon: 'brush', owner: 'design', description: 'Convert colors and build palettes' },
  {
    id: 'contrast',
    label: 'WCAG Contrast',
    icon: 'contrast',
    owner: 'design',
    description: 'Check contrast with backdrop support',
  },
  { id: 'gradient', label: 'Gradient', icon: 'layers', owner: 'design', description: 'Build multi-stop CSS gradients' },
  { id: 'units', label: 'CSS Units', icon: 'ruler', owner: 'design', description: 'Convert px, rem, em, pt, vw and vh' },
  { id: 'html-render', label: 'HTML Preview', icon: 'code', owner: 'design', description: 'Inert local HTML & CSS preview' },
];

const emit = defineEmits<{ dirty: [value: boolean] }>();

const mode = ref<DesignMode>('contrast');
const status = ref('');
const saving = ref(false);

/* ─────────────────────────── Color ─────────────────────────── */
const colorInput = ref('#0d5c36');
const parsedColor = computed(() => parseAnyColor(colorInput.value));
const colorFormats = computed(() => {
  const c = parsedColor.value;
  if (!c) return null;
  const hsl = rgbaToHsl(c);
  const oklch = rgbaToOklch(c);
  return {
    hex: rgbaToHex(c, c.a < 1),
    rgb: `rgb(${Math.round(c.r)} ${Math.round(c.g)} ${Math.round(c.b)}${c.a < 1 ? ` / ${c.a.toFixed(2)}` : ''})`,
    hsl: `hsl(${hsl.h.toFixed(1)} ${hsl.s.toFixed(1)}% ${hsl.l.toFixed(1)}%${c.a < 1 ? ` / ${c.a.toFixed(2)}` : ''})`,
    oklch: `oklch(${(oklch.l * 100).toFixed(2)}% ${oklch.c.toFixed(3)} ${oklch.h.toFixed(1)})`,
    palette: buildPaletteSwatches(c),
  };
});

function sendColorToContrast(hex: string) {
  fg.value = hex;
  mode.value = 'contrast';
  status.value = `Sent ${hex} to WCAG Contrast foreground.`;
}

/* ─────────────────────────── Contrast ─────────────────────────── */
const fg = ref('#1b263b');
const bg = ref('#f4f6f5');
const backdrop = ref('#ffffff');
const contrast = computed(() => evaluateContrastAlpha(fg.value, bg.value, backdrop.value));

function swapContrast() {
  const prev = fg.value;
  fg.value = bg.value;
  bg.value = prev;
}

function applySuggestedFg() {
  if (contrast.value?.suggestion) {
    fg.value = contrast.value.suggestion;
    status.value = `Applied accessible foreground ${contrast.value.suggestion}.`;
  }
}

/* ─────────────────────────── Multi-stop Gradient ─────────────────────────── */
let nextStopId = 4;
const gradKind = ref<GradientKind>('linear');
const gradAngle = ref(135);
const gradStops = ref<MultiGradientStop[]>([
  { id: 1, color: '#0d5c36', position: 0, opacity: 1 },
  { id: 2, color: '#4ed98a', position: 100, opacity: 1 },
]);
const gradCss = computed(() => buildMultiStopGradient(gradKind.value, gradAngle.value, gradStops.value));

function addStop() {
  gradStops.value.push({ id: nextStopId++, color: '#2b8a5c', position: 50, opacity: 1 });
  gradStops.value.sort((a, b) => a.position - b.position);
}
function removeStop(id: number) {
  if (gradStops.value.length <= 2) return;
  gradStops.value = gradStops.value.filter((s) => s.id !== id);
}
function reverseStops() {
  gradStops.value = [...gradStops.value].reverse().map((s) => ({ ...s, position: 100 - s.position }));
}

/* ─────────────────────────── CSS Units ─────────────────────────── */
const unitVal = ref(24);
const unitFrom = ref<CssUnit>('px');
const rootPx = ref(16);
const parentPx = ref(20);
const vpWidth = ref(1440);
const vpHeight = ref(900);
const unitResults = computed(() =>
  convertCssUnitsAll(unitVal.value, unitFrom.value, {
    rootPx: rootPx.value,
    parentPx: parentPx.value,
    viewportWidth: vpWidth.value,
    viewportHeight: vpHeight.value,
  }),
);

/* ─────────────────────────── HTML & CSS Preview ─────────────────────────── */
const markupInput = ref('');
const customCss = ref('');
const htmlView = ref<'preview' | 'text' | 'source' | 'check' | 'tech'>('preview');
const htmlTabs = [
  { id: 'preview', label: 'Preview' },
  { id: 'text', label: 'Text' },
  { id: 'source', label: 'HTML Source' },
  { id: 'check', label: 'HTML Check' },
  { id: 'tech', label: 'Tech Info' },
] as const;
const devices = [
  { id: 'mobile', label: 'Mobile', width: 375 },
  { id: 'tablet', label: 'Tablet', width: 768 },
  { id: 'desktop', label: 'Desktop', width: 1024 },
] as const;
const previewWidth = ref(1024);
const secondWidth = ref(375);
const zoom = ref(100);
const darkPreview = ref(false);
const showImages = ref(false);
const compareWidths = ref(false);
const stageEl = ref<HTMLElement | null>(null);
const stageW = ref(560);
const stageH = ref(320);
let stageObserver: ResizeObserver | null = null;

watch(stageEl, (el) => {
  stageObserver?.disconnect();
  stageObserver = null;
  if (!el) return;
  const measure = () => {
    stageW.value = Math.max(240, el.clientWidth);
    stageH.value = Math.max(180, el.clientHeight);
  };
  measure();
  if (typeof ResizeObserver !== 'undefined') {
    stageObserver = new ResizeObserver(measure);
    stageObserver.observe(el);
  }
});
onBeforeUnmount(() => stageObserver?.disconnect());

const safeW = (w: number) => (Number.isFinite(Number(w)) ? Math.min(2000, Math.max(200, Math.round(Number(w)))) : 1024);
const previewPx = computed(() => safeW(previewWidth.value));
const secondPx = computed(() => safeW(secondWidth.value));
const scaleFor = (w: number, cols: number) => {
  const avail = Math.max(160, (stageW.value - 12 * (cols + 1)) / cols);
  return Math.max(0.15, Math.min(avail / w, Math.max(0.2, zoom.value / 100)));
};

const emailSource = computed(() => splitEmailSource(markupInput.value));
const inert = computed(() => sanitizeInertMarkup(emailSource.value.body));
const safeCss = computed(() => sanitizeCssForPreview(customCss.value));
const previewDoc = computed(() => {
  let html = inert.value.html;
  if (!showImages.value) {
    html = html.replace(
      /<img\b[^>]*>/gi,
      '<span style="display:inline-block;padding:3px 7px;border:1px dashed #999;border-radius:4px;font-size:12px;color:#666">[Image hidden]</span>',
    );
  }
  const doc = htmlPreviewDocument(html);
  const style = `<style>html,body{margin:0;padding:12px;font-family:system-ui,-apple-system,"Segoe UI",sans-serif;line-height:1.5;box-sizing:border-box}img{max-width:100%;height:auto}${
    darkPreview.value
      ? 'html{color-scheme:dark;background:#111;color:#eee}body{background:#111;color:#eee}a{color:#8ab4f8}'
      : 'html{color-scheme:light;background:#fff;color:#111}body{background:#fff;color:#111}'
  }${safeCss.value.css}</style>`;
  return doc.replace(/(<head\b[^>]*>)/i, (head) => head + style);
});
const htmlText = computed(() => htmlTextContent(inert.value.html));
const checkReport = computed(() => htmlCheckReport(emailSource.value.body));
const facts = computed(() => htmlFacts(emailSource.value.body, inert.value.html));
const factRows = computed(() => {
  const f = facts.value;
  return [
    { label: 'Characters typed', value: f.characters.toLocaleString('en-US') },
    { label: 'Sanitized characters', value: f.sanitizedCharacters.toLocaleString('en-US') },
    { label: 'Visible text characters', value: f.textCharacters.toLocaleString('en-US') },
    { label: 'Title', value: f.title || 'None' },
    { label: 'Language', value: f.language || 'Not set' },
    { label: 'Headings', value: String(f.headings) },
    { label: 'Links', value: String(f.links) },
    { label: 'Pictures', value: `${f.images} (${f.imagesWithoutAlt} without alt text)` },
    { label: 'Forms', value: String(f.forms) },
    { label: 'Tables', value: String(f.tables) },
    { label: 'Style blocks and attributes', value: String(f.styles) },
  ];
});

watch([markupInput, customCss], ([html, css]) => emit('dirty', Boolean(html || css)), { immediate: true });
watch(mode, () => {
  status.value = '';
});

const outputText = computed(() => {
  if (mode.value === 'color' && colorFormats.value) {
    return paletteToCssVars('brand', colorFormats.value.palette.shades);
  }
  if (mode.value === 'contrast' && contrast.value) {
    const c = contrast.value;
    return `${c.effectiveFg} on ${c.effectiveBg} — Contrast ${c.displayRatio}:1 (AA normal: ${c.aaNormal ? 'Pass' : 'Fail'}, AA large: ${c.aaLarge ? 'Pass' : 'Fail'}, AAA normal: ${c.aaaNormal ? 'Pass' : 'Fail'})`;
  }
  if (mode.value === 'gradient') return `background-image: ${gradCss.value};`;
  if (mode.value === 'units') {
    const u = unitResults.value;
    return `px: ${u.px}\nrem: ${u.rem}\nem: ${u.em}\npt: ${u.pt}\nvw: ${u.vw}\nvh: ${u.vh}`;
  }
  return mode.value === 'html-render' ? inert.value.html : '';
});

function loadExample() {
  mode.value = 'html-render';
  htmlView.value = 'preview';
  markupInput.value =
    '<div class="card"><h3>Offline card</h3><p>Safe text only.</p><script>alert("blocked")<' +
    '/script><img src="https://example.test/pixel.png" onerror="alert(1)"></div>';
  customCss.value = '.card { border: 1px solid #cbd5e1; padding: 16px; border-radius: 10px; }';
  status.value = 'Loaded synthetic HTML snippet.';
}

function clear() {
  status.value = '';
  if (mode.value === 'color') {
    colorInput.value = '';
    return;
  }
  if (mode.value === 'units') {
    unitVal.value = 0;
    return;
  }
  if (mode.value === 'gradient') {
    gradKind.value = 'linear';
    gradAngle.value = 135;
    gradStops.value = [
      { id: 1, color: '#0d5c36', position: 0, opacity: 1 },
      { id: 2, color: '#4ed98a', position: 100, opacity: 1 },
    ];
    return;
  }
  if (mode.value === 'html-render') {
    markupInput.value = '';
    customCss.value = '';
    return;
  }
  fg.value = '#1b263b';
  bg.value = '#f4f6f5';
  backdrop.value = '#ffffff';
  status.value = '';
}

async function copyOutput() {
  if (!outputText.value) return;
  const res = await copyToClipboard(outputText.value, true);
  status.value = res.ok ? 'Copied output to clipboard.' : (res.reason ?? 'Could not copy.');
}

async function saveOutput() {
  const content = outputText.value;
  if (!content || saving.value) return;
  saving.value = true;
  try {
    const ext = mode.value === 'html-render' ? 'html' : mode.value === 'gradient' || mode.value === 'color' ? 'css' : 'txt';
    const grant = await call('pickSave', { name: `design-${mode.value}.${ext}` });
    if (!grant) {
      status.value = 'Save cancelled.';
      return;
    }
    await invokeDevTool('devtools.save', { tool: 'design', content }, [], grant.grant);
    status.value = 'Saved output locally.';
  } catch (e) {
    status.value = explain(asError(e)).title;
  } finally {
    saving.value = false;
  }
}

defineExpose({ mode, loadExample, clear, copyOutput, saveOutput });
</script>

<template>
  <section class="dt-ws" aria-label="Design & Web Helpers">
    <div class="dt-bar dt-head fit-560">
      <span class="dt-emblem"><AppIcon name="contrast" :size="20" /></span>
      <div class="dt-name">
        <h2 id="devtool-title">Design &amp; Web Helpers</h2>
        <p>Colors, WCAG contrast, gradients, CSS units and inert HTML preview</p>
      </div>
      <button
        type="button"
        class="dt-btn"
        aria-label="Load example"
        title="Load example"
        data-testid="load-example-btn"
        @click="loadExample"
      >
        <AppIcon name="doc" :size="15" /><span class="bar-word">Load example</span>
      </button>
      <button type="button" class="dt-btn" aria-label="Clear" title="Clear" @click="clear">
        <AppIcon name="trash" :size="15" /><span class="bar-word">Clear</span>
      </button>
      <slot name="size" />
    </div>

    <div class="dt-deck">
      <ModeBar :modes="DESIGN_MODES" :active="mode" label="Design modes" @select="mode = $event" />
      <div v-if="mode === 'html-render'" class="dt-bar dt-actions">
        <div class="dt-seg" role="group" aria-label="HTML preview view">
          <button
            v-for="tab in htmlTabs"
            :key="tab.id"
            type="button"
            class="dt-btn"
            :aria-pressed="htmlView === tab.id"
            :data-testid="`u07-html-tab-${tab.id}`"
            @click="htmlView = tab.id"
          >
            {{ tab.label }}
            <span v-if="tab.id === 'check' && checkReport.warnings" class="dt-chip invalid">{{ checkReport.warnings }}</span>
          </button>
        </div>
        <span class="dt-grow" />
        <span class="dt-chip warn" data-testid="design-privacy-badge"
          >Inert preview — scripts &amp; remote resources blocked</span
        >
      </div>
      <div
        v-else-if="(mode === 'color' && !parsedColor) || (mode === 'contrast' && !contrast)"
        class="dt-bar dt-alert-bar danger"
        role="alert"
      >
        Enter a valid HEX, RGB or HSL color to continue.
      </div>
    </div>

    <div class="dt-panes design-grid">
      <!-- Left panel -->
      <div class="dt-pane">
        <div class="dt-bar dt-title"><strong>Controls</strong></div>
        <div v-if="mode === 'color'" class="design-form">
          <label class="util-field"
            ><span>Color (HEX, RGB or HSL)</span><input v-model="colorInput" class="dt-input full mono" type="text"
          /></label>
          <div v-if="colorFormats" class="color-formats">
            <div>
              <strong>HEX:</strong> <code>{{ colorFormats.hex }}</code>
            </div>
            <div>
              <strong>RGB:</strong> <code>{{ colorFormats.rgb }}</code>
            </div>
            <div>
              <strong>HSL:</strong> <code>{{ colorFormats.hsl }}</code>
            </div>
            <div>
              <strong>OKLCH:</strong> <code>{{ colorFormats.oklch }}</code>
            </div>
            <div class="swatch-row">
              <button
                v-for="hex in colorFormats.palette.shades"
                :key="hex"
                type="button"
                class="swatch"
                :style="{ backgroundColor: hex }"
                :title="`Send ${hex} to contrast`"
                @click="sendColorToContrast(hex)"
              />
            </div>
          </div>
          <p v-else class="dt-alert-bar danger" role="alert">Enter a valid HEX, RGB or HSL color.</p>
        </div>

        <div v-else-if="mode === 'contrast'" class="design-form">
          <label class="util-field"
            ><span>Foreground</span><input id="u07-fg" v-model="fg" class="dt-input full mono" type="text"
          /></label>
          <label class="util-field"
            ><span>Background</span><input id="u07-bg" v-model="bg" class="dt-input full mono" type="text"
          /></label>
          <label class="util-field"
            ><span>Backdrop (for alpha)</span><input v-model="backdrop" class="dt-input full mono" type="text"
          /></label>
          <div class="dt-bar">
            <button type="button" class="dt-btn framed" @click="swapContrast">Swap</button>
            <button v-if="contrast?.suggestion" type="button" class="dt-btn accent" @click="applySuggestedFg">
              Apply {{ contrast.suggestion }}
            </button>
          </div>
        </div>

        <div v-else-if="mode === 'gradient'" class="design-form">
          <div class="design-row">
            <select v-model="gradKind" class="dt-select" aria-label="Gradient type">
              <option value="linear">Linear</option>
              <option value="radial">Radial</option>
              <option value="conic">Conic</option>
            </select>
            <input v-model.number="gradAngle" class="dt-input num-w" type="number" aria-label="Angle" />
            <button type="button" class="dt-btn framed" @click="addStop">Add stop</button>
            <button type="button" class="dt-btn framed" @click="reverseStops">Reverse</button>
          </div>
          <div v-for="stop in gradStops" :key="stop.id" class="design-row">
            <input v-model="stop.color" class="dt-input stop-col mono" type="text" aria-label="Stop color" />
            <input
              v-model.number="stop.position"
              class="dt-input num-w"
              type="number"
              min="0"
              max="100"
              aria-label="Stop position %"
            />
            <input
              v-model.number="stop.opacity"
              class="dt-input num-w"
              type="number"
              min="0"
              max="1"
              step="0.05"
              aria-label="Stop opacity"
            />
            <button type="button" class="dt-btn" :disabled="gradStops.length <= 2" @click="removeStop(stop.id)">Remove</button>
          </div>
        </div>

        <div v-else-if="mode === 'units'" class="design-form">
          <div class="design-row">
            <label class="util-field"
              ><span>Value</span><input v-model.number="unitVal" class="dt-input num-w" type="number"
            /></label>
            <label class="util-field"
              ><span>Unit</span>
              <select v-model="unitFrom" class="dt-select">
                <option value="px">px</option>
                <option value="rem">rem</option>
                <option value="em">em</option>
                <option value="pt">pt</option>
                <option value="vw">vw</option>
                <option value="vh">vh</option>
              </select>
            </label>
          </div>
          <div class="design-row">
            <label class="util-field"
              ><span>Root px</span><input v-model.number="rootPx" class="dt-input num-w" type="number" min="1"
            /></label>
            <label class="util-field"
              ><span>Parent px</span><input v-model.number="parentPx" class="dt-input num-w" type="number" min="1"
            /></label>
            <label class="util-field"
              ><span>Viewport W</span><input v-model.number="vpWidth" class="dt-input num-w" type="number" min="1"
            /></label>
            <label class="util-field"
              ><span>Viewport H</span><input v-model.number="vpHeight" class="dt-input num-w" type="number" min="1"
            /></label>
          </div>
        </div>

        <div v-else class="design-form html-editors">
          <label class="util-field grow-f">
            <span>HTML snippet</span>
            <textarea
              id="u07-markup"
              v-model="markupInput"
              class="dt-textarea bordered mono selectable"
              placeholder="Paste HTML or email source…"
            />
          </label>
          <label class="util-field css-f">
            <span>Optional CSS (sanitized)</span>
            <textarea v-model="customCss" class="dt-textarea bordered mono selectable" placeholder=".card { padding: 12px; }" />
          </label>
        </div>
      </div>

      <div class="dt-divider" aria-hidden="true" />

      <!-- Right panel -->
      <div class="dt-pane">
        <div class="dt-bar dt-title">
          <strong>Preview</strong>
          <span class="dt-grow" />
          <button type="button" class="dt-btn accent" :disabled="!outputText" data-testid="copy-output-btn" @click="copyOutput">
            Copy
          </button>
          <button
            type="button"
            class="dt-btn"
            :disabled="!outputText || saving"
            data-testid="save-output-btn"
            @click="saveOutput"
          >
            Save…
          </button>
        </div>

        <template v-if="mode === 'contrast'">
          <div
            v-if="contrast"
            class="contrast-box"
            :style="{ color: contrast.effectiveFg, backgroundColor: contrast.effectiveBg }"
          >
            <strong>Sample heading · {{ contrast.displayRatio }}:1</strong>
            <span
              >AA Normal: {{ contrast.aaNormal ? 'Pass' : 'Fail' }} · AA Large: {{ contrast.aaLarge ? 'Pass' : 'Fail' }} · AAA
              Normal: {{ contrast.aaaNormal ? 'Pass' : 'Fail' }}</span
            >
          </div>
          <pre class="dt-textarea selectable result-pre" data-testid="preview-output">{{ outputText }}</pre>
        </template>

        <template v-else-if="mode === 'gradient'">
          <div class="grad-swatch" :style="{ backgroundImage: gradCss }" aria-label="CSS gradient preview" />
          <pre class="dt-textarea selectable result-pre" data-testid="preview-output">{{ outputText }}</pre>
        </template>

        <template v-else-if="mode === 'html-render'">
          <template v-if="htmlView === 'preview'">
            <div class="dt-bar preview-controls">
              <button
                v-for="d in devices"
                :key="d.id"
                type="button"
                class="dt-btn framed"
                :aria-pressed="previewPx === d.width && !compareWidths"
                :data-testid="`u07-device-${d.id}`"
                @click="
                  previewWidth = d.width;
                  compareWidths = false;
                "
              >
                {{ d.label }}
              </button>
              <label class="dt-label"
                >Width<input
                  v-model.number="previewWidth"
                  class="dt-input num-w"
                  type="number"
                  min="200"
                  max="2000"
                  aria-label="Preview width"
              /></label>
              <label v-if="compareWidths" class="dt-label"
                >Compare with<input
                  v-model.number="secondWidth"
                  class="dt-input num-w"
                  type="number"
                  min="200"
                  max="2000"
                  aria-label="Second preview width"
              /></label>
              <label class="dt-label"
                >Zoom<input
                  v-model.number="zoom"
                  type="range"
                  min="20"
                  max="150"
                  step="10"
                  aria-label="Preview zoom"
                  style="width: 80px"
                />{{ zoom }}%</label
              >
              <label class="dt-label"><input v-model="darkPreview" class="dt-check" type="checkbox" /><span>Dark</span></label>
              <label class="dt-label"><input v-model="showImages" class="dt-check" type="checkbox" /><span>Images</span></label>
              <label class="dt-label"
                ><input v-model="compareWidths" class="dt-check" type="checkbox" /><span>Compare</span></label
              >
            </div>
            <div ref="stageEl" class="stage" data-testid="html-preview-stage">
              <iframe
                v-if="!compareWidths"
                class="inert-frame"
                data-testid="html-preview"
                title="Rendered HTML preview"
                sandbox=""
                :style="{
                  width: previewPx + 'px',
                  height: Math.max(160, stageH / scaleFor(previewPx, 1)) + 'px',
                  transform: `scale(${scaleFor(previewPx, 1)})`,
                }"
                :srcdoc="previewDoc"
              />
              <div v-else class="cmp-row">
                <div v-for="(w, i) in [previewPx, secondPx]" :key="i" class="cmp-cell">
                  <iframe
                    class="inert-frame"
                    :title="`HTML comparison ${i + 1} at ${w} px`"
                    sandbox=""
                    :style="{
                      width: w + 'px',
                      height: Math.max(160, stageH / scaleFor(w, 2)) + 'px',
                      transform: `scale(${scaleFor(w, 2)})`,
                    }"
                    :srcdoc="previewDoc"
                  />
                </div>
              </div>
            </div>
            <p class="dt-hint" data-testid="inert-strip-stats">
              Extra CSS affects preview only. Copy and Save use sanitized HTML. Scripts and remote resources blocked. Removed:
              {{ inert.blockedScripts }} scripts, {{ inert.blockedEvents }} events, {{ inert.blockedRemoteRefs }} remote refs,
              {{ safeCss.blockedImports }} CSS @imports.
            </p>
          </template>
          <pre v-else-if="htmlView === 'text'" class="dt-textarea selectable result-pre" data-testid="u07-html-text">{{
            htmlText || 'No visible text found.'
          }}</pre>
          <pre v-else-if="htmlView === 'source'" class="dt-textarea selectable result-pre" data-testid="u07-html-source">{{
            inert.html || 'No sanitized HTML yet.'
          }}</pre>
          <div v-else-if="htmlView === 'check'" class="check-body">
            <ul data-testid="u07-html-check">
              <li v-for="(item, i) in checkReport.issues" :key="i">{{ item }}</li>
            </ul>
            <table v-if="checkReport.features.length" class="diag-table" data-testid="u07-html-features">
              <thead>
                <tr>
                  <th>Feature</th>
                  <th>Lines</th>
                  <th>Note</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="f in checkReport.features" :key="f.name">
                  <td>{{ f.name }}</td>
                  <td>{{ f.lines.join(', ') }}</td>
                  <td>{{ f.detail }}</td>
                </tr>
              </tbody>
            </table>
          </div>
          <div v-else class="check-body">
            <dl class="facts-grid" data-testid="u07-html-tech">
              <template v-for="row in factRows" :key="row.label"
                ><dt>{{ row.label }}</dt>
                <dd>{{ row.value }}</dd></template
              >
            </dl>
            <div data-testid="u07-html-headers">
              <strong>Email Headers</strong>
              <p v-if="!emailSource.headers.length" class="dt-hint">No email headers found.</p>
              <p v-for="h in emailSource.headers" :key="h.name" class="mono">{{ h.name }}: {{ h.value }}</p>
            </div>
            <div data-testid="u07-html-smtp">
              <strong>SMTP Transaction Info</strong>
              <p class="dt-hint">Not in the message.</p>
            </div>
          </div>
        </template>

        <pre v-else class="dt-textarea selectable result-pre" data-testid="preview-output">{{ outputText }}</pre>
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
.design-form {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px;
  flex: 1;
  min-height: 0;
  overflow: auto;
}
.design-row {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  align-items: center;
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
.stop-col {
  width: 108px !important;
}
.grow-f {
  flex: 1;
  min-height: 120px;
}
.css-f {
  height: 100px;
  flex: none;
}
.mono {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
}
.bordered {
  border: 1px solid var(--line) !important;
  border-radius: 8px !important;
  background: var(--sunken) !important;
}
.swatch-row {
  display: flex;
  gap: 6px;
  margin-top: 8px;
}
.swatch {
  width: 32px;
  height: 32px;
  border-radius: 7px;
  border: 1px solid var(--line);
  cursor: pointer;
}
.color-formats {
  display: grid;
  gap: 5px;
  font-size: 12px;
}
.contrast-box {
  margin: 12px;
  padding: 14px;
  border-radius: 10px;
  border: 1px solid var(--line);
  display: grid;
  gap: 4px;
}
.grad-swatch {
  margin: 12px;
  height: 120px;
  border-radius: 10px;
  border: 1px solid var(--line);
}
.preview-controls {
  border-bottom: 1px solid var(--line);
}
.stage {
  flex: 1;
  overflow: hidden;
  padding: 8px;
  background: var(--sunken);
  min-height: 180px;
}
.inert-frame {
  box-sizing: content-box;
  max-width: none;
  flex: none;
  display: block;
  border: 1px solid var(--line);
  border-radius: 6px;
  background: #fff;
  transform-origin: top left;
}
.cmp-cell {
  flex: 1;
  min-width: 0;
  overflow: hidden;
}
.cmp-row {
  display: flex;
  gap: 10px;
}
.check-body {
  padding: 10px 12px;
  overflow: auto;
  flex: 1;
  font-size: 12.5px;
}
.facts-grid {
  display: grid;
  grid-template-columns: 1fr 2fr;
  gap: 4px 10px;
  margin: 0 0 12px;
}
.facts-grid dt {
  color: var(--muted);
}
.facts-grid dd {
  margin: 0;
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
.result-pre {
  white-space: pre-wrap;
  word-break: break-word;
}
</style>
