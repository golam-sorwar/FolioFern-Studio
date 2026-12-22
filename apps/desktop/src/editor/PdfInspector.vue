<script setup lang="ts">
import { computed, inject, ref, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { FieldKind } from '@/bindings/FieldKind';
import type { Operation } from '@/bindings/Operation';
import type { Point } from '@/bindings/Point';
import AppIcon from '@/components/AppIcon.vue';
import ColourField from '@/components/ColourField.vue';
import NumberInput from '@/components/NumberInput.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import SliderField from '@/components/SliderField.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import { call } from '@/lib/bridge';
import { exportOnce } from '@/lib/candidate';
import { editorKey, moved, ranges, type AddTool, type NoteTool } from '@/lib/editor';
import { bytes, explain, fromPt, plural, stem } from '@/lib/format';
import type { IconName } from '@/lib/icons';
import { openTool, report, settings } from '@/lib/store';
import SignaturePad from './SignaturePad.vue';
const ed = inject(editorKey)!,
  { mode, style, info } = ed;
const target = computed(() => {
  const p = ed.picked.value,
    c = p && ed.contents.get(p.page);
  if (!p || !c) return null;
  return p.type === 'run'
    ? { type: 'run' as const, page: p.page, run: c.runs.find((r) => r.index === p.index) }
    : p.type === 'image'
      ? { type: 'image' as const, page: p.page, image: c.images.find((r) => r.index === p.index) }
      : { type: 'annotation' as const, page: p.page, note: c.annotations.find((r) => r.index === p.index) };
});
async function picture(): Promise<string | null> {
  const f = (await call('pickFiles', { many: false, kinds: ['image'] }))[0];
  return f?.handle ?? null;
}

// Edit original
async function replacePicture() {
  const t = target.value;
  if (t?.type !== 'image' || !t.image) return;
  const h = await picture();
  if (h)
    await ed.edit({ op: 'replace-image', page: t.page, object: t.image.index, input: 1, everyOccurrence: style.everywhere }, [h]);
}
const removePicture = () => {
  const t = target.value;
  if (t?.type === 'image' && t.image) void ed.edit({ op: 'delete-image', page: t.page, object: t.image.index });
};

// Add content
const adds: { id: AddTool; label: string; icon: IconName }[] = [
  { id: 'text', label: 'Text', icon: 'text' },
  { id: 'picture', label: 'Picture', icon: 'image' },
  { id: 'signature', label: 'Signature', icon: 'signature' },
  { id: 'link', label: 'Link', icon: 'link' },
  { id: 'rectangle', label: 'Box', icon: 'rect' },
  { id: 'ellipse', label: 'Ellipse', icon: 'ellipse' },
  { id: 'line', label: 'Line', icon: 'line' },
  { id: 'arrow', label: 'Arrow', icon: 'arrow' },
];
const pad = ref(false),
  signature = ref<{ points: Point[]; breaks: number[] } | null>(null),
  link = ref(''),
  help: Partial<Record<AddTool, string>> = {
    text: 'Click the page, or drag a box for the text to wrap in.',
    picture: 'Drag a box where the picture should go.',
    signature: 'Drag a box where your signature should go.',
    link: 'Drag over the words or picture to make clickable.',
    line: 'Drag from one end to the other.',
    arrow: 'Drag from the tail to the point.',
  };
function placed(points: Point[], a: Area): Point[] {
  const xs = points.map((p) => p.x),
    ys = points.map((p) => p.y),
    x = Math.min(...xs),
    y = Math.min(...ys),
    w = Math.max(1, Math.max(...xs) - x),
    h = Math.max(1, Math.max(...ys) - y),
    k = Math.min(a.w / w, a.h / h);
  return points.map((p) => ({ x: a.x + (a.w - w * k) / 2 + (p.x - x) * k, y: a.y + (a.h - h * k) / 2 + (p.y - y) * k }));
}
async function add() {
  const d = ed.draft.value,
    t = ed.addTool.value;
  if (!d) return;
  const { page, area } = d,
    corners = [
      { x: area.x, y: area.y },
      { x: area.x + area.w, y: area.y + area.h },
    ];
  if (t === 'text') {
    if (await ed.edit({ op: 'add-text', page, area, text: style.text, size: style.size, colour: style.colour, bold: style.bold }))
      style.text = '';
  } else if (t === 'picture') {
    const h = await picture();
    if (h) await ed.edit({ op: 'add-image', page, area, input: 1, opacity: style.opacity }, [h]);
  } else if (t === 'signature') {
    const s = signature.value;
    if (!s) {
      pad.value = true;
      return;
    }
    await ed.edit({
      op: 'add-shape',
      page,
      kind: 'polyline',
      points: placed(s.points, area),
      breaks: s.breaks,
      stroke: '#16325c',
      width: Math.max(0.8, area.h / 60),
    });
  } else if (t === 'link') {
    const v = link.value.trim(),
      n = /^\d+$/.test(v) ? Number(v) : 0;
    if (
      await ed.edit({
        op: 'add-link',
        page,
        area,
        ...(n ? { toPage: n - 1 } : { url: /^[a-z]+:/i.test(v) ? v : `https://${v}` }),
      })
    )
      link.value = '';
  } else
    await ed.edit({
      op: 'add-shape',
      page,
      kind: t,
      points: d.points.length ? d.points : corners,
      stroke: style.colour,
      width: style.width,
      fill: (t === 'rectangle' || t === 'ellipse') && style.fill ? style.fill : undefined,
      opacity: style.opacity,
    });
}
const linkBad = computed(() => {
  const v = link.value.trim();
  return !v
    ? 'Enter a web address or page number'
    : /^\d+$/.test(v) && (Number(v) < 1 || Number(v) > info.value.pages.length)
      ? `This document has ${plural(info.value.pages.length, 'page')}`
      : '';
});

// Comments
const notes: { id: NoteTool; label: string; icon: IconName }[] = [
  { id: 'highlight', label: 'Highlight', icon: 'highlight' },
  { id: 'underline', label: 'Underline', icon: 'underline' },
  { id: 'strike-out', label: 'Strike out', icon: 'strike' },
  { id: 'note', label: 'Note', icon: 'note' },
  { id: 'free-text', label: 'Text box', icon: 'text' },
  { id: 'ink', label: 'Draw', icon: 'ink' },
  { id: 'select', label: 'Select', icon: 'cursor' },
];
const comment = ref(''),
  marking = computed(() => ['highlight', 'underline', 'strike-out', 'squiggly'].includes(ed.noteTool.value));
const canNote = computed(() =>
  marking.value ? !!ed.selected.value : !!ed.draft.value && (ed.noteTool.value !== 'free-text' || !!style.text.trim()),
);
async function annotate() {
  const kind = ed.noteTool.value;
  if (kind === 'select') return;
  const s = ed.selected.value,
    d = ed.draft.value,
    page = marking.value ? s?.page : d?.page;
  if (page === undefined) return;
  if (
    await ed.edit({
      op: 'annotate',
      page,
      kind,
      areas: marking.value ? s!.areas : [d!.area],
      points: kind === 'ink' ? d!.points : [],
      colour: style.mark,
      contents: kind === 'free-text' ? style.text : comment.value,
      author: ed.author(),
    })
  ) {
    comment.value = '';
    style.text = '';
  }
}
const reply = ref('');
watch(target, (t) => {
  reply.value = t?.type === 'annotation' ? (t.note?.contents ?? '') : '';
});
const editNote = () => {
  const t = target.value;
  if (t?.type === 'annotation' && t.note)
    void ed.edit({ op: 'edit-annotation', page: t.page, index: t.note.index, contents: reply.value });
};
const removeNote = () => {
  const t = target.value;
  if (t?.type === 'annotation' && t.note) void ed.edit({ op: 'delete-annotation', page: t.page, index: t.note.index });
};

// Forms
const changed = computed(() => Object.keys(ed.entries).length);
const fill = () => void ed.applyEntries();
const field = ref({ name: '', options: '', required: false, tooltip: '' }),
  kinds: { value: FieldKind; label: string }[] = [
    { value: 'text', label: 'Text' },
    { value: 'multiline', label: 'Long text' },
    { value: 'checkbox', label: 'Tick box' },
    { value: 'dropdown', label: 'List' },
  ];
async function addField() {
  const d = ed.draft.value,
    k = ed.formTool.value;
  if (!d || k === 'fill') return;
  if (
    await ed.edit({
      op: 'add-field',
      page: d.page,
      area: d.area,
      kind: k,
      name: field.value.name.trim(),
      options: field.value.options
        .split('\n')
        .map((x) => x.trim())
        .filter(Boolean),
      required: field.value.required,
      tooltip: field.value.tooltip.trim() || field.value.name.trim(),
    })
  )
    field.value = { name: '', options: '', required: false, tooltip: '' };
}

// Redaction
const secret = ref(''),
  looking = ref(false),
  dpi = ref(200);
async function findSecret() {
  if (!secret.value.trim()) return;
  looking.value = true;
  try {
    const hits = await call('search', { session: ed.id, text: secret.value, matchCase: false, wholeWord: false });
    ed.marks.value = [...ed.marks.value, ...hits.flatMap((h) => h.areas.map((area) => ({ page: h.page, area })))];
    found.value = hits.length;
    if (hits.length && !ed.secrets.value.includes(secret.value.trim()))
      ed.secrets.value = [...ed.secrets.value, secret.value.trim()];
  } catch (e) {
    report(e);
  } finally {
    looking.value = false;
  }
}
const found = ref(-1);
function unmark() {
  ed.marks.value = [];
  ed.secrets.value = [];
}
watch(secret, () => {
  found.value = -1;
});
async function redact() {
  if (
    await ed.edit({
      op: 'redact',
      marks: ed.marks.value,
      dpi: dpi.value,
      colour: '#000000',
      mustNotContain: ed.secrets.value,
    })
  ) {
    unmark();
    secret.value = '';
  }
}

// Pages
const list = computed(() => ranges(ed.chosen.value)),
  some = computed(() => ed.chosen.value.size),
  all = computed(() => info.value.pages.length);
const act = (op: Operation) => void ed.edit(op);
const after = computed(() => (some.value ? Math.max(...ed.chosen.value) + 1 : all.value));
async function insertFile() {
  try {
    const f = (await call('pickFiles', { many: false, kinds: ['pdf'] }))[0];
    if (f?.handle) await ed.edit({ op: 'insert-from', input: 1, pages: 'all', after: after.value }, [f.handle]);
  } catch (e) {
    report(e);
  }
}
async function extract() {
  const pages = list.value;
  if (await ed.settle()) await exportOnce(ed.id, [{ op: 'keep-pages', pages }], `${stem(ed.tab.file.name)}-pages.pdf`);
}
const toStart = () => act({ op: 'reorder-pages', order: moved(all.value, ed.chosen.value, 0) }),
  toEnd = () => act({ op: 'reorder-pages', order: moved(all.value, ed.chosen.value, all.value) });

// Details
const page = computed(() => info.value.pages[ed.current.value]);
const checks = computed(() => {
  const i = info.value;
  return [
    [!!i.title, 'Has a title', 'Add a title so readers and screen readers can name the document'],
    [!!i.language, 'Has a language', 'Set the language so text is read aloud correctly'],
    [i.tagged, 'Has reading structure (tags)', 'Not tagged. Reading order can’t be guaranteed, and this app doesn’t add tags'],
    [i.pages.length < 10 || i.outline.length > 0, 'Has bookmarks', 'Add bookmarks to help people move around a long document'],
  ] as [boolean, string, string][];
});
/** Other tools read the document as it is now, unsaved changes included. */
const openWith = async (tool: string) => {
  if (!(await ed.settle())) return;
  openTool(tool, [
    { handle: ed.id, revision: '', name: ed.tab.file.name, bytes: ed.tab.session.bytes, info: ed.tab.session.info, error: null },
  ]);
};
</script>
<template>
  <aside class="inspector scroll stack" aria-label="Inspector">
    <div v-if="ed.failure.value" class="note bad" role="alert">
      <AppIcon name="warning" :size="18" />
      <div>
        <strong>{{ explain(ed.failure.value).title }}</strong><br />{{ explain(ed.failure.value).next }}
      </div>
    </div>

    <template v-if="mode === 'view'">
      <h2 class="clip selectable" :title="info.title ?? ed.tab.title">{{ info.title || ed.tab.title }}</h2>
      <div v-if="info.signed" class="note warn">
        <AppIcon name="info" :size="18" />This document has been signed. Changes must be saved as a new copy, which will no longer
        be signed.
      </div>
      <div v-if="info.scripts" class="note">
        <AppIcon name="shield" :size="18" />{{ plural(info.scripts, 'script') }} in this document
        {{ info.scripts === 1 ? 'is' : 'are' }} never run.
      </div>
      <dl>
        <template v-if="info.author"
          ><dt>Author</dt>
          <dd class="selectable">{{ info.author }}</dd></template
        >
        <dt>Pages</dt>
        <dd class="num">{{ info.pages.length }}</dd>
        <template v-if="page"
          ><dt>Page size</dt>
          <dd class="num">
            {{ fromPt(page.width, settings.units) }} × {{ fromPt(page.height, settings.units) }} {{ settings.units }}
          </dd></template
        >
        <dt>File size</dt>
        <dd class="num">{{ bytes(ed.tab.session.bytes) }}</dd>
        <dt>PDF version</dt>
        <dd class="num">{{ info.version }}</dd>
        <dt>Security</dt>
        <dd>{{ info.encrypted ? 'Password protected' : 'None' }}</dd>
        <template v-if="info.fonts.length"
          ><dt>Fonts</dt>
          <dd class="selectable">{{ info.fonts.join(', ') }}</dd></template
        ><template v-if="info.attachments.length"
          ><dt>Attachments</dt>
          <dd class="selectable">{{ info.attachments.join(', ') }}</dd></template
        >
      </dl>
      <hr class="rule" />
      <h3>Accessibility</h3>
      <ul class="checks">
        <li v-for="[ok, good, bad] in checks" :key="good" :class="{ ok }">
          <AppIcon :name="ok ? 'check' : 'info'" :size="16" /><span>{{ ok ? good : bad }}</span>
        </li>
      </ul>
      <p class="hint">Automatic checks only. They don’t replace testing with assistive technology.</p>
      <hr class="rule" />
      <h3>Use this document in</h3>
      <div class="tiles">
        <button
          v-for="[id, name, icon] in [
            ['compress-pdf', 'Compress', 'compress'],
            ['protect', 'Protect', 'lock'],
            ['number-pages', 'Number', 'hash'],
            ['pdf-to-word', 'To Word', 'doc'],
            ['pdf-details', 'Details', 'info'],
            ['ocr', 'Recognise', 'scan-text'],
            ['check', 'Check', 'checklist'],
            ['sign', 'Sign', 'signature'],
            ['page-labels', 'Labels', 'page'],
          ] as [string, string, IconName][]"
          :key="id"
          type="button"
          @click="openWith(id)"
        >
          <AppIcon :name="icon" />{{ name }}
        </button>
      </div>
    </template>

    <template v-else-if="mode === 'edit'">
      <h2>Edit original</h2>
      <p v-if="!target" class="muted">
        Click outlined text to rewrite it, or a picture to replace it. Changes are made to the document itself, not drawn on top.
      </p>
      <template v-if="target?.type === 'run' && target.run">
        <dl>
          <dt>Font</dt>
          <dd>{{ target.run.font }}</dd>
          <dt>Size</dt>
          <dd class="num">{{ Math.round(target.run.size * 10) / 10 }} pt</dd>
        </dl>
        <div v-if="target.run.blocked && !style.substitute" class="note warn">
          <AppIcon name="warning" :size="18" /><span
            >This text can’t use its own font ({{ target.run.blocked }}). Allow a similar font to change it.</span
          >
        </div>
        <p v-else class="muted">Press Enter to apply or Escape to cancel.</p>
      </template>
      <ToggleSwitch
        v-if="target?.type !== 'image'"
        v-model="style.substitute"
        label="Allow a similar font"
        hint="Used only for characters the original font lacks"
      />
      <ToggleSwitch
        v-if="target?.type !== 'image'"
        v-model="style.fit"
        label="Keep the line width"
        hint="Tightens longer text slightly"
      />
      <template v-if="target?.type === 'image' && target.image">
        <dl>
          <dt>Pixels</dt>
          <dd class="num">{{ target.image.width }} × {{ target.image.height }}</dd>
        </dl>
        <ToggleSwitch v-if="target.image.shared" v-model="style.everywhere" label="Replace everywhere it appears" />
        <button type="button" class="btn primary" :disabled="ed.busy.value" @click="replacePicture">Replace picture…</button
        ><button type="button" class="btn" :disabled="ed.busy.value" @click="removePicture">
          <AppIcon name="trash" :size="16" />Delete picture
        </button>
      </template>
      <button type="button" class="link start" @click="openWith('find-replace')">Find and replace throughout</button>
    </template>

    <template v-else-if="mode === 'add'">
      <h2>Add content</h2>
      <div class="tiles">
        <button
          v-for="t in adds"
          :key="t.id"
          type="button"
          :aria-pressed="ed.addTool.value === t.id"
          @click="ed.addTool.value = t.id"
        >
          <AppIcon :name="t.icon" />{{ t.label }}
        </button>
      </div>
      <p class="muted">{{ help[ed.addTool.value] ?? 'Drag on the page to draw.' }}</p>
      <template v-if="ed.addTool.value === 'text'"
        ><label class="field"
          ><span class="label">Text</span><textarea v-model="style.text" class="input" rows="4" placeholder="Type here" /></label
        ><label class="field"
          ><span class="label">Size</span
          ><NumberInput
            :model-value="style.size"
            unit="pt"
            :min="4"
            :max="400"
            @update:model-value="style.size = $event || 12" /></label
        ><ToggleSwitch v-model="style.bold" label="Bold"
      /></template>
      <template v-if="ed.addTool.value === 'link'"
        ><label class="field"
          ><span class="label">Web address or page number</span
          ><input v-model="link" class="input" placeholder="example.org or 4" spellcheck="false" /></label
      ></template>
      <template v-if="ed.addTool.value === 'signature'"
        ><button type="button" class="btn" @click="pad = true">
          <AppIcon name="signature" :size="18" />{{ signature ? 'Draw again' : 'Draw signature' }}
        </button></template
      >
      <div v-if="!['picture', 'signature', 'link'].includes(ed.addTool.value)" class="field">
        <span class="label">Colour</span><ColourField v-model="style.colour" label="Colour" />
      </div>
      <template v-if="['rectangle', 'ellipse', 'line', 'arrow'].includes(ed.addTool.value)"
        ><SliderField v-model="style.width" label="Line width" :min="0.5" :max="20" :step="0.5" unit=" pt"
      /></template>
      <template v-if="['rectangle', 'ellipse'].includes(ed.addTool.value)"
        ><ToggleSwitch
          :model-value="!!style.fill"
          label="Fill"
          @update:model-value="style.fill = $event ? '#e3f0ea' : ''" /><ColourField
          v-if="style.fill"
          v-model="style.fill"
          label="Fill colour"
      /></template>
      <SliderField
        v-if="['picture', 'rectangle', 'ellipse', 'line', 'arrow'].includes(ed.addTool.value)"
        :model-value="Math.round(style.opacity * 100)"
        label="Strength"
        :min="5"
        unit="%"
        @update:model-value="style.opacity = $event / 100"
      />
      <button
        type="button"
        class="btn primary"
        :disabled="
          ed.busy.value ||
          !ed.draft.value ||
          (ed.addTool.value === 'text' && !style.text.trim()) ||
          (ed.addTool.value === 'link' && !!linkBad)
        "
        @click="add"
      >
        {{ ed.addTool.value === 'picture' ? 'Choose picture…' : 'Add to page' }}
      </button>
    </template>

    <template v-else-if="mode === 'annotate'">
      <h2>Highlight and comment</h2>
      <div class="tiles">
        <button
          v-for="t in notes"
          :key="t.id"
          type="button"
          :aria-pressed="ed.noteTool.value === t.id"
          @click="
            ed.noteTool.value = t.id;
            ed.picked.value = null;
          "
        >
          <AppIcon :name="t.icon" />{{ t.label }}
        </button>
      </div>
      <template v-if="target?.type === 'annotation' && target.note"
        ><dl>
          <dt>Type</dt>
          <dd>{{ target.note.kind }}</dd>
          <template v-if="target.note.author"
            ><dt>From</dt>
            <dd class="selectable">{{ target.note.author }}</dd></template
          >
        </dl>
        <label class="field"><span class="label">Comment</span><textarea v-model="reply" class="input" rows="4" /></label
        ><button type="button" class="btn primary" :disabled="ed.busy.value || reply === target.note.contents" @click="editNote">
          Update comment</button
        ><button type="button" class="btn" :disabled="ed.busy.value" @click="removeNote">
          <AppIcon name="trash" :size="16" />Delete comment
        </button></template
      >
      <template v-else-if="ed.noteTool.value !== 'select'">
        <p class="muted">
          {{
            marking
              ? 'Select words on the page.'
              : ed.noteTool.value === 'note'
                ? 'Click where the note belongs.'
                : ed.noteTool.value === 'ink'
                  ? 'Draw on the page. You can lift the pen and continue.'
                  : 'Drag a box for the text.'
          }}
        </p>
        <div class="field"><span class="label">Colour</span><ColourField v-model="style.mark" label="Colour" /></div>
        <label v-if="ed.noteTool.value === 'free-text'" class="field"
          ><span class="label">Text</span><textarea v-model="style.text" class="input" rows="3" />
        </label>
        <label v-else class="field"
          ><span class="label">Comment, optional</span><textarea v-model="comment" class="input" rows="3" />
        </label>
        <button type="button" class="btn primary" :disabled="ed.busy.value || !canNote" @click="annotate">Add</button>
        <p class="hint">New comments are signed “{{ ed.author() }}”. You can change this in Settings.</p>
      </template>
      <p v-else class="muted">Click a comment to read, change or delete it.</p>
    </template>

    <template v-else-if="mode === 'form'">
      <h2>Form</h2>
      <SegmentedControl
        :model-value="ed.formTool.value === 'fill' ? 'fill' : 'build'"
        label="Form task"
        :options="[
          { value: 'fill', label: 'Fill in' },
          { value: 'build', label: 'Add fields' },
        ]"
        @update:model-value="ed.formTool.value = $event === 'fill' ? 'fill' : 'text'"
      />
      <template v-if="ed.formTool.value === 'fill'"
        ><p class="muted">
          {{
            info.formFields
              ? `${plural(info.formFields, 'field')} in this document. Type directly on the page.`
              : 'This document has no form fields. Use Add fields to create some, or Add content to type on the page.'
          }}
        </p>
        <div v-if="info.xfa" class="note warn">
          <AppIcon name="warning" :size="18" />This form also uses a dynamic format that can’t be filled safely here.
        </div>
        <button type="button" class="btn primary" :disabled="ed.busy.value || !changed" @click="fill">
          Apply {{ changed ? plural(changed, 'entry', 'entries') : 'entries' }}</button
        ><button
          v-if="info.formFields"
          type="button"
          class="btn"
          :disabled="ed.busy.value || !!changed"
          @click="act({ op: 'flatten', annotations: false, forms: true })"
        >
          Make entries permanent
        </button></template
      >
      <template v-else
        ><SegmentedControl
          :model-value="ed.formTool.value"
          label="Field type"
          :options="kinds"
          @update:model-value="ed.formTool.value = $event as FieldKind"
        />
        <p class="muted">Drag on the page where the field should go.</p>
        <label class="field"
          ><span class="label">Name</span><input v-model="field.name" class="input" placeholder="For example full-name" /></label
        ><label class="field"
          ><span class="label">Description for screen readers</span
          ><input v-model="field.tooltip" class="input" placeholder="For example Full name" /></label
        ><label v-if="ed.formTool.value === 'dropdown'" class="field"
          ><span class="label">Choices, one per line</span><textarea v-model="field.options" class="input" rows="4" /></label
        ><ToggleSwitch v-model="field.required" label="Required" /><button
          type="button"
          class="btn primary"
          :disabled="ed.busy.value || !ed.draft.value || !field.name.trim()"
          @click="addField"
        >
          Add field
        </button></template
      >
    </template>

    <template v-else-if="mode === 'redact'">
      <h2>Redact</h2>
      <p class="muted">Drag over anything that must be removed, or find it by its text.</p>
      <form class="row" @submit.prevent="findSecret">
        <input v-model="secret" class="input" aria-label="Text to remove" placeholder="Name, number or phrase" /><button
          type="submit"
          class="btn"
          :disabled="looking || !secret.trim()"
        >
          Mark
        </button>
      </form>
      <p v-if="found >= 0" class="hint" role="status">
        {{
          found
            ? `${plural(found, 'match', 'matches')} marked. The result is checked to make sure this text is gone.`
            : 'No match. Scanned pages need Recognise text first, or mark them by hand.'
        }}
      </p>
      <div class="row">
        <strong class="grow">{{ plural(ed.marks.value.length, 'area') }} marked</strong
        ><button v-if="ed.marks.value.length" type="button" class="link" @click="unmark">Clear</button>
      </div>
      <ul v-if="ed.marks.value.length" class="marks scroll">
        <li v-for="(m, i) in ed.marks.value" :key="i">
          <button type="button" class="grow" @click="ed.goTo(m.page)">Page {{ m.page + 1 }}</button
          ><button
            type="button"
            class="icon-btn"
            :aria-label="`Remove mark ${i + 1}`"
            @click="ed.marks.value = ed.marks.value.toSpliced(i, 1)"
          >
            <AppIcon name="close" :size="15" />
          </button>
        </li>
      </ul>
      <label class="field"
        ><span class="label">Page picture resolution</span
        ><select v-model="dpi" class="select">
          <option :value="150">150 DPI, smaller</option>
          <option :value="200">200 DPI</option>
          <option :value="300">300 DPI, sharper</option>
        </select></label
      >
      <div class="note warn">
        <AppIcon name="shield" :size="18" /><span
          >Every page is rebuilt as a picture, so nothing hidden can survive. Text, links, forms and comments are removed. Check
          all pages before sharing.</span
        >
      </div>
      <button type="button" class="btn primary" :disabled="ed.busy.value || !ed.marks.value.length" @click="redact">
        {{ ed.busy.value ? 'Removing…' : 'Remove marked content' }}
      </button>
    </template>

    <template v-else>
      <h2>Pages</h2>
      <p class="muted" role="status">
        {{
          some
            ? `${plural(some, 'page')} selected: ${list}`
            : 'Select pages, or drag them to a new place. Alt and arrow keys also move a page.'
        }}
      </p>
      <div class="row">
        <button type="button" class="link" @click="ed.chosen.value = new Set(info.pages.map((_, i) => i))">Select all</button
        ><button
          type="button"
          class="link"
          @click="ed.chosen.value = new Set(info.pages.map((_, i) => i).filter((i) => i % 2 === 0))"
        >
          Odd</button
        ><button type="button" class="link" @click="ed.chosen.value = new Set(info.pages.map((_, i) => i).filter((i) => i % 2))">
          Even</button
        ><button v-if="some" type="button" class="link" @click="ed.chosen.value = new Set()">None</button>
      </div>
      <div class="two">
        <button
          type="button"
          class="btn"
          :disabled="!some || ed.busy.value"
          @click="act({ op: 'rotate-pages', pages: list, degrees: 270 })"
        >
          <AppIcon name="rotate-left" :size="18" />Left</button
        ><button
          type="button"
          class="btn"
          :disabled="!some || ed.busy.value"
          @click="act({ op: 'rotate-pages', pages: list, degrees: 90 })"
        >
          <AppIcon name="rotate" :size="18" />Right</button
        ><button
          type="button"
          class="btn"
          :disabled="!some || ed.busy.value"
          @click="act({ op: 'duplicate-pages', pages: list })"
        >
          Duplicate</button
        ><button
          type="button"
          class="btn"
          :disabled="!some || some === all || ed.busy.value"
          @click="act({ op: 'delete-pages', pages: list })"
        >
          <AppIcon name="trash" :size="16" />Delete</button
        ><button type="button" class="btn" :disabled="!some || ed.busy.value" @click="toStart">To start</button
        ><button type="button" class="btn" :disabled="!some || ed.busy.value" @click="toEnd">To end</button>
      </div>
      <button type="button" class="btn" :disabled="!some || ed.busy.value" @click="extract">
        <AppIcon name="extract" :size="18" />Save selected as new PDF…
      </button>
      <hr class="rule" />
      <h3>Insert {{ some ? `after page ${after}` : 'at the end' }}</h3>
      <div class="two">
        <button type="button" class="btn" :disabled="ed.busy.value" @click="act({ op: 'insert-blank', after, count: 1 })">
          Empty page</button
        ><button type="button" class="btn" :disabled="ed.busy.value" @click="insertFile">From a file…</button>
      </div>
    </template>
    <SignaturePad
      v-if="pad"
      @close="pad = false"
      @done="
        signature = $event;
        pad = false;
      "
    />
  </aside>
</template>
<style scoped>
.inspector {
  padding: 20px;
  background: var(--panel);
  border-left: 1px solid var(--line);
  gap: 14px;
}
.inspector > .btn {
  width: 100%;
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
.checks {
  display: grid;
  gap: 7px;
  font-size: 13px;
}
.checks li {
  display: flex;
  gap: 8px;
  color: var(--muted);
  line-height: 1.4;
}
.checks svg {
  flex: none;
  margin-top: 1px;
}
.checks .ok svg {
  color: var(--action);
}
.tiles {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(78px, 1fr));
  gap: 6px;
}
.tiles button {
  display: grid;
  justify-items: center;
  gap: 5px;
  padding: 9px 4px 7px;
  border-radius: var(--r);
  border: 1px solid var(--line);
  font-size: 12.5px;
  font-weight: 550;
}
.tiles svg {
  color: var(--action);
}
.tiles button:hover {
  border-color: var(--line-strong);
}
.tiles [aria-pressed='true'] {
  background: var(--tint);
  border-color: var(--action);
  color: var(--tint-ink);
}
.two {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}
.start {
  justify-self: start;
}
.marks {
  max-height: 150px;
  margin: 0 -6px;
}
.marks li {
  display: flex;
  align-items: center;
  padding: 0 6px;
  border-radius: var(--r-s);
}
.marks li:hover {
  background: var(--sunken);
}
.marks .grow {
  text-align: left;
  min-height: 32px;
}
</style>
