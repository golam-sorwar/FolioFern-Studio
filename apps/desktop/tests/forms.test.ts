import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { computed, reactive, ref, shallowReactive, shallowRef } from 'vue';
import type { FormField } from '@/bindings/FormField';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { editorKey } from '@/lib/editor';
import PdfEditor from '@/views/PdfEditor.vue';
import { editors } from '@/lib/carry';
import { handovers, modeSetters, unsaved, type Tab } from '@/lib/store';

const bridge = vi.hoisted(() => ({
  reply: {} as Record<string, (a: never) => unknown>,
  calls: [] as [string, unknown][],
}));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string, args: never) => {
    bridge.calls.push([name, args]);
    return Promise.resolve(bridge.reply[name]?.(args) ?? null);
  },
  windowDo: () => Promise.resolve(),
  windowStays: () => Promise.resolve(true),
  listen: () => Promise.resolve(),
}));
import FormBuilder, {
  baselinesOf,
  deleteTemplate,
  loadTemplates,
  mapTemplate,
  nudgeArea,
  saveTemplate,
  snapArea,
  templateFields,
} from '@/views/FormBuilder.vue';
import PageView from '@/editor/PageView.vue';
import PdfInspector from '@/editor/PdfInspector.vue';
import {
  contactFieldFor,
  dateMatches,
  deleteContact,
  estimateOverflow,
  fillContact,
  flattenLosses,
  mismatchedValues,
  numberValue,
  readContact,
  reviewForm,
  saveContact,
  summarizeForm,
} from '@/editor/PdfInspector.vue';

const place = { x: 10, y: 20, w: 120, h: 24 };
const field = (name: string, changes: Partial<FormField> = {}): FormField => ({
  name,
  label: '',
  kind: 'text',
  typeName: 'text',
  value: '',
  options: [],
  page: 0,
  area: place,
  required: false,
  readOnly: false,
  rule: null,
  script: false,
  ...changes,
});

describe('form checks before saving', () => {
  it('reads numbers and dates as people type them', () => {
    expect(numberValue('1,000.10')).toBe(1000.1);
    expect(numberValue('1.250,50')).toBe(1250.5);
    expect(numberValue('1 250,5')).toBe(1250.5);
    expect(numberValue('many')).toBeNull();
    expect(dateMatches('9 March 2026', 'd mmmm yyyy')).toBe(true);
    expect(dateMatches('2026-03-09', 'yyyy-mm-dd')).toBe(true);
    expect(dateMatches('09/03/2026', 'dd.mm.yyyy')).toBe(false);
    expect(dateMatches('anything', 'yyyy')).toBe(false);
  });
  it('names missing, invalid, overlong, overflowing and scripted answers once per field', () => {
    const fields = [
      field('name', { required: true }),
      field('name', { required: true }),
      field('age', { rule: { least: 0, most: 120, decimals: 0 } }),
      field('code', { rule: { longest: 3 } }),
      field('choice', { kind: 'dropdown', typeName: 'dropdown', options: ['Red', 'Blue'] }),
      field('long', { kind: 'multiline', area: { x: 0, y: 0, w: 80, h: 20 } }),
      field('tax', { script: true }),
    ];
    const issues = reviewForm(fields, { age: 'old', code: '1234', choice: 'Green', long: 'word '.repeat(40) });
    const byName = (n: string) => issues.filter((x) => x.name === n).map((x) => x.kind);
    expect(byName('name')).toEqual(['missing']);
    expect(byName('age')).toContain('rule');
    expect(byName('code')).toContain('limit');
    expect(byName('choice')).toContain('rule');
    expect(byName('long')).toContain('overflow');
    expect(byName('tax')).toEqual(['script']);
    expect(issues.some((x) => x.kind === 'signed' && /signature/.test(x.text))).toBe(false);
    const extra = reviewForm(fields, {}, { signed: true, xfa: true });
    expect(extra.some((x) => x.kind === 'xfa')).toBe(true);
    expect(extra.some((x) => x.kind === 'signed')).toBe(true);
    expect(estimateOverflow(field('code', { typeName: 'comb', rule: { longest: 4 } }), '12345')).toBe(true);
  });
  it('says what flattening loses and compares reopened values without false alarms', () => {
    const losses = flattenLosses([
      field('total', { script: true, rule: { reckon: 'sum', from: ['a'] } }),
      field('sign', { typeName: 'signature', kind: null }),
    ]);
    expect(losses.join(' ')).toMatch(/fixed content/);
    expect(losses.join(' ')).toMatch(/Calculations/);
    expect(losses.join(' ')).toMatch(/Scripts/);
    expect(losses.join(' ')).toMatch(/signature/);
    const opened = [
      field('amount', { value: '10.00', rule: { decimals: 2 } }),
      field('day', { value: '9 March 2026', rule: { date: 'd mmmm yyyy' } }),
      field('total', { value: '5.00', rule: { reckon: 'sum', from: ['amount'] } }),
      field('secret', { typeName: 'password', value: '' }),
      field('name', { value: 'Other' }),
    ];
    expect(mismatchedValues(opened, { amount: '10', day: '2026-03-09', total: '1', secret: 'hunter2', name: 'Ana' })).toEqual([
      'name',
    ]);
  });
});

describe('guided fill, local contact and flat-form placement', () => {
  it('summarises filled, required, unsigned and the next missing field', () => {
    const fields = [
      field('name', { required: true, page: 0 }),
      field('name', { required: true, page: 0 }),
      field('email', { value: 'a@example.org', page: 0 }),
      field('sign', { typeName: 'signature', kind: null, page: 1 }),
      field('notes', { kind: 'multiline', page: 1 }),
    ];
    const before = summarizeForm(fields, {});
    expect(before.total).toBe(3);
    expect(before.filled).toBe(1);
    expect(before.requiredMissing).toEqual([{ name: 'name', page: 0 }]);
    expect(before.unsigned).toEqual(['sign']);
    expect(before.nextMissing).toEqual({ name: 'name', page: 0 });
    const after = summarizeForm(fields, { name: 'Ana', notes: 'Done' });
    expect(after.filled).toBe(3);
    expect(after.requiredMissing).toEqual([]);
    expect(after.nextMissing).toBeNull();
  });
  it('saves only consented contact fields on this computer and deletes the profile alone', () => {
    localStorage.clear();
    expect(saveContact({ name: 'Ana', email: 'ana@example.org', initials: 'AN' }, { name: true, initials: true })).toBe(true);
    expect(readContact()).toEqual({ name: 'Ana', initials: 'AN' });
    expect(saveContact({ name: 'Ana', email: 'ana@example.org' }, { email: true })).toBe(true);
    expect(readContact()).toEqual({ email: 'ana@example.org' });
    expect(deleteContact()).toBe(true);
    expect(readContact()).toEqual({});
    const fields = [
      field('full-name'),
      field('email'),
      field('initials'),
      field('password', { typeName: 'password' }),
      field('sign', { typeName: 'signature', kind: null }),
    ];
    expect(contactFieldFor(fields[0]!)).toBe('name');
    expect(contactFieldFor(fields[1]!)).toBe('email');
    expect(fillContact(fields, { name: 'Ana', email: 'ana@example.org', initials: 'AN', phone: '123' })).toEqual({
      'full-name': 'Ana',
      email: 'ana@example.org',
      initials: 'AN',
    });
  });
  it('snaps to baselines, nudges inside the page and stores layouts without answers or signatures', () => {
    expect(baselinesOf({ blocks: [{ area: { x: 0, y: 80, w: 100, h: 10 } }], runs: [] })).toEqual([90]);
    expect(snapArea({ x: 10, y: 65, w: 100, h: 20 }, 400, 600, [90])).toEqual({
      x: 10,
      y: 70,
      w: 100,
      h: 20,
    });
    expect(nudgeArea({ x: 10, y: 10, w: 100, h: 20 }, -50, -50, 200, 200)).toEqual({
      x: 0,
      y: 0,
      w: 100,
      h: 20,
    });
    localStorage.clear();
    const source = [
      {
        page: 0,
        area: { x: 20, y: 30, w: 120, h: 24 },
        kind: 'text' as const,
        name: 'name',
        options: [],
        required: true,
        tooltip: 'Your name',
        rule: {},
        initial: 'Ana',
      },
      {
        page: 0,
        area: { x: 20, y: 80, w: 160, h: 48 },
        kind: 'signature' as const,
        name: 'sign',
        options: [],
        required: false,
        tooltip: '',
        rule: {},
      },
    ];
    expect(templateFields(source).map((f) => f.name)).toEqual(['name']);
    const made = saveTemplate('Tax form', 400, 600, source);
    expect(made.fields).toHaveLength(1);
    expect(localStorage.getItem('quirehut.form.templates.v1')).not.toContain('Ana');
    expect(localStorage.getItem('quirehut.form.templates.v1')).not.toContain('signature');
    expect(loadTemplates().map((t) => t.name)).toEqual(['Tax form']);
    const exact = mapTemplate(made, [{ width: 400, height: 600 }], 0);
    expect(exact.exact).toBe(true);
    expect(exact.fields[0]!.area).toEqual({ x: 20, y: 30, w: 120, h: 24 });
    const scaled = mapTemplate(made, [{ width: 200, height: 300 }], 0);
    expect(scaled.scaled).toBe(true);
    expect(scaled.fields[0]!.area).toEqual({ x: 10, y: 15, w: 60, h: 12 });
    expect(deleteTemplate('Tax form')).toBe(true);
    expect(loadTemplates()).toEqual([]);
  });
});

describe('filling fields on a page', () => {
  function editor(fields: FormField[]) {
    const entries = reactive<Record<string, string>>({}),
      pendingText = shallowRef<(() => Promise<boolean>) | null>(null),
      content = { fields, annotations: [], runs: [], blocks: [], words: [], shapes: [], images: [], kind: 'text' },
      mode = ref('form'),
      formTool = ref('fill');
    const ed = {
      id: 's',
      tab: { session: { version: 1 } },
      info: computed(() => ({ pages: [{ width: 400, height: 600 }] })),
      viewSize: () => ({ width: 400, height: 600 }),
      turnOf: () => 0,
      contents: shallowReactive(new Map([[0, content]])),
      mode,
      formTool,
      editTool: ref('arrange'),
      addTool: ref('text'),
      noteTool: ref('highlight'),
      entries,
      pendingText,
      style: reactive({
        mark: '#ffd84d',
        colour: '#000',
        width: 2,
        size: 12,
        bold: false,
        substitute: false,
        fit: false,
        rulers: false,
      }),
      comparing: ref(null),
      selection: ref(null),
      picked: ref(null),
      draft: ref(null),
      onward: ref(null),
      marks: ref([]),
      hits: ref([]),
      hit: ref(-1),
      scan: ref(null),
      zooming: ref(false),
      copying: ref(false),
      eraser: ref(false),
      speechMark: ref(null),
      typeIn: ref(null),
      open: ref(true),
      load: vi.fn(),
    };
    return { ed, entries, pendingText };
  }
  const stubs = {
    TileSurface: { template: '<div><slot /></div>' },
    OriginalView: true,
    ArrangeLayer: true,
    TextEditor: true,
    PageRulers: true,
  };

  it('shows every kind, keeps repeated radio widgets in step and hides read-only fields', async () => {
    const fields = [
      field('name', { label: 'Your name' }),
      field('meal', { typeName: 'radio', kind: null, options: ['Meat'], area: { x: 10, y: 60, w: 16, h: 16 } }),
      field('meal', { typeName: 'radio', kind: null, options: ['Fish'], area: { x: 10, y: 80, w: 16, h: 16 } }),
      field('colours', {
        kind: 'list',
        typeName: 'multi-list',
        options: ['Red', 'Green'],
        area: { x: 10, y: 110, w: 100, h: 50 },
      }),
      field('size', {
        kind: 'dropdown',
        typeName: 'editable-dropdown',
        options: ['Small', 'Large'],
        area: { x: 10, y: 170, w: 100, h: 20 },
      }),
      field('secret', { typeName: 'password', area: { x: 10, y: 200, w: 100, h: 20 } }),
      field('locked', { readOnly: true, area: { x: 10, y: 230, w: 100, h: 20 } }),
      field('sign', { typeName: 'signature', kind: null, area: { x: 10, y: 260, w: 100, h: 40 } }),
    ];
    const { ed, entries, pendingText } = editor(fields);
    const w = mount(PageView, {
      attachTo: document.body,
      props: { page: 0, zoom: 1, root: null },
      global: { provide: { [editorKey]: ed }, stubs },
    });
    await flushPromises();
    const radios = w.findAll('[role="radio"]');
    expect(radios).toHaveLength(2);
    await radios[1]!.trigger('click');
    expect(entries.meal).toBe('Fish');
    expect(radios[1]!.attributes('aria-checked')).toBe('true');
    const multi = w.get('select[multiple]');
    for (const o of multi.findAll('option'))
      (o.element as HTMLOptionElement).selected = o.text() === 'Red' || o.text() === 'Green';
    await multi.trigger('change');
    expect(entries.colours).toBe('Red\nGreen');
    expect(w.find('input[list]').exists()).toBe(true);
    expect((w.get('input[type="password"]').element as HTMLInputElement).value).toBe('');
    expect(w.get('input[aria-label="locked"]').attributes('disabled')).toBeDefined();
    expect(w.get('.signature').text()).toContain('Signature');
    // Typing is committed before save even when no input event arrived yet.
    const name = w.get('input[aria-label="Your name"]');
    await name.trigger('focus');
    expect(pendingText.value).toBeTruthy();
    (name.element as HTMLInputElement).value = 'Ana';
    await pendingText.value!();
    expect(entries.name).toBe('Ana');
    await name.trigger('blur');
    expect(pendingText.value).toBeNull();
    const secret = w.get('input[type="password"]');
    const copied = new Event('copy', { cancelable: true });
    secret.element.dispatchEvent(copied);
    expect(copied.defaultPrevented).toBe(true);
    const steps: unknown[] = [];
    const listen = (e: Event) => steps.push((e as CustomEvent).detail);
    window.addEventListener('quirehut-field-step', listen);
    await name.trigger('keydown', { key: 'Enter' });
    expect(steps).toEqual([{ name: 'name', dir: 1 }]);
    await name.trigger('keydown', { key: 'ArrowUp', altKey: true });
    expect(steps.at(-1)).toEqual({ name: 'name', dir: -1 });
    window.removeEventListener('quirehut-field-step', listen);
    window.dispatchEvent(new CustomEvent('quirehut-field', { detail: 'meal' }));
    expect(document.activeElement).toBe(radios[0]!.element);
    w.unmount();
  });
});

describe('the guided fill panel', () => {
  it('shows completion, goes to the next missing field and keeps contact choices private', async () => {
    localStorage.clear();
    const entries = reactive<Record<string, string>>({}),
      fields = [
        field('name', { label: 'Full name', required: true }),
        field('email', { label: 'Email', value: 'a@example.org' }),
        field('sign', { typeName: 'signature', kind: null }),
      ],
      goTo = vi.fn(),
      content = { kind: 'text', fields, annotations: [], runs: [], blocks: [], words: [], shapes: [], images: [] },
      ed = {
        id: 's',
        tab: { session: { version: 1 } },
        info: computed(() => ({
          pages: [{ width: 400, height: 600 }],
          signed: false,
          encrypted: false,
          mayEdit: true,
          xfa: false,
          formFields: 3,
          scripts: 0,
        })),
        mode: ref('form'),
        formTool: ref('fill'),
        entries,
        pendingText: shallowRef(null),
        pendingContent: shallowRef(null),
        unplaced: ref(''),
        style: reactive({ text: '' }),
        redactDpi: ref(200),
        draft: ref(null),
        busy: ref(false),
        failure: ref(null),
        contents: shallowReactive(new Map([[0, content]])),
        picked: ref(null),
        load: vi.fn(() => Promise.resolve(content)),
        goTo,
        applyEntries: vi.fn(() => Promise.resolve(true)),
        edit: vi.fn(),
      };
    const w = mount(PdfInspector, { attachTo: document.body, global: { provide: { [editorKey]: ed } } });
    await flushPromises();
    expect(w.get('[aria-label="Completion summary"]').text()).toContain('1 of 2 fields filled');
    expect(w.text()).toContain('Required still missing: name');
    expect(w.text()).toContain('Unsigned signature fields: sign');
    let focused: unknown = null;
    const listen = (e: Event) => (focused = (e as CustomEvent).detail);
    window.addEventListener('quirehut-field', listen);
    await w
      .findAll('button')
      .find((b) => b.text() === 'Next missing: name')!
      .trigger('click');
    await new Promise((r) => setTimeout(r, 70));
    expect(goTo).toHaveBeenCalledWith(0);
    expect(focused).toBe('name');
    window.removeEventListener('quirehut-field', listen);
    // Contact values are saved only with per-field consent and deleting them leaves entries alone.
    await w.get('input[aria-label="Full name"]').setValue('Ana');
    await w.get('input[aria-label="Save Full name on this computer"]').setValue(true);
    await w
      .findAll('button')
      .find((b) => b.text() === 'Save on this computer')!
      .trigger('click');
    expect(readContact()).toEqual({ name: 'Ana' });
    await w
      .findAll('button')
      .find((b) => b.text() === 'Fill matching fields')!
      .trigger('click');
    expect(entries.name).toBe('Ana');
    await w
      .findAll('button')
      .find((b) => b.text() === 'Delete saved contact')!
      .trigger('click');
    await w
      .findAll('button')
      .find((b) => b.text() === 'Confirm delete saved contact')!
      .trigger('click');
    expect(readContact()).toEqual({});
    expect(entries.name).toBe('Ana');
    const apply = w.findAll('button').find((b) => b.text() === 'Apply 1 entry')!;
    ed.applyEntries.mockImplementationOnce(async () => {
      delete entries.name;
      return true;
    });
    apply.element.focus();
    await apply.trigger('click');
    await flushPromises();
    expect(document.activeElement).toBe(w.get('[aria-label="Completion summary"] button').element);
    w.unmount();
  });
});

describe('building a form', () => {
  beforeEach(() => {
    bridge.calls.length = 0;
    bridge.reply = {
      open: () => ({ session: 's', version: 1, info: { type: 'pdf', pages: [{ width: 400, height: 600 }] } }),
      page: () => ({
        fields: [
          field('meal', { typeName: 'radio', kind: null, options: ['Meat'], area: { x: 20, y: 40, w: 16, h: 16 } }),
          field('meal', { typeName: 'radio', kind: null, options: ['Fish'], area: { x: 20, y: 60, w: 16, h: 16 } }),
          field('name', { area: { x: 20, y: 100, w: 120, h: 24 } }),
        ],
      }),
      start: () => 'j',
      snapshot: () => ({ job: 'j', state: 'completed', items: [] }),
    };
  });
  const file = { handle: 'h', name: 'form.pdf', bytes: 10, revision: '1', info: null, error: null } as OpenedFile;
  const stubs = { TileSurface: { template: '<div><slot /></div>' }, FileList: true };
  const lastRequest = () => {
    const call = [...bridge.calls].reverse().find(([name]) => name === 'start');
    return (call?.[1] as { request?: { steps: unknown[] } } | undefined)?.request;
  };

  it('adds a choice to an existing radio group without touching its export values', async () => {
    const w = mount(FormBuilder, { props: { id: 'b', files: [file] }, global: { stubs } });
    await flushPromises();
    await w.get('button.name').trigger('click');
    expect(w.text()).toContain('Meat');
    expect(w.text()).toContain('Fish');
    await w.get('input[aria-label="Add a choice"]').setValue('Neither');
    await w
      .findAll('button')
      .find((b) => b.text() === 'Add choice')!
      .trigger('click');
    await flushPromises();
    expect(w.text()).toContain('Neither');
    await w.get('form.stack').trigger('submit');
    await flushPromises();
    const steps = lastRequest()?.steps as { op: string; fields?: { name: string; options?: string[] }[] }[];
    const added = steps.find((s) => s.op === 'add-fields')?.fields ?? [];
    expect(added).toHaveLength(1);
    expect(added[0]).toMatchObject({ name: 'meal', options: ['Neither'] });
    expect(steps.some((s) => s.op === 'change-field')).toBe(false);
  });

  it('duplicates fields, lines them up, starts them with an answer and flags a loop', async () => {
    const w = mount(FormBuilder, { props: { id: 'b', files: [file] }, global: { stubs } });
    await flushPromises();
    const name = w.findAll('button.name').find((b) => b.text().includes('name'))!;
    await name.trigger('click');
    await w.get('button[aria-label="Duplicate name"]').trigger('click');
    expect(w.findAll('button.name').some((b) => b.text().includes('name-2'))).toBe(true);
    await w
      .findAll('button')
      .find((b) => b.text() === 'Add field')!
      .trigger('click');
    // Tick two new fields so the line-up controls act on them.
    await w.get('input[aria-label="Choose name-2 for lining up"]').setValue(true);
    await w.get('input[aria-label="Choose text for lining up"]').setValue(true);
    expect(w.text()).toContain('Line up new fields');
    const areaBoxes = w.findAll('.field-box');
    await w.get('button[aria-label="Align left"]').trigger('click');
    expect(areaBoxes.length).toBeGreaterThanOrEqual(2);
    const start = w
      .findAll('label.field')
      .find((l) => l.text().includes('Start filled with'))!
      .get('input');
    await start.setValue('Ana');
    await w.get('form.stack').trigger('submit');
    await flushPromises();
    const steps = lastRequest()?.steps as {
      op: string;
      fields?: { name: string; area: { x: number } }[];
      values?: { name: string; value: string }[];
    }[];
    const fresh = steps.find((s) => s.op === 'add-fields')?.fields ?? [];
    const copy = fresh.find((f) => f.name === 'name-2');
    expect(copy).toBeTruthy();
    expect(copy!.area.x).toBe(fresh.find((f) => f.name === 'text')!.area.x);
    expect(steps.find((s) => s.op === 'fill-form')?.values).toContainEqual({ name: 'text', value: 'Ana' });
  });

  it('recognises a scanned page, places quick marks, nudges and duplicates them, and undoes a reset', async () => {
    bridge.reply.page = () => ({
      kind: 'scan',
      fields: [],
      blocks: [{ area: { x: 20, y: 80, w: 120, h: 12 } }],
      runs: [],
    });
    bridge.reply.edit = () => ({ session: 's', version: 2, info: { type: 'pdf', pages: [{ width: 400, height: 600 }] } });
    bridge.reply.suggestFields = () => [];
    const w = mount(FormBuilder, { attachTo: document.body, props: { id: 'b', files: [file] }, global: { stubs } });
    await flushPromises();
    const ocr = w.findAll('button').find((b) => b.text() === 'Recognise text, then find places')!;
    await ocr.trigger('click');
    await flushPromises();
    expect((bridge.calls.find(([name]) => name === 'edit')![1] as { op: { op: string } }).op.op).toBe('ocr');
    expect(bridge.calls.some(([name]) => name === 'suggestFields')).toBe(true);
    await w
      .findAll('button')
      .find((b) => b.text() === 'Cross')!
      .trigger('click');
    const cross = w.findAll('button.name').find((b) => b.text().includes('cross'))!;
    expect(cross).toBeTruthy();
    await cross.trigger('click');
    cross.element.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
    cross.element.dispatchEvent(new KeyboardEvent('keydown', { key: 'd', ctrlKey: true, bubbles: true }));
    await flushPromises();
    expect(w.findAll('button.name').some((b) => b.text().includes('cross-2'))).toBe(true);
    await w
      .findAll('button')
      .find((b) => b.text() === 'Reset page')!
      .trigger('click');
    expect(w.findAll('button.name').some((b) => b.text().includes('cross'))).toBe(false);
    await w
      .findAll('button')
      .find((b) => b.text() === 'Undo last change')!
      .trigger('click');
    expect(w.findAll('button.name').some((b) => b.text().includes('cross'))).toBe(true);
    w.unmount();
  });

  it('saves, applies and deletes a local template with reset and undo', async () => {
    localStorage.clear();
    const w = mount(FormBuilder, { props: { id: 'b', files: [file] }, global: { stubs } });
    await flushPromises();
    await w
      .findAll('button')
      .find((b) => b.text() === 'Add field')!
      .trigger('click');
    const start = w
      .findAll('label.field')
      .find((l) => l.text().includes('Start filled with'))!
      .get('input');
    await start.setValue('Ana');
    await w.get('button[aria-label="Duplicate text"]').trigger('click');
    await w.get('input[placeholder="For example Tax form"]').setValue('Tax');
    await w
      .findAll('button')
      .find((b) => b.text() === 'Save layout as template')!
      .trigger('click');
    await flushPromises();
    expect(localStorage.getItem('quirehut.form.templates.v1')).toContain('Tax');
    expect(localStorage.getItem('quirehut.form.templates.v1')).not.toContain('Ana');
    await w
      .findAll('button')
      .find((b) => b.text() === 'Reset form')!
      .trigger('click');
    expect(w.findAll('button.name').some((b) => b.text().includes('text'))).toBe(false);
    await w
      .findAll('button')
      .find((b) => b.text() === 'Undo last change')!
      .trigger('click');
    expect(w.findAll('button.name').some((b) => b.text().includes('text'))).toBe(true);
    const before = w.findAll('button.name').length;
    await w
      .findAll('button')
      .find((b) => b.text() === 'Add template fields')!
      .trigger('click');
    expect(w.findAll('button.name').length).toBeGreaterThan(before);
    await w
      .findAll('button')
      .find((b) => b.text() === 'Delete template')!
      .trigger('click');
    await w
      .findAll('button')
      .find((b) => b.text() === 'Confirm delete template')!
      .trigger('click');
    expect(loadTemplates()).toEqual([]);
  });
});

describe('PDF command bar and inspector', () => {
  function documentView(visualSignature = false) {
    bridge.reply = { page: () => ({ kind: 'text', fields: [field('Name')], blocks: [] }) };
    const info = {
      type: 'pdf',
      pages: [
        { width: 400, height: 600 },
        { width: 400, height: 600 },
      ],
      signed: false,
      fonts: [],
      formFields: 2,
      attachments: [],
      outline: [],
    };
    const tab = reactive({
      kind: 'document',
      id: 'pdf-tools',
      title: 'test.pdf',
      mode: visualSignature ? 'add' : 'view',
      visualSignature,
      session: { session: 's', version: 1, bytes: 5_000_001, info },
      file: { name: 'test.pdf', handle: 'file' },
    }) as unknown as Extract<Tab, { kind: 'document' }>;
    const w = mount(PdfEditor, {
      attachTo: document.body,
      props: { tab },
      global: { stubs: { PageView: true, TileSurface: true, DocumentPanel: true, EditPanel: true } },
    });
    return {
      tab,
      w,
      close() {
        w.unmount();
        modeSetters.delete(tab.id);
        handovers.delete(tab.id);
        unsaved.delete(tab.id);
      },
    };
  }
  it('moves focus independently of the selected mode and restores both menu triggers', async () => {
    const { w, tab, close } = documentView();
    try {
      const tabs = w.findAll('.strip [role="tab"]');
      expect(tabs.map((t) => t.attributes('tabindex'))).toEqual(['0', '-1', '-1', '-1', '-1', '-1']);
      await tabs[0]!.trigger('keydown', { key: 'End' });
      expect(document.activeElement).toBe(tabs[5]!.element);
      expect(tab.mode).toBe('view');
      await tabs[5]!.trigger('keydown', { key: 'ArrowRight' });
      expect(document.activeElement).toBe(tabs[0]!.element);
      const ed = editors.get(tab.id)!;
      ed.pendingText.value = async () => false;
      await tabs[1]!.trigger('click');
      await flushPromises();
      expect(tab.mode).toBe('view');
      ed.pendingText.value = null;
      await tabs[1]!.trigger('click');
      await flushPromises();
      expect(tab.mode).toBe('edit');
      for (const name of ['More', 'More save options']) {
        const button = w.get('[aria-label="' + name + '"]');
        await button.trigger('click');
        await flushPromises();
        if (name === 'More') expect(w.get('[role="menu"]').text()).toContain('Compress PDF');
        const items = w.findAll('[role="menuitem"]:not(:disabled)');
        expect(document.activeElement).toBe(items[0]!.element);
        await items[0]!.trigger('keydown', { key: 'ArrowUp' });
        expect(document.activeElement).toBe(items.at(-1)!.element);
        await items.at(-1)!.trigger('keydown', { key: 'Escape' });
        expect(document.activeElement).toBe(button.element);
      }
      await modeSetters.get(tab.id)!('add');
      tab.visualSignature = true;
      await flushPromises();
      expect(ed.addTool.value).toBe('signature');
      expect(tab.visualSignature).toBeFalsy();
    } finally {
      close();
    }
  });
  it('uses the visual mark intent once at open and defaults to Cancel when marks are still readable', async () => {
    const { w, tab, close } = documentView(true);
    try {
      const ed = editors.get(tab.id)!;
      expect(ed.addTool.value).toBe('signature');
      expect(tab.visualSignature).toBeFalsy();
      ed.marks.value = [{ page: 0, area: place }];
      const ready = ed.ready();
      await flushPromises();
      const cancel = w.get('[role="dialog"] [autofocus]');
      expect(cancel.text()).toBe('Cancel');
      expect(document.activeElement).toBe(cancel.element);
      await cancel.trigger('click');
      expect(await ready).toBe(false);
      expect(ed.marks.value).toHaveLength(1);
    } finally {
      close();
    }
  });
  it('offers at most three relevant actions and only checks signed documents', async () => {
    const { tab, w, close } = documentView();
    try {
      const suggestions = () => w.findAll('[aria-label="Suggested actions"] button').map((x) => x.text());
      expect(suggestions()).toEqual([
        expect.stringContaining('Fill & Sign'),
        expect.stringContaining('May be a scan'),
        expect.stringContaining('Compress'),
      ]);
      expect(w.findAll('.tiles button').map((x) => x.text())).not.toContain('Compress');
      await w.get('[aria-label="Suggested actions"] button').trigger('click');
      await flushPromises();
      expect(tab.mode).toBe('form');
      await modeSetters.get(tab.id)!('view');
      if (tab.session.info.type !== 'pdf') throw Error();
      tab.session.info.signed = true;
      await flushPromises();
      expect(suggestions()).toEqual([expect.stringContaining('Check signatures'), expect.stringContaining('Details')]);
      tab.session.info.signed = false;
      tab.session.info.pages.pop();
      tab.session.info.fonts = ['Example'];
      tab.session.info.formFields = 0;
      tab.session.bytes = 5_000_000;
      await flushPromises();
      expect(suggestions()).toEqual([]);
      expect(w.findAll('.tiles button')).toHaveLength(9);
    } finally {
      close();
    }
  });
});
