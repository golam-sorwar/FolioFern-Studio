/** Settings for turning Markdown into other documents, the same in Convert, Batch and Markdown Studio. */
import { shallowRef } from 'vue';
import type { MarkdownOptions } from '@/bindings/MarkdownOptions';
import type { MdDesign } from '@/bindings/MdDesign';
import type { MdFormat } from '@/bindings/MdFormat';
import type { Operation } from '@/bindings/Operation';
import type { Publishing } from '@/bindings/Publishing';
import { call } from '../bridge';
import { note } from '../format';
import { paperNames, papers } from '../papers';
import type { Field, Plan, Values } from '../tools';

/** Pictures of pages are made of the same pages as the PDF. */
const pictures = ['png', 'jpeg'];
export const formats: [string, string][] = [
  ['pdf', 'PDF'],
  ['docx', 'Word document (.docx)'],
  ['html', 'Web page in one file'],
  ['html-files', 'Web page with its files (.zip)'],
  ['markdown', 'Markdown with its files'],
  ['png', 'Pages as PNG pictures'],
  ['jpeg', 'Pages as JPEG pictures'],
  ['svg', 'Drawings as SVG files'],
];
const own = (v: Values) => v.paper === 'custom',
  looks = (v: Values) => !['markdown', 'svg'].includes(String(v.to)),
  sheets = (v: Values) => looks(v) && !['html', 'html-files'].includes(String(v.to)),
  sides = (v: Values) => sheets(v) && v.sides === true;
const parts = 'Left | middle | right, with {page}, {pages}, {title}, {author}, {date} and {section}';
export const fields: Field[] = [
  { key: 'to', label: 'Make', type: 'select', value: 'pdf', options: formats },
  {
    key: 'template',
    label: 'Template',
    type: 'select',
    value: 'readme',
    options: [
      ['readme', 'README'],
      ['report', 'Report'],
      ['technical', 'Technical documentation'],
      ['academic', 'Academic'],
      ['minimal', 'Minimalist'],
    ],
    hint: 'Changes the settings below. You can change each of them afterwards',
    when: looks,
  },
  {
    key: 'paper',
    label: 'Paper size',
    type: 'select',
    value: 'a4',
    options: [...paperNames, ['custom', 'Own size']],
    when: sheets,
  },
  { key: 'width', label: 'Width', type: 'length', value: 595.28, min: 72, max: 4000, when: (v) => sheets(v) && own(v) },
  { key: 'height', label: 'Height', type: 'length', value: 841.89, min: 72, max: 4000, when: (v) => sheets(v) && own(v) },
  {
    key: 'landscape',
    label: 'Orientation',
    type: 'choice',
    value: 'portrait',
    options: [
      ['portrait', 'Portrait'],
      ['landscape', 'Landscape'],
    ],
    when: (v) => sheets(v) && !own(v),
  },
  { key: 'margin', label: 'Margin', type: 'length', value: 56.7, min: 0, when: (v) => sheets(v) && !v.sides },
  { key: 'sides', label: 'Each side its own margin', type: 'toggle', value: false, when: sheets, advanced: true },
  ...(['Top', 'Right', 'Bottom', 'Left'] as const).map((n): Field => ({
    key: n.toLowerCase(),
    label: `${n} margin`,
    type: 'length',
    value: 56.7,
    min: 0,
    when: sides,
    advanced: true,
  })),
  {
    key: 'size',
    label: 'Text size',
    type: 'number',
    decimal: true,
    value: 11,
    min: 6,
    max: 32,
    unit: 'pt',
    when: looks,
  },
  {
    key: 'font',
    label: 'Font',
    type: 'text',
    value: '',
    optional: true,
    fonts: true,
    placeholder: 'That of the template',
    when: looks,
    advanced: true,
  },
  {
    key: 'leading',
    label: 'Distance between lines',
    type: 'number',
    decimal: true,
    optional: true,
    value: null,
    min: 0.9,
    max: 4,
    step: 0.1,
    unit: '×',
    hint: 'Empty for that of the template',
    when: looks,
    advanced: true,
  },
  { key: 'justify', label: 'Even line ends on the right', type: 'toggle', value: false, when: looks, advanced: true },
  {
    key: 'cover',
    label: 'Cover',
    type: 'toggle',
    value: false,
    hint: 'Title, author and date from the front matter',
    when: looks,
  },
  { key: 'contents', label: 'Start with a table of contents', type: 'toggle', value: false, when: looks },
  {
    key: 'depth',
    label: 'Levels in the contents',
    type: 'number',
    value: 3,
    min: 1,
    max: 6,
    when: (v) => looks(v) && v.contents === true,
  },
  { key: 'header', label: 'Header', type: 'text', value: '', optional: true, placeholder: '{title}||{section}', when: sheets },
  {
    key: 'footer',
    label: 'Footer',
    type: 'text',
    value: '',
    optional: true,
    placeholder: '||{page} / {pages}',
    hint: parts,
    when: sheets,
  },
  {
    key: 'plainFirst',
    label: 'First page without them',
    type: 'toggle',
    value: false,
    when: (v) => sheets(v) && !!(v.header || v.footer),
  },
  {
    key: 'newPage',
    label: 'Start a page',
    type: 'select',
    value: '0',
    options: [
      ['0', 'Only where it is full'],
      ['1', 'At main headings'],
      ['2', 'At headings of two levels'],
      ['3', 'At headings of three levels'],
    ],
    when: sheets,
    advanced: true,
  },
  {
    key: 'wide',
    label: 'Tables that are too wide',
    type: 'select',
    value: 'auto',
    options: [
      ['auto', 'What suits each table'],
      ['shrink', 'Make letters smaller'],
      ['turn', 'Turn their page'],
      ['divide', 'Divide the columns'],
    ],
    when: sheets,
    advanced: true,
  },
  {
    key: 'smallest',
    label: 'Smallest letters in tables',
    type: 'number',
    decimal: true,
    value: 7,
    min: 4,
    max: 32,
    unit: 'pt',
    when: sheets,
    advanced: true,
  },
  {
    key: 'notesLast',
    label: 'Notes after the text instead of at the foot of their page',
    type: 'toggle',
    value: false,
    when: sheets,
    advanced: true,
  },
  {
    key: 'code',
    label: 'Colours of code',
    type: 'select',
    value: 'colour',
    options: [
      ['colour', 'Colours'],
      ['contrast', 'Strong contrast'],
      ['grey', 'Shades of grey'],
      ['plain', 'None'],
    ],
    when: looks,
    advanced: true,
  },
  { key: 'numbers', label: 'Number the lines of code', type: 'toggle', value: false, when: looks },
  { key: 'backgrounds', label: 'Coloured backgrounds', type: 'toggle', value: true, when: looks, advanced: true },
  {
    key: 'dpi',
    label: 'Resolution',
    type: 'number',
    value: 200,
    min: 36,
    max: 600,
    unit: 'dpi',
    when: (v) => pictures.includes(String(v.to)),
  },
  {
    key: 'extended',
    label: 'Read extended signs',
    type: 'toggle',
    value: true,
    hint: 'Notes, formulas, alerts, highlights and front matter. Turn off for standard Markdown with tables',
    advanced: true,
  },
];
const plain: Values = Object.fromEntries(fields.map((f) => [f.key, f.value]));

/** Settings that a template brings along. The others stay as the person chose them. */
const brought = (m: MarkdownOptions): Values => {
  const d = m.design ?? {};
  return {
    template: d.template ?? 'readme',
    contents: m.contents ?? false,
    numbers: m.lineNumbers ?? false,
    size: m.size ?? 11,
    justify: d.justify ?? false,
    cover: d.cover ?? false,
    depth: d.depth ?? 3,
    header: d.header ?? '',
    footer: d.footer ?? '',
    plainFirst: d.plainFirst ?? false,
    newPage: String(d.newPage ?? 0),
    backgrounds: d.backgrounds ?? true,
    code: d.code ?? 'colour',
  };
};
const known = shallowRef<Publishing | null>(null);
let asked: Promise<Publishing> | null = null;
function publishing(): Promise<Publishing> {
  asked ??= (call('markdown', { ask: { act: 'publishing' } }) as Promise<Publishing>).then(
    (p) => (known.value = p),
    (e) => {
      asked = null;
      throw e;
    },
  );
  return asked;
}
/** What every document loses in this format, in words. Empty until it is known, and then said by itself. */
export function losses(to: string): string[] {
  if (!known.value) void publishing().catch(() => undefined);
  return known.value?.formats.find((f) => f.format === to)?.losses.map((code) => note({ code, detail: '' })) ?? [];
}
export async function follow(key: string, v: Values): Promise<Values> {
  if (key !== 'template') return {};
  const all = (await publishing()).templates;
  const t = all.find((m) => (m.design?.template ?? 'readme') === v.template);
  return t ? brought(t) : {};
}

/** Only what differs from the usual, so that recipes stay easy to read. */
function design(v: Values): MdDesign {
  const usual = brought({}),
    text = (k: string) => String(v[k] ?? '').trim(),
    d: MdDesign = {};
  if (v.template !== usual.template) d.template = v.template as MdDesign['template'];
  if (text('font')) d.font = text('font');
  if (v.leading) d.leading = Number(v.leading);
  if (v.justify) d.justify = true;
  if (v.sides) d.margins = [Number(v.top), Number(v.right), Number(v.bottom), Number(v.left)];
  if (v.cover) d.cover = true;
  if (Number(v.depth) !== usual.depth) d.depth = Number(v.depth);
  if (text('header')) d.header = text('header');
  if (text('footer')) d.footer = text('footer');
  if (v.plainFirst) d.plainFirst = true;
  if (Number(v.newPage)) d.newPage = Number(v.newPage);
  if (v.backgrounds === false) d.backgrounds = false;
  if (v.code !== usual.code) d.code = v.code as MdDesign['code'];
  if (v.wide !== plain.wide) d.wide = v.wide as MdDesign['wide'];
  if (Number(v.smallest) !== plain.smallest) d.smallest = Number(v.smallest);
  if (v.notesLast) d.notesLast = true;
  return d;
}
/** `part` is a selection, printed alone on a sheet that ends with it. */
export function plan(v: Values, files = 0, part?: [number, number]): Plan {
  const [w, h] = own(v) ? [Number(v.width), Number(v.height)] : (papers[String(v.paper)] ?? papers.a4!),
    turned = !own(v) && v.landscape === 'landscape',
    to = String(v.to),
    look = design(v);
  const page = {
    width: turned ? h : w,
    height: turned ? w : h,
    margin: part ? 12 : Number(v.margin),
    markdown: {
      ...(part ? { part } : {}),
      extended: v.extended === true,
      contents: v.contents === true,
      lineNumbers: v.numbers === true,
      size: Number(v.size),
      ...(Object.keys(look).length ? { design: look } : {}),
    },
    ...(files ? { files: Array.from({ length: files }, (_, i) => i + 1) } : {}),
  };
  if (to === 'pdf') return { steps: [{ op: 'markup-to-pdf', ...page }], pattern: '{stem}.pdf' };
  if (pictures.includes(to))
    return {
      steps: [
        { op: 'markup-to-pdf', ...page },
        {
          op: 'render-pages',
          pages: 'all',
          dpi: Number(v.dpi),
          format: to as 'png' | 'jpeg',
          ...(to === 'jpeg' ? { quality: 90 } : {}),
        },
      ],
      pattern: '{stem}-{part}.{ext}',
    };
  return { steps: [{ op: 'publish-markdown', format: to as MdFormat, ...page }], pattern: '' };
}
/** The settings that made these steps, or nothing when they are for something else. */
export function kept(steps: Operation[]): Values | null {
  const [o, r] = steps;
  if (!o || !('markdown' in o) || !o.markdown || steps.length > 2) return null;
  let to = 'pdf',
    dpi = Number(plain.dpi);
  if (o.op === 'publish-markdown') to = o.format;
  if (r) {
    if (r.op !== 'render-pages' || !pictures.includes(r.format)) return null;
    [to, dpi] = [r.format, r.dpi];
  }
  const near = (a: number, z: number) => Math.abs(a - z) < 1,
    upright = o.width <= o.height + 1,
    [w, h] = upright ? [o.width, o.height] : [o.height, o.width],
    paper = Object.entries(papers).find(([, p]) => near(p[0], w) && near(p[1], h))?.[0],
    d = o.markdown.design ?? {},
    [top, right, bottom, left] = d.margins ?? [56.7, 56.7, 56.7, 56.7];
  return {
    ...plain,
    ...brought(o.markdown),
    to,
    dpi,
    paper: paper ?? 'custom',
    ...(paper ? {} : { width: o.width, height: o.height }),
    landscape: paper && !upright ? 'landscape' : 'portrait',
    margin: o.margin,
    sides: !!d.margins,
    top,
    right,
    bottom,
    left,
    font: d.font ?? '',
    leading: d.leading || null,
    wide: d.wide ?? 'auto',
    smallest: d.smallest ?? 7,
    notesLast: d.notesLast ?? false,
    extended: o.markdown.extended ?? true,
  };
}
