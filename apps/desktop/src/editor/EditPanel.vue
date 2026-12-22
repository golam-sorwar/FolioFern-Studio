<script setup lang="ts">
/** Settings for whatever is being changed in the document itself. */
import { computed, inject, ref, watch } from 'vue';
import type { PageKind } from '@/bindings/PageKind';
import type { Script } from '@/bindings/Script';
import type { TextAlign } from '@/bindings/TextAlign';
import type { TextFit } from '@/bindings/TextFit';
import AppIcon from '@/components/AppIcon.vue';
import ColourField from '@/components/ColourField.vue';
import NumberInput from '@/components/NumberInput.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import SliderField from '@/components/SliderField.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import { call } from '@/lib/bridge';
import { duplicate, editorKey, type EditTool } from '@/lib/editor';
import { nice } from '@/lib/fonts';
import { plural } from '@/lib/format';
import type { IconName } from '@/lib/icons';
import { aligned, spread, union, type Align } from '@/lib/objects';
import { report } from '@/lib/store';
import FontPicker from './FontPicker.vue';
import ReplacePanel from './ReplacePanel.vue';
import ScanPanel from './ScanPanel.vue';
defineEmits<{ find: []; recognise: [] }>();
const ed = inject(editorKey)!,
  { style, text } = ed;
const tools: { value: EditTool; label: string; title: string }[] = [
  { value: 'arrange', label: 'Select', title: 'Click to select, double-click text to type in it' },
  { value: 'text', label: 'Type', title: 'Click straight into text to change it' },
  { value: 'lines', label: 'Lines', title: 'Change single lines without moving anything else' },
];

// Text
const marks = [
  { key: 'bold', icon: 'bold', label: 'Bold' },
  { key: 'italic', icon: 'italic', label: 'Italic' },
  { key: 'underline', icon: 'underline', label: 'Underline' },
  { key: 'strike', icon: 'strike', label: 'Strike through' },
] as const;
const gaps = [
  { key: 'spacing', label: 'Between letters', unit: 'pt', step: 0.1, min: -20, max: 200 },
  { key: 'words', label: 'Between words', unit: 'pt', step: 0.5, min: -20, max: 200 },
  { key: 'stretch', label: 'Letter width', unit: '%', step: 1, min: 10, max: 1000 },
] as const;
const scripts: { value: Script; label: string; icon?: IconName }[] = [
  { value: 'normal', label: 'On the line' },
  { value: 'raised', label: 'Superscript', icon: 'raised' },
  { value: 'lowered', label: 'Subscript', icon: 'lowered' },
];
const aligns: { value: TextAlign; label: string; icon: IconName }[] = [
  { value: 'left', label: 'Align left', icon: 'align-left' },
  { value: 'centre', label: 'Centre', icon: 'align-centre' },
  { value: 'right', label: 'Align right', icon: 'align-right' },
  { value: 'justify', label: 'Justify', icon: 'align-justify' },
];
async function clear() {
  const b = text.value?.block,
    page = ed.current.value;
  if (!b) return;
  const at = [...ed.contents].find(([, c]) => c.blocks.includes(b))?.[0] ?? page;
  text.value?.cancel();
  await ed.edit({ op: 'delete-objects', page: at, items: [{ kind: 'text', index: b.index, area: b.area }] });
}

const layouts = [
  { value: 'keep' as const, label: 'Preserve' },
  { value: 'flexible' as const, label: 'Flexible' },
];

// Things
const things = computed(() => {
  const t = ed.things.value,
    c = t && ed.contents.get(t.page);
  if (!t || !c) return null;
  const of = (kind: string) => t.items.filter((i) => i.kind === kind).map((i) => i.index);
  const pictures = c.images.filter((i) => of('picture').includes(i.index)),
    shapes = c.shapes.filter((i) => of('shape').includes(i.index)),
    words = of('text').length;
  return { ...t, box: union(t.items.map((i) => i.area)), pictures, shapes, words };
});
const title = computed(() => {
  const t = things.value;
  if (!t) return '';
  if (t.items.length > 1) return `${t.items.length} items selected`;
  return t.words ? 'Text' : t.pictures.length ? 'Picture' : 'Shape';
});
const fields = [
  { key: 'x', label: 'Left' },
  { key: 'y', label: 'Top' },
  { key: 'w', label: 'Width' },
  { key: 'h', label: 'Height' },
] as const;
function typedIn(e: Event): number | null {
  const t = (e.target as HTMLInputElement).value.trim().replace(',', '.');
  return t && Number.isFinite(Number(t)) ? Number(t) : null;
}
function measure(key: 'x' | 'y' | 'w' | 'h', v: number | null) {
  const t = things.value;
  if (!t || v === null || Math.abs(v - t.box[key]) < 0.05 || (v < 0.5 && (key === 'w' || key === 'h'))) return;
  const to = { ...t.box, [key]: v };
  if (style.ratio && t.shapes.length < t.items.length) {
    if (key === 'w') to.h = (t.box.h * v) / t.box.w;
    if (key === 'h') to.w = (t.box.w * v) / t.box.h;
  }
  void ed.arrange({ to });
}
const lining: { how: Align; label: string; icon: IconName }[] = [
  { how: 'left', label: 'Align left edges', icon: 'edge-left' },
  { how: 'centre', label: 'Align centres', icon: 'edge-centre' },
  { how: 'right', label: 'Align right edges', icon: 'edge-right' },
  { how: 'top', label: 'Align top edges', icon: 'edge-top' },
  { how: 'middle', label: 'Align middles', icon: 'edge-middle' },
  { how: 'bottom', label: 'Align bottom edges', icon: 'edge-bottom' },
];
const locked = computed(() => {
    const t = ed.things.value;
    return !!t && t.items.some((o) => ed.isLocked(t.page, o));
  }),
  grouped = computed(() => {
    const t = ed.things.value;
    return !!t && t.items.length > 1 && ed.whole(t.page, t.items[0]!).length > 1;
  }),
  still = computed(() => ed.busy.value || locked.value);
/** One thing lines up with the page, several with each other. */
function line(how: Align) {
  const t = ed.things.value,
    p = t && ed.info.value.pages[t.page];
  if (!t || !p) return;
  const l = t.items.map((i) => i.area);
  void ed.place(aligned(l, how, l.length > 1 ? undefined : { x: 0, y: 0, w: p.width, h: p.height }));
}
function even(axis: 'x' | 'y') {
  const t = ed.things.value;
  if (t)
    void ed.place(
      spread(
        t.items.map((i) => i.area),
        axis,
      ),
    );
}
function startCrop() {
  const t = ed.things.value,
    item = t?.items[0];
  if (t && item) ed.cropping.value = { page: t.page, item, area: { ...item.area }, round: false };
}

// What the page is made of
const kinds: Partial<Record<PageKind, string>> = {
  scan: 'This page is a picture of text, so there are no words to edit yet. Recognise the text to make it searchable.',
  'scan-with-words':
    'This page is a picture with recognised words behind it. Changing those words corrects what can be searched and copied, not the picture itself.',
  outlines:
    'The letters on this page are drawn as shapes, not stored as text. They can be moved and recoloured as shapes. Recognise the text to make it searchable.',
};
const kind = computed(() => ed.contents.get(ed.current.value)?.kind),
  replacing = ref(false),
  /** Asks which languages to read before anything is recognised. */
  reading = ref(false);
watch(
  () => ed.current.value,
  () => {
    reading.value = false;
    ed.scan.value = null;
  },
);

const angle = ref<number | null>(0),
  opacity = ref(100);
async function turn(by: number | null) {
  if (by && (await ed.arrange({ angle: by }))) angle.value = 0;
}
watch(
  () => ed.things.value,
  () => {
    angle.value = 0;
    opacity.value = 100;
  },
);
async function replacePicture() {
  const t = things.value,
    im = t?.pictures[0];
  if (!t || !im) return;
  try {
    const f = (await call('pickFiles', { many: false, kinds: ['image'] }))[0];
    if (f)
      await ed.edit({ op: 'replace-image', page: t.page, object: im.index, input: 1, everyOccurrence: style.everywhere }, [
        f.handle,
      ]);
  } catch (e) {
    report(e);
  }
}
const run = computed(() => {
  const p = ed.picked.value;
  return p?.type === 'run' ? ed.contents.get(p.page)?.runs.find((r) => r.index === p.index) : undefined;
});
</script>
<template>
  <h2>Edit original</h2>
  <SegmentedControl v-model="ed.editTool.value" label="What to edit" :options="tools" />
  <div v-if="!ed.info.value.mayEdit" class="note warn">
    <AppIcon name="lock" :size="18" /><span
      >The author restricted changes to this file. Open it with the permissions password to edit it.</span
    >
  </div>
  <div v-else-if="ed.info.value.signed" class="note warn">
    <AppIcon name="signature" :size="18" /><span
      >This document is signed. Any change ends the signature, so changes are saved as a new copy.</span
    >
  </div>
  <div v-if="kind && kinds[kind]" class="note">
    <AppIcon name="info" :size="18" /><span
      >{{ kinds[kind] }}<button type="button" class="link" @click="$emit('recognise')">Recognise text</button
      ><button v-if="!ed.scan.value" type="button" class="link block" @click="reading = true">
        Turn into editable text…
      </button></span
    >
  </div>
  <ScanPanel v-if="reading || ed.scan.value" @close="((reading = false), (ed.scan.value = null))" />

  <template v-else-if="ed.editTool.value === 'text'">
    <p v-if="!text" class="muted">
      Click a paragraph to rewrite it. Its own fonts, spacing and alignment are kept, and nothing around it moves.
    </p>
    <template v-else>
      <div class="field">
        <span class="label">Font</span><FontPicker :value="text.state.look.font" @pick="text.set({ font: $event })" />
      </div>
      <div class="row">
        <div class="marks" role="group" aria-label="Style">
          <button
            v-for="m in marks"
            :key="m.key"
            type="button"
            :aria-label="m.label"
            :title="m.label"
            :aria-pressed="text.state.look[m.key]"
            @pointerdown.prevent
            @click="text.set({ [m.key]: !text.state.look[m.key] })"
          >
            <AppIcon :name="m.icon" :size="18" />
          </button>
        </div>
        <NumberInput
          class="size"
          label="Text size"
          :model-value="Math.round(text.state.look.size * 100) / 100"
          unit="pt"
          :min="1"
          :max="1000"
          @update:model-value="$event && $event >= 1 && text.set({ size: $event })"
        />
      </div>
      <SegmentedControl
        :model-value="text.state.align"
        label="Alignment"
        :options="aligns"
        @update:model-value="text.shape({ align: $event })"
      />
      <ColourField
        :model-value="text.state.look.colour || '#000000'"
        label="Colour"
        @update:model-value="text.set({ colour: $event })"
      />
      <label class="field"
        ><span class="label">Line spacing</span
        ><NumberInput
          :model-value="text.state.leading"
          unit="pt"
          :min="1"
          :max="1000"
          :step="0.5"
          @update:model-value="$event && $event >= 1 && text.shape({ leading: $event })"
      /></label>
      <details class="more">
        <summary>Spacing and position</summary>
        <div class="two">
          <label v-for="f in gaps" :key="f.key" class="field"
            ><span class="label">{{ f.label }}</span
            ><NumberInput
              :model-value="text.state.look[f.key]"
              :unit="f.unit"
              :step="f.step"
              :min="f.min"
              :max="f.max"
              @update:model-value="$event !== null && text.set({ [f.key]: $event })"
          /></label>
        </div>
        <SegmentedControl
          :model-value="text.state.look.script"
          label="Position"
          :options="scripts"
          @update:model-value="text.set({ script: $event })"
        />
      </details>
      <label class="field"
        ><span class="label">When it gets too long</span
        ><select
          class="input"
          :value="text.state.fit"
          @change="text.shape({ fit: ($event.target as HTMLSelectElement).value as TextFit })"
        >
          <option value="wrap">Continue on a new line</option>
          <option value="hyphenate">Continue on a new line and split long words</option>
          <option value="extend">Make the box wider</option>
          <option value="tighten">Tighten the letters slightly</option>
          <option value="shrink">Make the text smaller</option>
        </select></label
      >
      <ul class="fonts" aria-label="Fonts in this paragraph">
        <li v-for="f in text.block.fonts" :key="f.name">
          {{ nice(f.name) }}
          <span class="muted">{{
            f.embedded ? (f.subset ? 'in the file, only the characters used' : 'in the file, complete') : 'not in the file'
          }}</span>
        </li>
      </ul>
      <p class="hint">Changes the selected words. Without a selection it counts for what you type next.</p>
      <div class="two">
        <button type="button" class="btn" @click="text.cancel()">Cancel</button
        ><button type="button" class="btn primary" :disabled="ed.busy.value" title="Ctrl+Enter" @click="text.apply()">
          Apply
        </button>
      </div>
      <button type="button" class="link start" :disabled="ed.busy.value" @click="clear">Delete this paragraph</button>
    </template>
    <hr class="rule" />
    <div class="field">
      <span class="label">Layout</span>
      <SegmentedControl
        :model-value="style.push ? 'flexible' : 'keep'"
        label="Layout"
        :options="layouts"
        @update:model-value="style.push = $event === 'flexible'"
      />
      <p class="hint">
        {{
          style.push
            ? 'When text grows, what follows in the same column moves down.'
            : 'Everything around the text stays exactly where it is. You’re told when longer text meets it.'
        }}
      </p>
    </div>
    <ToggleSwitch
      v-model="style.substitute"
      label="Use a similar font without asking"
      hint="Only for characters that neither the document nor this computer has in the right font"
    />
  </template>

  <template v-else-if="ed.editTool.value === 'arrange'">
    <div class="two">
      <button
        type="button"
        class="btn"
        :aria-pressed="style.snap"
        title="Hold Alt to move freely"
        @click="style.snap = !style.snap"
      >
        Snap to things</button
      ><button type="button" class="btn" :aria-pressed="style.rulers" @click="style.rulers = !style.rulers">
        <AppIcon name="ruler" :size="18" />Rulers
      </button>
    </div>
    <p v-if="!things" class="muted">
      Click text, a picture or a shape to select it. Double-click text to type in it. Hold Shift to add more, or drag a box around
      them.
    </p>
    <template v-else>
      <h3>{{ title }}</h3>
      <div class="two">
        <label v-for="f in fields" :key="f.key" class="field"
          ><span class="label">{{ f.label }}</span
          ><NumberInput
            :model-value="Math.round(things.box[f.key] * 10) / 10"
            unit="pt"
            :step="1"
            :disabled="still"
            @change="measure(f.key, typedIn($event))"
            @focusout="measure(f.key, typedIn($event))"
        /></label>
      </div>
      <div v-if="locked" class="note">
        <AppIcon name="lock" :size="18" /><span>Locked, so it can’t be moved by accident.</span>
      </div>
      <div class="marks" role="group" :aria-label="things.items.length > 1 ? 'Align with each other' : 'Align on the page'">
        <button
          v-for="a in lining"
          :key="a.how"
          type="button"
          :aria-label="a.label"
          :title="things.items.length > 1 ? a.label : `${a.label} with the page`"
          :disabled="still"
          @click="line(a.how)"
        >
          <AppIcon :name="a.icon" :size="18" />
        </button>
      </div>
      <div v-if="things.items.length > 2" class="two">
        <button type="button" class="btn" :disabled="still" @click="even('x')">
          <AppIcon name="spread-x" :size="18" />Space across</button
        ><button type="button" class="btn" :disabled="still" @click="even('y')">
          <AppIcon name="spread-y" :size="18" />Space down
        </button>
      </div>
      <div class="two">
        <button v-if="things.items.length > 1" type="button" class="btn" :aria-pressed="grouped" @click="ed.group(!grouped)">
          <AppIcon name="group" :size="18" />{{ grouped ? 'Ungroup' : 'Group' }}</button
        ><button type="button" class="btn" :aria-pressed="locked" @click="ed.lock(!locked)">
          <AppIcon :name="locked ? 'unlock' : 'lock'" :size="18" />{{ locked ? 'Unlock' : 'Lock' }}
        </button>
      </div>
      <button
        v-if="things.words > 1 && things.words === things.items.length"
        type="button"
        class="btn"
        title="Text moves from each box to the next as it grows or shrinks"
        :disabled="ed.busy.value"
        @click="ed.link()"
      >
        <AppIcon name="link" :size="18" />Edit as one text
      </button>
      <ToggleSwitch v-if="things.shapes.length < things.items.length" v-model="style.ratio" label="Keep proportions" />
      <div class="row">
        <div class="marks grow" role="group" aria-label="Turn and flip">
          <button type="button" aria-label="Turn left" title="Turn left" :disabled="still" @click="turn(-90)">
            <AppIcon name="rotate-left" :size="18" /></button
          ><button type="button" aria-label="Turn right" title="Turn right" :disabled="still" @click="turn(90)">
            <AppIcon name="rotate" :size="18" /></button
          ><button
            type="button"
            aria-label="Flip sideways"
            title="Flip sideways"
            :disabled="still"
            @click="ed.arrange({ flipH: true })"
          >
            <AppIcon name="flip-h" :size="18" /></button
          ><button
            type="button"
            aria-label="Flip upside down"
            title="Flip upside down"
            :disabled="still"
            @click="ed.arrange({ flipV: true })"
          >
            <AppIcon name="flip-v" :size="18" />
          </button>
        </div>
      </div>
      <form class="row" @submit.prevent="turn(angle)">
        <NumberInput v-model="angle" class="grow" label="Turn by" unit="°" :min="-360" :max="360" /><button
          type="submit"
          class="btn"
          :disabled="!angle || still"
        >
          Turn
        </button>
      </form>
      <div class="two">
        <button type="button" class="btn" :disabled="still" @click="ed.arrange({ order: 'front' })">
          <AppIcon name="front" :size="18" />To front</button
        ><button type="button" class="btn" :disabled="still" @click="ed.arrange({ order: 'back' })">
          <AppIcon name="back" :size="18" />To back</button
        ><button type="button" class="btn" :disabled="still" title="Ctrl+D" @click="duplicate(ed)">
          <AppIcon name="copy" :size="18" />Duplicate</button
        ><button type="button" class="btn" :disabled="still" @click="ed.removeThings()">
          <AppIcon name="trash" :size="16" />Delete
        </button>
      </div>
      <template v-if="things.shapes.length && things.shapes.length === things.items.length">
        <ColourField
          :model-value="things.shapes[0]!.fill ?? '#ffffff'"
          label="Fill"
          @update:model-value="ed.arrange({ fill: $event })"
        />
        <ColourField
          :model-value="things.shapes[0]!.stroke ?? '#000000'"
          label="Line colour"
          @update:model-value="ed.arrange({ stroke: $event })"
        />
        <label v-if="things.shapes.some((s) => s.stroke)" class="field"
          ><span class="label">Line width</span
          ><NumberInput
            :model-value="Math.round(things.shapes[0]!.width * 100) / 100"
            unit="pt"
            :min="0"
            :max="200"
            :step="0.5"
            @change="ed.arrange({ width: typedIn($event) ?? 0 })"
        /></label>
      </template>
      <SliderField
        v-if="!things.words"
        v-model="opacity"
        label="Opacity"
        unit="%"
        :rest="100"
        @change="ed.arrange({ opacity: opacity / 100 })"
      />
      <template v-if="things.items.length === 1 && things.pictures[0]">
        <hr class="rule" />
        <template v-if="ed.cropping.value">
          <p class="muted">Drag the edges to choose what stays visible.</p>
          <ToggleSwitch v-model="ed.cropping.value.round" label="Cut to an ellipse" />
          <div class="two">
            <button type="button" class="btn" @click="ed.cropping.value = null">Cancel</button
            ><button type="button" class="btn primary" :disabled="ed.busy.value" @click="ed.crop()">Crop</button>
          </div>
          <p class="hint">The hidden part stays in the file. To remove something for good, use Redact.</p>
        </template>
        <div v-else class="two">
          <button type="button" class="btn" :disabled="still" @click="startCrop"><AppIcon name="crop" :size="18" />Crop…</button
          ><button v-if="things.pictures[0].cropped" type="button" class="btn" :disabled="still" @click="ed.crop(true)">
            Show all of it
          </button>
        </div>
        <p class="muted num">{{ things.pictures[0].width }} × {{ things.pictures[0].height }} pixels</p>
        <ToggleSwitch v-if="things.pictures[0].shared" v-model="style.everywhere" label="Replace everywhere it appears" />
        <button type="button" class="btn" :disabled="ed.busy.value" @click="replacePicture">Replace picture…</button>
      </template>
    </template>
  </template>

  <template v-else>
    <p v-if="!run" class="muted">
      Click a line to change it exactly where it stands. Nothing around it moves. Best for forms, labels and tables.
    </p>
    <template v-else>
      <dl>
        <dt>Font</dt>
        <dd>{{ run.font }}</dd>
        <dt>Size</dt>
        <dd class="num">{{ Math.round(run.size * 10) / 10 }} pt</dd>
      </dl>
      <div v-if="run.blocked && !style.substitute" class="note warn">
        <AppIcon name="warning" :size="18" /><span
          >This text can’t use its own font ({{ run.blocked }}). Allow a similar font to change it.</span
        >
      </div>
      <p v-else class="muted">Press Enter to apply or Escape to cancel.</p>
    </template>
    <ToggleSwitch
      v-model="style.substitute"
      label="Allow a similar font"
      hint="Used only for characters the original font lacks"
    />
    <ToggleSwitch v-model="style.fit" label="Keep the line width" hint="Tightens longer text slightly" />
  </template>
  <button v-if="!replacing" type="button" class="link start" @click="replacing = true">Find and replace…</button>
  <ReplacePanel v-else @close="replacing = false" @files="$emit('find')" />
  <p v-if="ed.things.value" class="hint" role="status">{{ plural(ed.things.value.items.length, 'item') }} selected</p>
</template>
<style scoped>
.link.block {
  display: block;
  margin-top: 4px;
}
.row {
  display: flex;
  gap: 8px;
  align-items: center;
}
.size {
  flex: 1 1 84px;
  min-width: 0;
}
.marks {
  display: flex;
  gap: 2px;
  padding: 3px;
  border-radius: var(--r);
  background: var(--sunken);
}
.marks button {
  flex: 1;
  min-width: 32px;
  height: 30px;
  display: grid;
  place-items: center;
  border-radius: 7px;
}
.marks button:hover:not(:disabled) {
  background: var(--panel);
}
.marks [aria-pressed='true'] {
  background: var(--panel);
  color: var(--action);
  box-shadow: var(--shadow-1);
}
.two {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}
.fonts {
  list-style: none;
  margin: 0;
  padding: 0;
  font-size: 13px;
}
.start {
  justify-self: start;
}
dl {
  display: grid;
  grid-template-columns: max-content minmax(0, 1fr);
  gap: 6px 14px;
  font-size: 13px;
}
dt {
  color: var(--muted);
}
dd {
  overflow-wrap: anywhere;
}
</style>
