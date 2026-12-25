import { mediaTools, readParts, readTimes } from './media';
import { FRESH_HOME, KEPT_HOME } from './navigate';
/** Every tool in the catalogue. Form tools describe their settings and the operations they build. */
import type { Anchor } from '@/bindings/Anchor';
import type { CommentFormat } from '@/bindings/CommentFormat';
import type { DateOrder } from '@/bindings/DateOrder';
import type { DecimalMark } from '@/bindings/DecimalMark';
import type { ImageFormat } from '@/bindings/ImageFormat';
import type { Kind } from '@/bindings/Kind';
import type { OcrFormat } from '@/bindings/OcrFormat';
import type { OcrProfile } from '@/bindings/OcrProfile';
import type { NumberStyle } from '@/bindings/NumberStyle';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { OfficeOptions } from '@/bindings/OfficeOptions';
import type { Operation } from '@/bindings/Operation';
import type { PageFit } from '@/bindings/PageFit';
import type { PageLook } from '@/bindings/PageLook';
import type { Preset } from '@/bindings/Preset';
import type { ScanLook } from '@/bindings/ScanLook';
import type { FormDataFormat } from '@/bindings/FormDataFormat';
import type { SplitBy } from '@/bindings/SplitBy';
import type { TableOptions } from '@/bindings/TableOptions';
import type { TranslationFormat } from '@/bindings/TranslationFormat';
import type { IconName } from './icons';
import { choices, profiles, readChoice } from './languages';
import * as publish from './markdown/publish';
import { paperNames, papers } from './papers';
export { papers };

export type Value = string | number | boolean | string[] | null;
export type Values = Record<string, Value>;
interface Base {
  key: string;
  label: string;
  hint?: string;
  when?: (v: Values) => boolean;
  advanced?: boolean;
}
export type Field = Base &
  (
    | {
        type: 'number';
        value: number | null;
        min?: number;
        max?: number;
        step?: number;
        unit?: string;
        optional?: boolean;
        decimal?: boolean;
      }
    | { type: 'length'; value: number; min?: number; max?: number }
    | { type: 'text'; value: string; placeholder?: string; optional?: boolean; lines?: number; fonts?: boolean }
    | { type: 'pages'; value: string }
    | { type: 'password'; value: string; optional?: boolean }
    | { type: 'toggle'; value: boolean }
    | { type: 'colour'; value: string }
    | { type: 'anchor'; value: Anchor }
    | { type: 'choice' | 'select'; value: string; options: [string, string, string?][] }
    | { type: 'limit'; value: number | null; common?: boolean }
    | { type: 'languages'; value: string[]; optional?: boolean }
    | { type: 'page-languages'; value: string[] }
    | { type: 'translation'; value: string[] }
  );
export interface Plan {
  steps: Operation[];
  pattern: string;
  combine?: boolean;
}
export type Group =
  'Edit PDF' | 'Organise pages' | 'Convert' | 'Images' | 'Video Tools' | 'Audio Tools' | 'Protect and review' | 'Automate';
export type Mode = 'view' | 'edit' | 'add' | 'annotate' | 'form' | 'redact' | 'pages';
interface Common {
  id: string;
  name: string;
  summary: string;
  icon: IconName;
  group: Group;
  aliases: string;
  kinds: Kind[];
  many?: boolean;
}
export type Tool = Common &
  (
    | {
        view: 'form';
        min?: number;
        ordered?: boolean;
        blank?: boolean;
        fields: Field[];
        button: string | ((v: Values) => string);
        extra?: { label: string; hint: string; kinds: Kind[]; when?: (v: Values) => boolean };
        /** Files that go with every input, such as the pictures of a saved web page. */
        beside?: { label: string; hint: string; kinds: Kind[] };
        caution?: string | ((v: Values) => string);
        /** Other settings that change with the one of this name. */
        follow?: (key: string, v: Values) => Promise<Values>;
        /** Settings can be kept as a recipe. This finds them in one again, or says that it is for something else. */
        kept?: (steps: Operation[]) => Values | null;
        build: (v: Values, files: OpenedFile[], beside?: OpenedFile[]) => Plan;
      }
    | { view: 'document'; mode: Mode }
    | { view: 'image'; panel: 'page' | 'resize' | 'crop' | 'rotate' | 'adjust' | 'mark' | 'export' }
    | { view: 'compress' | 'batch' | 'compare' | 'check' | 'prepare' | 'review' | 'tables' | 'scan' | 'page' }
  );

const n = (v: Values, k: string) => Number(v[k] ?? 0);
const s = (v: Values, k: string) => String(v[k] ?? '').trim();
const b = (v: Values, k: string) => v[k] === true;
const some = (v: Values, k: string) => (v[k] === null || v[k] === '' || v[k] === undefined ? undefined : Number(v[k]));

/** Settings shared by everything that recognises text. */
const reading = (when?: (v: Values) => boolean): Field[] => [
  { key: 'languages', label: 'Languages in the document', type: 'languages', value: ['eng'], when },
  {
    key: 'detect',
    label: 'Find the direction of each page',
    type: 'toggle',
    value: true,
    hint: 'For pages scanned sideways or upside down',
    when,
  },
  { key: 'profile', label: 'Language files', type: 'select', value: 'any', options: profiles, when, advanced: true },
  { key: 'pages', label: 'Pages that differ', type: 'page-languages', value: [], when, advanced: true },
];
const asked = (v: Values) => ({
  languages: v.languages as string[],
  profile: s(v, 'profile') as OcrProfile,
  detect: b(v, 'detect'),
});

const paper = (label = 'Paper size'): Field => ({ key: 'paper', label, type: 'select', value: 'a4', options: paperNames });
const turned: Field = {
  key: 'landscape',
  label: 'Orientation',
  type: 'choice',
  value: 'portrait',
  options: [
    ['portrait', 'Portrait'],
    ['landscape', 'Landscape'],
  ],
};
const sheet = (v: Values): [number, number] => {
  const [w, h] = papers[s(v, 'paper')] ?? [595.28, 841.89];
  return v.landscape === 'landscape' ? [h, w] : [w, h];
};
const pages = (label = 'Pages', hint = 'For example 1-5, 8 or odd'): Field => ({
  key: 'pages',
  label,
  type: 'pages',
  value: 'all',
  hint,
});
const dpi = (value = 150): Field => ({
  key: 'dpi',
  label: 'Resolution',
  type: 'select',
  value: String(value),
  options: [
    ['96', '96 DPI, screens'],
    ['150', '150 DPI, general use'],
    ['300', '300 DPI, printing'],
    ['600', '600 DPI, fine detail'],
  ],
});
const P: Kind[] = ['pdf'],
  I: Kind[] = ['image'],
  D: Kind[] = ['document'];

const form = (t: Omit<Extract<Tool, { view: 'form' }>, 'view' | 'kinds'> & { kinds?: Kind[] }): Tool => ({
  kinds: P,
  ...t,
  view: 'form',
});
const simple = (
  id: string,
  name: string,
  summary: string,
  icon: IconName,
  group: Group,
  aliases: string,
  button: string,
  op: Operation,
  pattern: string,
): Tool =>
  form({ id, name, summary, icon, group, aliases, many: true, fields: [], button, build: () => ({ steps: [op], pattern }) });
const images = (id: string, format: ImageFormat, label: string, aliases: string): Tool =>
  form({
    id,
    name: `PDF to ${label}`,
    summary: `Save each page as a ${label} picture`,
    icon: 'image',
    group: 'Convert',
    aliases,
    many: true,
    button: 'Convert',
    fields: [
      pages(),
      dpi(),
      ...(format === 'png'
        ? []
        : [{ key: 'quality', label: 'Quality', type: 'number', value: 88, min: 1, max: 100, unit: '%' } satisfies Field]),
    ],
    build: (v) => ({
      steps: [{ op: 'render-pages', pages: s(v, 'pages'), dpi: n(v, 'dpi'), format, quality: some(v, 'quality') }],
      pattern: '{stem}-{part}.{ext}',
    }),
  });
const assemble = (files: OpenedFile[], v: Values): Operation => ({
  op: 'assemble',
  items: files.map((_, input) => ({ input, pages: 'all', rotate: 0 })),
  outlinePerSource: b(v, 'outline'),
  padToEven: b(v, 'even'),
  imagePage: !v.paper || v.paper === 'original' ? undefined : papers[s(v, 'paper')],
  imageMargin: n(v, 'margin'),
  straighten: b(v, 'straighten'),
  look: (v.look as ScanLook | undefined) ?? 'keep',
});
const scanFields: Field[] = [
  {
    key: 'straighten',
    label: 'Straighten photographed pages',
    type: 'toggle',
    value: false,
    hint: 'Finds the sheet and removes the table around it',
  },
  {
    key: 'look',
    label: 'Clean up',
    type: 'select',
    value: 'keep',
    options: [
      ['keep', 'Leave as it is'],
      ['colour', 'White paper, keep colours'],
      ['grey', 'White paper, greyscale'],
      ['black-white', 'Black and white, smallest file'],
    ],
  },
];
const look: Field = {
  key: 'look',
  label: 'What matters most',
  type: 'choice',
  value: 'flow',
  options: [
    ['flow', 'Easy to edit', 'Text flows in paragraphs, lists and tables'],
    ['exact', 'Same look', 'Every line stays in its place; drawings become a picture'],
  ],
};
/** Settings for reading tables, shared by the forms and the table view. */
export const tableFields: Field[] = [
  {
    key: 'decimal',
    label: 'Numbers are written as',
    type: 'select',
    value: 'auto',
    options: [
      ['auto', 'Find out from the document'],
      ['point', '1,234.50'],
      ['comma', '1.234,50'],
    ],
  },
  {
    key: 'dates',
    label: 'Dates are written as',
    type: 'select',
    value: 'auto',
    options: [
      ['auto', 'Find out from the document'],
      ['day-first', 'Day, month, year'],
      ['month-first', 'Month, day, year'],
      ['year-first', 'Year, month, day'],
    ],
  },
  {
    key: 'join',
    label: 'Join tables that go on over pages',
    type: 'toggle',
    value: true,
    hint: 'Repeated headings are left out',
  },
];
const typed: Field = {
  key: 'values',
  label: 'Write numbers and dates as values',
  type: 'toggle',
  value: true,
  hint: 'Codes, long numbers and leading zeros stay text',
};
const listed: Field = {
  key: 'review',
  label: 'Add a sheet of cells to check',
  type: 'toggle',
  value: true,
  hint: 'Unclear values, and totals that don’t add up',
};
export const tableOptions = (v: Values): TableOptions => ({
  decimal: s(v, 'decimal') as DecimalMark,
  dates: s(v, 'dates') as DateOrder,
  join: b(v, 'join'),
  values: b(v, 'values'),
  review: b(v, 'review'),
});
const office = (id: string, name: string, icon: IconName, aliases: string, summary: string, fields: Field[] = []): Tool =>
  form({
    id,
    name,
    summary,
    icon,
    group: 'Convert',
    aliases,
    kinds: D,
    many: true,
    fields,
    button: 'Convert to PDF',
    build: (v) => {
      const office: OfficeOptions = {};
      if (s(v, 'sheets')) office.sheets = s(v, 'sheets');
      if (s(v, 'range')) office.range = s(v, 'range');
      if (b(v, 'fitWidth')) office.fitWidth = true;
      if (n(v, 'headingRows')) office.headingRows = n(v, 'headingRows');
      if (s(v, 'turned')) office.landscape = v.turned === 'landscape';
      if (b(v, 'notes')) office.notes = true;
      if (b(v, 'hiddenSlides')) office.hiddenSlides = true;
      return { steps: [{ op: 'office-to-pdf', ...(Object.keys(office).length ? { office } : {}) }], pattern: '{stem}.pdf' };
    },
  });

export const tools: Tool[] = [
  ...mediaTools,
  {
    id: 'data-studio',
    view: 'page',
    name: 'Data Studio',
    summary: 'Open, match, review, clean and export spreadsheets and tables',
    icon: 'table',
    group: 'Automate',
    aliases: 'csv tsv xlsx excel reconcile compare spreadsheets exceptions table clean transform',
    kinds: ['document', 'file'],
    many: true,
  },
  {
    id: 'capture',
    view: 'page',
    name: 'Capture and record',
    summary: 'Take screenshots, record your screen, cut out or redact areas, read text and measure',
    icon: 'crop',
    group: 'Images',
    aliases:
      'capture and record screenshot snip screen record annotate blur redact colour picker ruler scroll ocr screen recorder record browser tutorial capture area scrolling screenshot eyedropper capture & record',
    kinds: ['image'],
  },
  {
    id: 'files',
    view: 'page',
    name: 'Files',
    summary: 'Rename, compare, sync, pack and prepare an offline transfer after a preview',
    icon: 'open',
    group: 'Automate',
    aliases: 'rename batch prefix suffix number files compare folders sync archives zip tar offline transfer manifest',
    kinds: ['file'],
    many: true,
  },
  {
    id: 'developer-tools',
    view: 'page',
    name: 'Developer Tools',
    summary: 'Work offline with JSON, text, logs, web previews, test emails and codes',
    icon: 'code',
    group: 'Automate',
    aliases:
      'json studio formatter validator structured data code from typescript json diff xml yaml toml json base64 uuid cron jwt har regex qr barcode developer email sandbox smtp mail testing email testing local mail mail catcher email preview text encoding url unicode lines pipeline uuid v4 v7 unix time timestamp log filter .env compare jwt decoder har inspector design css units gradient html preview wcag contrast ean-13 check image batch labels printable pdf sheets large logs utf-16 windows-1252 iso-8859-1',
    kinds: ['file'],
  },
  {
    id: 'edit-pdf',
    view: 'document',
    mode: 'edit',
    name: 'Edit PDF',
    summary: 'Change existing text and pictures',
    icon: 'pen',
    group: 'Edit PDF',
    aliases: 'modify correct original text typo replace',
    kinds: P,
  },
  {
    id: 'view-pdf',
    view: 'document',
    mode: 'view',
    name: 'Read and search',
    summary: 'View, search and copy from a PDF',
    icon: 'book',
    group: 'Edit PDF',
    aliases: 'open viewer reader find',
    kinds: P,
  },
  {
    id: 'add-content',
    view: 'document',
    mode: 'add',
    name: 'Add text and pictures',
    summary: 'Draw or type your signature, or place text, shapes and pictures',
    icon: 'text',
    group: 'Edit PDF',
    aliases: 'insert type shape arrow logo sign signature initials',
    kinds: P,
  },
  {
    id: 'annotate',
    view: 'document',
    mode: 'annotate',
    name: 'Highlight and comment',
    summary: 'Mark up a document for review',
    icon: 'highlight',
    group: 'Edit PDF',
    aliases: 'note underline strikeout draw ink markup',
    kinds: P,
  },
  {
    id: 'fill-form',
    view: 'document',
    mode: 'form',
    name: 'Fill or build a form',
    summary: 'Complete fields or add new ones',
    icon: 'form',
    group: 'Edit PDF',
    aliases: 'fields checkbox acroform fill & sign fill and sign',
    kinds: P,
  },
  {
    id: 'build-form',
    view: 'page',
    name: 'Build a form',
    summary: 'Suggest and order fields, add sums and checks',
    icon: 'form',
    group: 'Edit PDF',
    aliases: 'create fields tab order tooltip radio list date signature calculate suggest detect acroform',
    kinds: P,
  },
  {
    id: 'fill-copies',
    view: 'page',
    name: 'Fill many copies of a form',
    summary: 'One finished form for every row of a spreadsheet',
    icon: 'table',
    group: 'Edit PDF',
    aliases: 'mail merge bulk xlsx excel csv json xfdf import certificates data',
    kinds: P,
  },
  form({
    id: 'form-data',
    name: 'Form data to a file',
    summary: 'Save the answers in a form as CSV, JSON or XFDF',
    icon: 'form',
    group: 'Edit PDF',
    aliases: 'export fields answers csv json xfdf fdf',
    many: true,
    button: 'Save data',
    fields: [
      {
        key: 'format',
        label: 'Save as',
        type: 'choice',
        value: 'csv',
        options: [
          ['csv', 'CSV'],
          ['json', 'JSON'],
          ['xfdf', 'XFDF'],
        ],
      },
    ],
    build: (v) => ({ steps: [{ op: 'form-data', format: s(v, 'format') as FormDataFormat }], pattern: '{stem}-data.{ext}' }),
  }),
  {
    id: 'redact',
    view: 'document',
    mode: 'redact',
    name: 'Redact',
    summary: 'Permanently remove sensitive content',
    icon: 'redact',
    group: 'Protect and review',
    aliases: 'black out hide censor gdpr',
    kinds: P,
  },
  {
    id: 'find-redact',
    view: 'page',
    name: 'Find and redact',
    summary: 'Review emails, numbers and names, then remove them',
    icon: 'redact',
    group: 'Protect and review',
    aliases: 'pattern search black out pii personal data gdpr iban card phone repeated header whole page',
    kinds: P,
  },
  {
    id: 'organise',
    view: 'document',
    mode: 'pages',
    name: 'Organise pages',
    summary: 'Reorder, rotate, delete and insert pages',
    icon: 'grid',
    group: 'Organise pages',
    aliases: 'move delete remove sort arrange duplicate blank',
    kinds: P,
  },
  form({
    id: 'find-replace',
    name: 'Find and replace text',
    summary: 'Change a word or phrase throughout PDFs',
    icon: 'search',
    group: 'Edit PDF',
    aliases: 'replace all wording',
    many: true,
    button: 'Replace',
    fields: [
      { key: 'find', label: 'Find', type: 'text', value: '' },
      { key: 'replace', label: 'Replace with', type: 'text', value: '', optional: true },
      pages(),
      { key: 'case', label: 'Match case', type: 'toggle', value: false },
      { key: 'whole', label: 'Whole words only', type: 'toggle', value: true },
      {
        key: 'sub',
        label: 'Allow a substitute font',
        type: 'toggle',
        value: false,
        hint: 'Used only when the original font lacks a character',
      },
      {
        key: 'push',
        label: 'Make room below',
        type: 'toggle',
        value: false,
        hint: 'Moves what follows when a paragraph grows',
      },
    ],
    build: (v) => ({
      steps: [
        {
          op: 'find-replace',
          find: String(v.find),
          replace: String(v.replace),
          pages: s(v, 'pages'),
          matchCase: b(v, 'case'),
          wholeWord: b(v, 'whole'),
          allowSubstitute: b(v, 'sub'),
          push: b(v, 'push'),
        },
      ],
      pattern: '{stem}-edited.pdf',
    }),
  }),

  form({
    id: 'merge',
    name: 'Merge',
    summary: 'Join PDFs and pictures into one PDF',
    icon: 'merge',
    group: 'Organise pages',
    aliases: 'join combine append bind together',
    kinds: ['pdf', 'image'],
    many: true,
    min: 2,
    ordered: true,
    button: 'Merge',
    fields: [
      { key: 'outline', label: 'Bookmark each file', type: 'toggle', value: true },
      {
        key: 'even',
        label: 'Start each file on a front page',
        type: 'toggle',
        value: false,
        hint: 'Adds an empty page after files with an odd page count',
      },
      {
        key: 'paper',
        label: 'Pages for pictures',
        type: 'select',
        value: 'original',
        options: [['original', 'Match the picture'], ...paperNames],
      },
    ],
    build: (v, f) => ({ steps: [assemble(f, v)], combine: true, pattern: '{stem}-merged.pdf' }),
  }),
  form({
    id: 'interleave',
    name: 'Combine front and back scans',
    summary: 'Alternate pages from two scans',
    icon: 'layers',
    group: 'Organise pages',
    aliases: 'duplex interleave alternate mix odd even',
    many: true,
    min: 2,
    ordered: true,
    button: 'Combine',
    fields: [
      { key: 'group', label: 'Pages from each file in turn', type: 'number', value: 1, min: 1 },
      {
        key: 'reverse',
        label: 'Later files are in reverse order',
        type: 'toggle',
        value: true,
        hint: 'Usual when a stack is turned over to scan the backs',
      },
      { key: 'first', label: 'First file is in reverse order', type: 'toggle', value: false },
      { key: 'pad', label: 'Fill missing pages with empty ones', type: 'toggle', value: false },
    ],
    build: (v) => ({
      steps: [
        {
          op: 'interleave',
          group: n(v, 'group'),
          reverseOthers: b(v, 'reverse'),
          reverseFirst: b(v, 'first'),
          padMissing: b(v, 'pad'),
        },
      ],
      combine: true,
      pattern: '{stem}-combined.pdf',
    }),
  }),
  form({
    id: 'split',
    name: 'Split',
    summary: 'Divide a PDF into several files',
    icon: 'split',
    group: 'Organise pages',
    aliases: 'separate divide cut burst spreads bookmarks chapters',
    many: true,
    button: 'Split',
    fields: [
      {
        key: 'by',
        label: 'Split by',
        type: 'select',
        value: 'every',
        options: [
          ['every', 'Number of pages'],
          ['ranges', 'Page ranges'],
          ['bookmarks', 'Bookmarks'],
          ['size', 'File size'],
          ['blank-pages', 'Empty separator pages'],
          ['spreads', 'Two-page spreads'],
          ['text-change', 'Changing text, such as an invoice number'],
        ],
      },
      { key: 'count', label: 'Pages in each file', type: 'number', value: 1, min: 1, when: (v) => v.by === 'every' },
      {
        key: 'ranges',
        label: 'Ranges',
        type: 'text',
        value: '1-3; 4-last',
        hint: 'One file per range, separated by semicolons',
        when: (v) => v.by === 'ranges',
      },
      { key: 'depth', label: 'Bookmark level', type: 'number', value: 1, min: 1, when: (v) => v.by === 'bookmarks' },
      {
        key: 'megabytes',
        label: 'Largest file',
        type: 'number',
        decimal: true,
        value: 5,
        min: 0.05,
        step: 0.5,
        unit: 'MB',
        when: (v) => v.by === 'size',
      },
      { key: 'drop', label: 'Leave out the empty pages', type: 'toggle', value: true, when: (v) => v.by === 'blank-pages' },
      {
        key: 'ink',
        label: 'Ignore marks up to',
        type: 'number',
        decimal: true,
        value: 0.05,
        min: 0.01,
        max: 2,
        step: 0.05,
        unit: '%',
        hint: 'Share of the page. Raise it for scans with dust or shadows.',
        when: (v) => v.by === 'blank-pages',
      },
      { key: 'rtl', label: 'Right page comes first', type: 'toggle', value: false, when: (v) => v.by === 'spreads' },
      ...(
        [
          ['x', 'From the left edge', 360, 'Measure the area where the text appears. A new file starts when it changes.'],
          ['y', 'From the top edge', 36, ''],
          ['w', 'Width', 200, ''],
          ['h', 'Height', 60, ''],
        ] as const
      ).map(([key, label, value, hint]): Field => ({
        key,
        label,
        type: 'length',
        value,
        hint,
        min: key === 'w' || key === 'h' ? 5 : 0,
        when: (v) => v.by === 'text-change',
      })),
    ],
    build: (v) => {
      const rules: Record<string, SplitBy> = {
        'text-change': { by: 'text-change', area: { x: n(v, 'x'), y: n(v, 'y'), w: n(v, 'w'), h: n(v, 'h') } },
        every: { by: 'every', pages: n(v, 'count') },
        ranges: {
          by: 'ranges',
          ranges: s(v, 'ranges')
            .split(';')
            .map((r) => r.trim())
            .filter(Boolean),
        },
        bookmarks: { by: 'bookmarks', depth: n(v, 'depth') },
        size: { by: 'size', maxBytes: Math.floor(n(v, 'megabytes') * 1e6) },
        'blank-pages': {
          by: 'blank-pages',
          dropBlank: b(v, 'drop'),
          ink: n(v, 'ink') / 100,
          keep: s(v, 'keep').split(',').filter(Boolean).map(Number),
        },
        spreads: { by: 'spreads', gutter: 0, rightToLeft: b(v, 'rtl') },
      };
      return { steps: [{ op: 'split', rule: rules[s(v, 'by')]! }], pattern: '{stem}-{part}.pdf' };
    },
  }),
  form({
    id: 'extract',
    name: 'Extract pages',
    summary: 'Save selected pages as a new PDF',
    icon: 'extract',
    group: 'Organise pages',
    aliases: 'pull take keep subset',
    many: true,
    button: 'Extract',
    fields: [{ ...pages('Pages to keep', 'Kept in the order you type, such as 3, 1-2'), value: '1' } as Field],
    build: (v) => ({ steps: [{ op: 'keep-pages', pages: s(v, 'pages') }], pattern: '{stem}-pages.pdf' }),
  }),
  form({
    id: 'remove-pages',
    name: 'Remove pages',
    summary: 'Delete pages you don’t need',
    icon: 'trash',
    group: 'Organise pages',
    aliases: 'delete drop',
    many: true,
    button: 'Remove pages',
    fields: [{ ...pages('Pages to remove'), value: '1' } as Field],
    build: (v) => ({ steps: [{ op: 'delete-pages', pages: s(v, 'pages') }], pattern: '{stem}-edited.pdf' }),
  }),
  form({
    id: 'rotate-pdf',
    name: 'Rotate pages',
    summary: 'Turn sideways or upside-down pages',
    icon: 'rotate',
    group: 'Organise pages',
    aliases: 'turn orientation',
    many: true,
    button: 'Rotate',
    fields: [
      pages(),
      {
        key: 'degrees',
        label: 'Turn',
        type: 'choice',
        value: '90',
        options: [
          ['270', 'Left'],
          ['90', 'Right'],
          ['180', 'Upside down'],
        ],
      },
    ],
    build: (v) => ({
      steps: [{ op: 'rotate-pages', pages: s(v, 'pages'), degrees: n(v, 'degrees') }],
      pattern: '{stem}-rotated.pdf',
    }),
  }),
  form({
    id: 'crop-pdf',
    name: 'Crop pages',
    summary: 'Trim margins by hand or automatically',
    icon: 'crop',
    group: 'Organise pages',
    aliases: 'trim margins cut',
    many: true,
    button: 'Crop',
    caution: 'Cropped content is hidden, not deleted. Use Redact to remove it.',
    fields: [
      pages(),
      { key: 'auto', label: 'Trim to the content', type: 'toggle', value: true },
      { key: 'margin', label: 'Margin to leave', type: 'length', value: 12, min: 0, when: (v) => b(v, 'auto') },
      ...(['left', 'top', 'right', 'bottom'] as const).map((k): Field => ({
        key: k,
        label: `Trim ${k}`,
        type: 'length',
        value: 0,
        min: 0,
        when: (v) => !b(v, 'auto'),
      })),
    ],
    build: (v) => ({
      steps: [
        b(v, 'auto')
          ? { op: 'auto-trim', pages: s(v, 'pages'), margin: n(v, 'margin') }
          : {
              op: 'crop-pages',
              pages: s(v, 'pages'),
              left: n(v, 'left'),
              top: n(v, 'top'),
              right: n(v, 'right'),
              bottom: n(v, 'bottom'),
            },
      ],
      pattern: '{stem}-cropped.pdf',
    }),
  }),
  form({
    id: 'page-size',
    name: 'Change page size',
    summary: 'Fit pages to A4, Letter or another size',
    icon: 'page',
    group: 'Organise pages',
    aliases: 'resize scale paper a4 letter',
    many: true,
    button: 'Resize pages',
    fields: [
      pages(),
      paper(),
      turned,
      {
        key: 'fit',
        label: 'Content',
        type: 'choice',
        value: 'fit',
        options: [
          ['fit', 'Fit'],
          ['fill', 'Fill'],
          ['centre', 'Actual size'],
        ],
      },
    ],
    build: (v) => {
      const [width, height] = sheet(v);
      return {
        steps: [{ op: 'resize-pages', pages: s(v, 'pages'), width, height, fit: s(v, 'fit') as PageFit }],
        pattern: '{stem}-resized.pdf',
      };
    },
  }),
  form({
    id: 'imposition',
    name: 'Several pages per sheet',
    summary: 'Handouts, booklets and posters',
    icon: 'nup',
    group: 'Organise pages',
    aliases: 'n-up 2-up booklet poster handout tile imposition',
    many: true,
    button: 'Create',
    fields: [
      {
        key: 'kind',
        label: 'Layout',
        type: 'choice',
        value: 'nup',
        options: [
          ['nup', 'Handout'],
          ['booklet', 'Booklet'],
          ['poster', 'Poster'],
        ],
      },
      paper('Sheet size'),
      { ...turned, value: 'landscape' } as Field,
      { key: 'columns', label: 'Columns', type: 'number', value: 2, min: 1, when: (v) => v.kind !== 'booklet' },
      { key: 'rows', label: 'Rows', type: 'number', value: 1, min: 1, when: (v) => v.kind !== 'booklet' },
      { key: 'gap', label: 'Gap or overlap', type: 'length', value: 8.5, min: 0, when: (v) => v.kind !== 'booklet' },
      { key: 'marks', label: 'Cut marks', type: 'toggle', value: true, when: (v) => v.kind === 'poster' },
      { key: 'rtl', label: 'Read right to left', type: 'toggle', value: false, when: (v) => v.kind === 'booklet' },
    ],
    build: (v) => {
      const [width, height] = sheet(v),
        at = { columns: n(v, 'columns'), rows: n(v, 'rows'), width, height };
      return {
        steps: [
          v.kind === 'booklet'
            ? { op: 'booklet', width, height, rightToLeft: b(v, 'rtl') }
            : v.kind === 'poster'
              ? { op: 'poster', ...at, overlap: n(v, 'gap'), cutMarks: b(v, 'marks') }
              : { op: 'n-up', ...at, gap: n(v, 'gap') },
        ],
        pattern: `{stem}-${s(v, 'kind') === 'nup' ? 'handout' : s(v, 'kind')}.pdf`,
      };
    },
  }),
  form({
    id: 'new-pdf',
    name: 'New PDF',
    summary: 'Start with empty or squared pages',
    icon: 'plus-page',
    group: 'Organise pages',
    aliases: 'blank create empty grid graph',
    kinds: [],
    blank: true,
    button: 'Create',
    fields: [
      paper(),
      turned,
      { key: 'count', label: 'Pages', type: 'number', value: 1, min: 1 },
      { key: 'grid', label: 'Squared paper', type: 'toggle', value: false },
      { key: 'spacing', label: 'Square size', type: 'length', value: 14.17, min: 5, when: (v) => b(v, 'grid') },
    ],
    build: (v) => {
      const [width, height] = sheet(v);
      return {
        steps: [{ op: 'blank-document', width, height, pages: n(v, 'count'), grid: b(v, 'grid') ? n(v, 'spacing') : undefined }],
        pattern: 'Untitled.pdf',
      };
    },
  }),
  form({
    id: 'number-pages',
    name: 'Page numbers',
    summary: 'Number pages, with Bates numbering',
    icon: 'hash',
    group: 'Edit PDF',
    aliases: 'bates header footer numbering',
    many: true,
    button: 'Add numbers',
    fields: [
      { key: 'text', label: 'Text', type: 'text', value: '{page} / {total}', hint: '{page}, {total} and {bates} are filled in' },
      pages(),
      { key: 'position', label: 'Position', type: 'anchor', value: 'bottom' },
      { key: 'start', label: 'First number', type: 'number', value: 1, min: 0 },
      {
        key: 'across',
        label: 'Carry on from file to file',
        type: 'toggle',
        value: false,
        hint: 'The next file begins where the one before it ended',
      },
      {
        key: 'style',
        label: 'Style',
        type: 'choice',
        value: 'arabic',
        options: [
          ['arabic', '1, 2, 3'],
          ['roman-lower', 'i, ii, iii'],
          ['roman-upper', 'I, II, III'],
        ],
      },
      {
        key: 'digits',
        label: 'Bates digits',
        type: 'number',
        value: 6,
        min: 1,
        max: 18,
        when: (v) => s(v, 'text').includes('{bates}'),
      },
      { key: 'size', label: 'Text size', type: 'number', decimal: true, value: 10, min: 1, max: 1000, unit: 'pt' },
      { key: 'margin', label: 'Distance from the edge', type: 'length', value: 28, min: 0 },
      { key: 'colour', label: 'Colour', type: 'colour', value: '#333333' },
    ],
    build: (v) => ({
      steps: [
        {
          op: 'stamp',
          pages: s(v, 'pages'),
          text: s(v, 'text'),
          position: s(v, 'position') as Anchor,
          size: n(v, 'size'),
          margin: n(v, 'margin'),
          colour: s(v, 'colour'),
          start: n(v, 'start'),
          style: s(v, 'style') as NumberStyle,
          digits: n(v, 'digits'),
          across: b(v, 'across'),
        },
      ],
      pattern: '{stem}-numbered.pdf',
    }),
  }),
  form({
    id: 'page-labels',
    name: 'Page labels',
    summary: 'Show i, ii, iii or A-1 in page lists',
    icon: 'hash',
    group: 'Edit PDF',
    aliases: 'roman numerals logical numbers sections front matter',
    button: 'Set labels',
    caution: 'Labels appear in page lists and navigation. Use Page numbers to print them on the pages.',
    fields: [
      { key: 'from', label: 'Starting at page', type: 'number', value: 1, min: 1 },
      {
        key: 'style',
        label: 'Style',
        type: 'select',
        value: 'roman-lower',
        options: [
          ['arabic', '1, 2, 3'],
          ['roman-lower', 'i, ii, iii'],
          ['roman-upper', 'I, II, III'],
        ],
      },
      { key: 'prefix', label: 'Text before the number', type: 'text', value: '', optional: true, placeholder: 'For example A-' },
      { key: 'start', label: 'First number', type: 'number', value: 1, min: 1 },
    ],
    build: (v) => ({
      steps: [
        {
          op: 'set-page-labels',
          from: n(v, 'from') - 1,
          style: s(v, 'style') as NumberStyle,
          prefix: String(v.prefix ?? ''),
          start: n(v, 'start'),
        },
      ],
      pattern: '{stem}-labelled.pdf',
    }),
  }),
  form({
    id: 'watermark-pdf',
    name: 'Watermark PDF',
    summary: 'Stamp text across pages',
    icon: 'stamp',
    group: 'Edit PDF',
    aliases: 'draft confidential overlay stamp',
    many: true,
    button: 'Add watermark',
    fields: [
      { key: 'text', label: 'Text', type: 'text', value: 'Draft' },
      pages(),
      { key: 'position', label: 'Position', type: 'anchor', value: 'centre' },
      { key: 'size', label: 'Text size', type: 'number', decimal: true, value: 64, min: 1, max: 1000, unit: 'pt' },
      { key: 'angle', label: 'Angle', type: 'number', decimal: true, value: 45, min: -180, max: 180, unit: '°' },
      { key: 'opacity', label: 'Strength', type: 'number', decimal: true, value: 20, min: 1, max: 100, unit: '%' },
      { key: 'colour', label: 'Colour', type: 'colour', value: '#7a7a7a' },
      { key: 'tile', label: 'Repeat across the page', type: 'toggle', value: false },
    ],
    build: (v) => ({
      steps: [
        {
          op: 'stamp',
          pages: s(v, 'pages'),
          text: s(v, 'text'),
          position: s(v, 'position') as Anchor,
          size: n(v, 'size'),
          margin: 36,
          colour: s(v, 'colour'),
          opacity: n(v, 'opacity') / 100,
          angle: n(v, 'angle'),
          tile: b(v, 'tile'),
        },
      ],
      pattern: '{stem}-watermarked.pdf',
    }),
  }),
  form({
    id: 'picture-watermark',
    name: 'Picture watermark for PDF',
    summary: 'Put a logo or stamp on pages',
    icon: 'image',
    group: 'Edit PDF',
    aliases: 'logo stamp letterhead background overlay image',
    many: true,
    button: 'Add picture',
    extra: { label: 'Picture', hint: 'PNG pictures keep their transparent parts.', kinds: ['image'] },
    fields: [
      pages(),
      { key: 'position', label: 'Position', type: 'anchor', value: 'centre', when: (v) => !b(v, 'tile') },
      {
        key: 'width',
        label: 'Width',
        type: 'number',
        decimal: true,
        value: 40,
        min: 1,
        max: 100,
        unit: '%',
        hint: 'Of the page',
      },
      { key: 'opacity', label: 'Strength', type: 'number', decimal: true, value: 20, min: 1, max: 100, unit: '%' },
      { key: 'angle', label: 'Angle', type: 'number', decimal: true, value: 0, min: -180, max: 180, unit: '°' },
      { key: 'margin', label: 'Distance from the edge', type: 'length', value: 28, min: 0 },
      { key: 'tile', label: 'Repeat across the page', type: 'toggle', value: false },
      {
        key: 'behind',
        label: 'Behind the content',
        type: 'toggle',
        value: false,
        hint: 'Scanned pages hide what lies behind them',
      },
    ],
    build: (v) => ({
      steps: [
        {
          op: 'stamp-image',
          input: 1,
          pages: s(v, 'pages'),
          position: s(v, 'position') as Anchor,
          width: n(v, 'width') / 100,
          margin: n(v, 'margin'),
          opacity: n(v, 'opacity') / 100,
          angle: n(v, 'angle'),
          tile: b(v, 'tile'),
          behind: b(v, 'behind'),
        },
      ],
      pattern: '{stem}-watermarked.pdf',
    }),
  }),
  form({
    id: 'comments',
    name: 'List comments',
    summary: 'Save all comments, answers and decisions',
    icon: 'note',
    group: 'Protect and review',
    aliases: 'annotations review summary export xfdf csv replies',
    many: true,
    button: 'Save comments',
    fields: [
      {
        key: 'format',
        label: 'Save as',
        type: 'select',
        value: 'pdf',
        options: [
          ['pdf', 'Summary as PDF'],
          ['csv', 'List as CSV'],
          ['markdown', 'Text with headings'],
          ['xfdf', 'XFDF for other programs'],
        ],
      },
    ],
    build: (v) => ({
      steps: [{ op: 'export-comments', format: s(v, 'format') as CommentFormat }],
      pattern: '{stem}-comments.{ext}',
    }),
  }),
  form({
    id: 'pdf-details',
    name: 'Title and details',
    summary: 'Edit title, author, subject and keywords',
    icon: 'info',
    group: 'Edit PDF',
    aliases: 'metadata properties author language',
    many: true,
    button: 'Save details',
    fields: [
      ...(
        [
          ['title', 'Title'],
          ['author', 'Author'],
          ['subject', 'Subject'],
          ['keywords', 'Keywords'],
        ] as const
      ).map(([key, label]): Field => ({ key, label, type: 'text', value: '', optional: true, placeholder: 'Leave unchanged' })),
      { key: 'language', label: 'Language', type: 'text', value: '', optional: true, placeholder: 'For example en-IE' },
      { key: 'clear', label: 'Clear the fields left empty', type: 'toggle', value: false },
    ],
    build: (v) => {
      const f = (k: string) => (s(v, k) || b(v, 'clear') ? s(v, k) : undefined);
      return {
        steps: [
          {
            op: 'pdf-info',
            title: f('title'),
            author: f('author'),
            subject: f('subject'),
            keywords: f('keywords'),
            language: s(v, 'language') || undefined,
          },
        ],
        pattern: '{stem}-edited.pdf',
      };
    },
  }),
  form({
    id: 'flatten',
    name: 'Flatten',
    summary: 'Make comments and form entries permanent',
    icon: 'flatten',
    group: 'Edit PDF',
    aliases: 'merge layers lock form print',
    many: true,
    button: 'Flatten',
    fields: [
      { key: 'notes', label: 'Comments and drawings', type: 'toggle', value: true },
      { key: 'forms', label: 'Form fields', type: 'toggle', value: true },
    ],
    build: (v) => ({
      steps: [{ op: 'flatten', annotations: b(v, 'notes'), forms: b(v, 'forms') }],
      pattern: '{stem}-flattened.pdf',
    }),
  }),
  form({
    id: 'compress-pdf',
    name: 'Compress PDF',
    summary: 'Make a PDF smaller, or fit a size limit',
    icon: 'compress',
    group: 'Edit PDF',
    aliases: 'shrink reduce smaller under 200 kb email optimise size',
    many: true,
    button: 'Compress',
    fields: [
      {
        key: 'preset',
        label: 'Compression',
        type: 'select',
        value: 'screen',
        options: [
          ['lossless', 'Lossless'],
          ['high', 'Highest quality · 300 DPI'],
          ['print', 'High quality · 300 DPI'],
          ['scan', 'Scanned pages · 200 DPI'],
          ['screen', 'Recommended · 150 DPI'],
          ['email', 'Email · 120 DPI'],
          ['smallest', 'Strong · 96 DPI'],
          ['extreme', 'Extreme · 60 DPI'],
          ['target', 'Custom target size'],
          ['reconstruct', 'Rebuild as page images'],
        ],
        hint: 'Text and drawings stay sharp, except in rebuilt pages',
      },
      {
        key: 'limit',
        label: 'Size limit',
        type: 'limit',
        value: null,
        common: true,
        hint: 'Choose the clearest tested result within this size. Optional except in custom target mode.',
      },
      {
        key: 'approve',
        label: 'I agree to turn pages into images',
        type: 'toggle',
        value: false,
        when: (v) => v.preset === 'reconstruct',
        hint: 'Searchable text, links, forms and bookmarks will be lost. Small print may blur. Keep the original.',
      },
      {
        key: 'recognise',
        label: 'Recognise text in the new pages',
        type: 'toggle',
        value: false,
        when: (v) => v.preset === 'reconstruct',
        hint: 'Makes them searchable again. Recognised words can have mistakes.',
      },
      {
        key: 'languages',
        label: 'Languages in the document',
        type: 'languages',
        value: ['eng'],
        when: (v) => v.preset === 'reconstruct' && v.recognise === true,
      },
      {
        key: 'dpi',
        type: 'number',
        label: 'Image resolution',
        unit: 'DPI',
        value: null,
        optional: true,
        advanced: true,
        min: 36,
        max: 1200,
        when: (v) => v.preset !== 'lossless',
        hint: 'Leave blank to use the preset. With a size limit, this is the lowest allowed.',
      },
      {
        key: 'quality',
        type: 'number',
        label: 'JPEG quality',
        value: null,
        min: 1,
        max: 100,
        optional: true,
        advanced: true,
        when: (v) => v.preset !== 'lossless',
        hint: 'Higher values keep more detail. With a size limit, this is the lowest allowed.',
      },
    ],
    build: (v) => ({
      steps: [
        {
          op: 'compress-pdf',
          preset: (v.preset === 'extreme' ? 'smallest' : v.preset === 'target' ? 'screen' : s(v, 'preset')) as Preset,
          maxBytes: some(v, 'limit'),
          ...(v.preset === 'lossless'
            ? {}
            : {
                dpi: some(v, 'dpi') ?? (v.preset === 'extreme' ? 60 : undefined),
                quality: some(v, 'quality') ?? (v.preset === 'extreme' ? 32 : undefined),
              }),
        },
        ...(v.preset === 'reconstruct' && b(v, 'recognise')
          ? [{ op: 'ocr', languages: v.languages as string[], mode: 'missing' } as const]
          : []),
      ],
      pattern: '{stem}-compressed.pdf',
    }),
  }),
  simple(
    'grayscale-pdf',
    'PDF to greyscale',
    'Remove colour, keeping text sharp',
    'contrast',
    'Edit PDF',
    'black white grey gray ink',
    'Convert',
    { op: 'grayscale-pdf' },
    '{stem}-greyscale.pdf',
  ),
  form({
    id: 'repair-pdf',
    name: 'Repair PDF',
    summary: 'Recover pages from a damaged file',
    icon: 'repair',
    group: 'Edit PDF',
    aliases: 'fix broken corrupt recover',
    many: true,
    button: 'Repair',
    fields: [
      { key: 'report', label: 'Also save a report', type: 'toggle', value: false, hint: 'What was found and what is missing' },
    ],
    build: (v) => ({ steps: [{ op: 'repair-pdf', report: b(v, 'report') }], pattern: '{stem}-repaired.{ext}' }),
  }),
  form({
    id: 'ocr',
    name: 'Recognise text',
    summary: 'Make scans searchable',
    icon: 'scan-text',
    group: 'Convert',
    aliases: 'ocr make searchable scan text recognition',
    many: true,
    button: 'Recognise text',
    fields: [...reading(), { key: 'replace', label: 'Redo earlier recognition', type: 'toggle', value: false }],
    build: (v) => ({
      steps: [{ op: 'ocr', ...asked(v), pages: choices(v.pages as string[]), mode: b(v, 'replace') ? 'replace' : 'missing' }],
      pattern: '{stem}-searchable.pdf',
    }),
  }),

  {
    id: 'review-ocr',
    view: 'review',
    name: 'Check recognised text',
    summary: 'Correct uncertain words before saving',
    icon: 'checklist',
    group: 'Convert',
    aliases: 'ocr review correct proofread uncertain words confidence',
    kinds: ['pdf'],
  },
  form({
    id: 'ocr-data',
    name: 'Text and positions from scans',
    summary: 'Text, tables of words, web pages or Word documents',
    icon: 'scan-text',
    group: 'Convert',
    aliases: 'ocr hocr tsv json markdown html docx word data recognise receipt',
    kinds: ['pdf', 'image'],
    many: true,
    button: 'Recognise text',
    fields: [
      {
        key: 'format',
        label: 'Result',
        type: 'select',
        value: 'text',
        options: [
          ['text', 'Plain text'],
          ['hocr', 'hOCR, text with layout'],
          ['tsv', 'TSV, one word per row with confidence'],
          ['json', 'JSON, words with places and confidence'],
          ['markdown', 'Markdown'],
          ['html', 'Web page'],
          ['docx', 'Word document'],
        ],
      },
      ...reading().filter((f) => f.key !== 'pages'),
    ],
    build: (v) => ({
      steps: [{ op: 'ocr-data', ...asked(v), format: s(v, 'format') as OcrFormat }],
      pattern: '{stem}-{part}.{ext}',
    }),
  }),
  form({
    id: 'archive-pdf',
    name: 'PDF for archiving',
    summary: 'PDF/A-2b, readable for decades',
    icon: 'layers',
    group: 'Convert',
    aliases: 'pdf/a pdfa pdf-a long term preservation iso 19005',
    many: true,
    button: 'Create archive copy',
    caution: 'Scripts, attachments and media are removed, and you’ll see what changed.',
    fields: [
      {
        key: 'sub',
        label: 'Allow similar fonts',
        type: 'toggle',
        value: false,
        hint: 'Embeds matching fonts when Helvetica, Times or Courier are missing',
      },
    ],
    build: (v) => ({ steps: [{ op: 'archive-pdf', allowSubstitute: b(v, 'sub') }], pattern: '{stem}-archive.pdf' }),
  }),
  form({
    id: 'key-sentences',
    name: 'Key sentences',
    summary: 'The most typical sentences, quoted with pages',
    icon: 'highlight',
    group: 'Convert',
    aliases: 'summary summarise summarize digest overview extract',
    many: true,
    button: 'Find key sentences',
    caution: 'These are exact quotes chosen by shared wording, not a written summary. Check the document before relying on them.',
    fields: [
      { key: 'count', label: 'Sentences', type: 'number', value: 8, min: 1 },
      {
        key: 'parts',
        label: 'This many for every part',
        type: 'toggle',
        value: false,
        hint: 'A longer overview, under the headings of the document or for every five pages',
      },
    ],
    build: (v) => ({
      steps: [{ op: 'key-sentences', count: n(v, 'count'), byPart: b(v, 'parts') }],
      pattern: '{stem}-key-sentences.md',
    }),
  }),
  form({
    id: 'ask-pdf',
    name: 'Ask a document',
    summary: 'Passages that share the most with a question',
    icon: 'search',
    group: 'Convert',
    aliases: 'question answer find passage quote research where',
    many: true,
    button: 'Find passages',
    caution: 'You get exact quotes with their pages, ranked by shared words. Nothing is written or answered for you.',
    fields: [
      {
        key: 'question',
        label: 'Question',
        type: 'text',
        value: '',
        lines: 3,
        placeholder: 'When does the contract end?',
        hint: 'Use the language and the words of the document',
      },
      { key: 'count', label: 'Passages', type: 'number', value: 5, min: 1 },
    ],
    build: (v) => ({
      steps: [{ op: 'find-passages', question: s(v, 'question'), count: n(v, 'count') }],
      pattern: '{stem}-passages.md',
    }),
  }),
  form({
    id: 'translate',
    name: 'Translate',
    summary: 'PDF, text and Markdown, translated on this computer',
    icon: 'convert',
    group: 'Convert',
    aliases: 'translation language bilingual english german french spanish bengali arabic chinese',
    kinds: ['pdf', 'document'],
    many: true,
    button: 'Translate',
    caution: 'Small local models make mistakes. Have somebody who reads both languages check contracts, forms and medical texts.',
    fields: [
      { key: 'pair', label: 'Languages', type: 'translation', value: ['en', 'de'] },
      {
        key: 'format',
        label: 'Result',
        type: 'select',
        value: 'bilingual',
        options: [
          ['bilingual', 'Side by side, web page'],
          ['bilingual-docx', 'Side by side, Word document'],
          ['markdown', 'Markdown'],
          ['text', 'Plain text'],
        ],
        hint: 'Side by side marks sentences that need a look',
      },
    ],
    build: (v) => {
      const [from = '', to = ''] = v.pair as string[];
      return {
        steps: [{ op: 'translate', from, to, format: s(v, 'format') as TranslationFormat }],
        pattern: `{stem}-${to}.{ext}`,
      };
    },
  }),
  {
    id: 'scan',
    view: 'scan',
    name: 'Scan from a device',
    summary: 'Use a scanner connected to this computer',
    icon: 'scan',
    group: 'Convert',
    aliases: 'scanner sane twain wia feeder duplex flatbed paper',
    kinds: [],
  },
  form({
    id: 'images-to-pdf',
    name: 'Images to PDF',
    summary: 'Turn pictures or phone scans into a PDF',
    icon: 'page',
    group: 'Convert',
    aliases: 'jpg png heic webp photo scan scanner receipt',
    kinds: I,
    many: true,
    ordered: true,
    button: 'Create PDF',
    fields: [
      {
        key: 'paper',
        label: 'Page size',
        type: 'select',
        value: 'a4',
        options: [['original', 'Match each picture'], ...paperNames],
      },
      { key: 'margin', label: 'Margin', type: 'length', value: 0, min: 0 },
      ...scanFields,
      { key: 'ocr', label: 'Recognise text', type: 'toggle', value: false, hint: 'Makes the PDF searchable' },
      ...reading((v) => b(v, 'ocr')).filter((f) => f.key !== 'pages'),
    ],
    build: (v, f) => ({
      steps: [assemble(f, v), ...(b(v, 'ocr') ? [{ op: 'ocr', ...asked(v), mode: 'missing' } satisfies Operation] : [])],
      combine: true,
      pattern: '{stem}.pdf',
    }),
  }),
  office(
    'office-to-pdf',
    'Documents to PDF',
    'doc',
    'word excel powerpoint docx xlsx pptx odt rtf office',
    'Turn documents into PDFs on this computer',
  ),
  office(
    'sheets-to-pdf',
    'Spreadsheet to PDF',
    'table',
    'excel xlsx xls ods csv print range area fit width landscape headings',
    'Choose the sheets, cells and page direction',
    [
      {
        key: 'sheets',
        label: 'Sheets',
        type: 'text',
        value: '',
        optional: true,
        placeholder: 'All visible sheets',
        hint: 'Names or numbers, separated by commas',
      },
      {
        key: 'range',
        label: 'Cells to print',
        type: 'text',
        value: '',
        optional: true,
        placeholder: 'As set in the file',
        hint: 'For example A1:F40',
      },
      {
        key: 'turned',
        label: 'Orientation',
        type: 'select',
        value: '',
        options: [
          ['', 'As set in the file'],
          ['portrait', 'Portrait'],
          ['landscape', 'Landscape'],
        ],
      },
      { key: 'fitWidth', label: 'Fit all columns on the page width', type: 'toggle', value: false },
      {
        key: 'headingRows',
        label: 'Heading rows on every page',
        type: 'number',
        value: 0,
        min: 0,
        max: 20,
        hint: '0 keeps what the file says',
      },
    ],
  ),
  office(
    'slides-to-pdf',
    'Slides to PDF',
    'slides',
    'powerpoint pptx ppt odp notes hidden speaker presentation',
    'With or without notes and hidden slides',
    [
      { key: 'notes', label: 'Add pages with speaker notes', type: 'toggle', value: false },
      { key: 'hiddenSlides', label: 'Include hidden slides', type: 'toggle', value: false },
    ],
  ),
  form({
    id: 'markdown-to-pdf',
    name: 'Markdown to PDF',
    summary: 'README files, notes and reports as PDF, Word document, web page or pictures',
    icon: 'doc',
    group: 'Convert',
    aliases:
      'md markdown readme md to pdf mdown commonmark github notes documentation markdown to word docx html markdown to html png',
    beside: {
      label: 'Pictures and sources the files refer to',
      hint: 'Only files you choose here are used. Lists of sources are .bib or .json, numbers for charts .csv or .json, shapes for maps .geojson, and a style file .css. Nothing is loaded from the internet.',
      kinds: ['image', 'file'],
    },
    kinds: D,
    many: true,
    button: (v) => (v.to === 'pdf' ? 'Convert to PDF' : 'Convert'),
    caution: (v) => publish.losses(String(v.to)).join('. '),
    follow: publish.follow,
    kept: publish.kept,
    fields: publish.fields,
    build: (v, _, beside = []) => publish.plan(v, beside.length),
  }),
  {
    id: 'markdown-studio',
    view: 'page',
    name: 'Markdown Studio',
    summary: 'Write and read Markdown documents with tables, lists and a live preview',
    icon: 'markdown',
    group: 'Convert',
    aliases: 'md markdown editor write readme notes source preview outline mdown',
    kinds: D,
  },
  form({
    id: 'text-to-pdf',
    name: 'Web page or text to PDF',
    summary: 'HTML, Markdown and plain text files',
    icon: 'code',
    group: 'Convert',
    aliases: 'html markdown md txt saved page offline',
    beside: {
      label: 'Pictures and styles of a saved web page',
      hint: 'Only files you choose here are used. Nothing is loaded from the internet.',
      kinds: ['image', 'document'],
    },
    kinds: D,
    many: true,
    button: 'Convert to PDF',
    fields: [paper(), turned, { key: 'margin', label: 'Margin', type: 'length', value: 56.7, min: 0 }],
    build: (v, _, beside = []) => {
      const [width, height] = sheet(v),
        files = beside.map((_, i) => i + 1);
      return {
        steps: [{ op: 'markup-to-pdf', width, height, margin: n(v, 'margin'), ...(files.length ? { files } : {}) }],
        pattern: '{stem}.pdf',
      };
    },
  }),
  images('pdf-to-jpg', 'jpeg', 'JPG', 'jpeg picture export pages'),
  images('pdf-to-png', 'png', 'PNG', 'picture export pages transparent'),
  images('pdf-to-webp', 'webp', 'WebP', 'picture export pages web'),
  simple(
    'extract-images',
    'Extract pictures',
    'Save the original pictures inside a PDF',
    'extract',
    'Convert',
    'photos embedded',
    'Extract',
    { op: 'extract-images' },
    '{stem}-{part}.{ext}',
  ),
  form({
    id: 'pdf-to-word',
    name: 'PDF to Word',
    summary: 'Editable paragraphs, lists, tables and pictures',
    icon: 'doc',
    group: 'Convert',
    aliases: 'docx',
    many: true,
    button: 'Convert',
    fields: [look],
    build: (v) => ({ steps: [{ op: 'pdf-to-docx', look: s(v, 'look') as PageLook }], pattern: '{stem}.docx' }),
  }),
  form({
    id: 'pdf-to-excel',
    name: 'PDF to Excel',
    summary: 'Tables become spreadsheet cells',
    icon: 'table',
    group: 'Convert',
    aliases: 'xlsx spreadsheet',
    many: true,
    button: 'Convert',
    fields: [...tableFields, typed, listed],
    build: (v) => ({ steps: [{ op: 'pdf-to-xlsx', tables: tableOptions(v) }], pattern: '{stem}.xlsx' }),
  }),
  {
    id: 'tables',
    view: 'tables',
    name: 'Choose tables in a PDF',
    summary: 'Mark tables, move column lines, check the cells',
    icon: 'table',
    group: 'Convert',
    aliases: 'xlsx csv excel columns area region extract merged totals',
    kinds: P,
  },
  form({
    id: 'pdf-to-csv',
    name: 'PDF to CSV',
    summary: 'Tables as plain data',
    icon: 'table',
    group: 'Convert',
    aliases: 'data',
    many: true,
    button: 'Convert',
    fields: [...tableFields],
    build: (v) => ({
      steps: [{ op: 'pdf-to-csv', tables: { ...tableOptions(v), values: false } }],
      pattern: '{stem}-{part}.csv',
    }),
  }),
  form({
    id: 'pdf-to-powerpoint',
    name: 'PDF to PowerPoint',
    summary: 'One slide per page with editable text',
    icon: 'slides',
    group: 'Convert',
    aliases: 'pptx slides',
    many: true,
    button: 'Convert',
    fields: [
      {
        key: 'background',
        label: 'Keep other drawings as a background',
        type: 'toggle',
        value: true,
        hint: 'Text, tables, pictures and plain shapes stay editable on top of it',
      },
    ],
    build: (v) => ({ steps: [{ op: 'pdf-to-pptx', background: b(v, 'background') }], pattern: '{stem}.pptx' }),
  }),
  simple(
    'pdf-to-text',
    'PDF to text',
    'Just the words',
    'text',
    'Convert',
    'txt plain extract copy',
    'Convert',
    { op: 'pdf-to-text' },
    '{stem}.txt',
  ),
  form({
    id: 'pdf-to-markdown',
    name: 'PDF to Markdown',
    summary: 'Headings, lists and tables as Markdown',
    icon: 'code',
    group: 'Convert',
    aliases: 'md notes',
    many: true,
    button: 'Convert',
    fields: [{ key: 'pictures', label: 'Put pictures into the file', type: 'toggle', value: false }],
    build: (v) => ({ steps: [{ op: 'pdf-to-markdown', pictures: b(v, 'pictures') }], pattern: '{stem}.md' }),
  }),
  form({
    id: 'pdf-to-html',
    name: 'PDF to web page',
    summary: 'One HTML file with its pictures inside',
    icon: 'code',
    group: 'Convert',
    aliases: 'html',
    many: true,
    button: 'Convert',
    fields: [look],
    build: (v) => ({ steps: [{ op: 'pdf-to-html', look: s(v, 'look') as PageLook }], pattern: '{stem}.html' }),
  }),

  {
    id: 'resize-image',
    view: 'image',
    panel: 'resize',
    name: 'Resize image',
    summary: 'Exact pixels, print size or percentage',
    icon: 'resize',
    group: 'Images',
    aliases: 'scale dimensions id passport photo width height upscale enlarge',
    kinds: I,
  },
  {
    id: 'compress-image',
    view: 'compress',
    name: 'Compress image',
    summary: 'Without loss, or under an exact size',
    icon: 'compress',
    group: 'Images',
    aliases: 'shrink reduce smaller under 200 kb target size optimise',
    kinds: I,
  },
  {
    id: 'convert',
    view: 'image',
    panel: 'export',
    name: 'Convert',
    summary: 'JPG, PNG, WebP, AVIF and more',
    icon: 'convert',
    group: 'Images',
    aliases: 'heic format jpg png webp avif svg tiff ico change',
    kinds: I,
  },
  {
    id: 'crop-image',
    view: 'image',
    panel: 'crop',
    name: 'Crop image',
    summary: 'Trim to a shape or ratio',
    icon: 'crop',
    group: 'Images',
    aliases: 'cut trim ratio square',
    kinds: I,
  },
  {
    id: 'scan-page',
    view: 'image',
    panel: 'page',
    name: 'Straighten a page photo',
    summary: 'Flatten a photographed page and remove shadows',
    icon: 'scan',
    group: 'Images',
    aliases: 'scan scanner perspective corners receipt document whiteboard deskew keystone',
    kinds: I,
  },
  form({
    id: 'clean-scans',
    name: 'Clean up scans',
    summary: 'White paper and even light for many pictures',
    icon: 'contrast',
    group: 'Images',
    aliases: 'scan shadow receipt perspective black white threshold',
    kinds: I,
    many: true,
    button: 'Clean up',
    fields: [
      { ...scanFields[0]!, value: true } as Field,
      { ...scanFields[1]!, value: 'colour' } as Field,
      {
        key: 'format',
        label: 'Save as',
        type: 'choice',
        value: 'jpeg',
        options: [
          ['jpeg', 'JPG'],
          ['png', 'PNG'],
        ],
      },
    ],
    build: (v) => ({
      steps: [
        { op: 'orient', mode: 'auto' },
        ...(b(v, 'straighten') ? [{ op: 'straighten-page' } satisfies Operation] : []),
        { op: 'clean-page', look: s(v, 'look') as ScanLook },
        { op: 'metadata', policy: 'remove-personal' },
        { op: 'encode', format: s(v, 'format') as ImageFormat, quality: v.format === 'jpeg' ? 88 : undefined },
      ],
      pattern: '{stem}-clean.{ext}',
    }),
  }),
  {
    id: 'rotate-image',
    view: 'image',
    panel: 'rotate',
    name: 'Rotate and flip',
    summary: 'Straighten, turn or mirror',
    icon: 'rotate',
    group: 'Images',
    aliases: 'straighten mirror turn',
    kinds: I,
  },
  {
    id: 'adjust-image',
    view: 'image',
    panel: 'adjust',
    name: 'Light and colour',
    summary: 'Brightness, contrast, colour, sharpness',
    icon: 'sliders',
    group: 'Images',
    aliases: 'enhance exposure saturation grayscale black white sharpen denoise blur',
    kinds: I,
  },
  {
    id: 'mark-image',
    view: 'image',
    panel: 'mark',
    name: 'Text, shapes and blur',
    summary: 'Label, point at or hide parts of a picture',
    icon: 'stamp',
    group: 'Images',
    aliases: 'watermark caption hide face pixelate censor arrow circle draw rectangle line',
    kinds: I,
  },
  form({
    id: 'remove-background',
    name: 'Remove background',
    summary: 'Keep the subject, clear the rest',
    icon: 'cutout',
    group: 'Images',
    aliases: 'cut out transparent subject passport white backdrop replace green screen blue wall chroma key',
    kinds: I,
    many: true,
    button: 'Remove background',
    fields: [
      {
        key: 'by',
        label: 'What is behind the subject',
        type: 'choice',
        value: 'any',
        options: [
          ['any', 'Anything'],
          ['wall', 'A green or blue wall'],
        ],
      },
      {
        key: 'fill',
        label: 'New background',
        type: 'choice',
        value: 'clear',
        options: [
          ['clear', 'Transparent'],
          ['colour', 'Colour'],
        ],
      },
      { key: 'colour', label: 'Colour', type: 'colour', value: '#ffffff', when: (v) => v.fill === 'colour' },
    ],
    build: (v) => ({
      steps: [
        {
          op: 'remove-background',
          background: v.fill === 'colour' ? s(v, 'colour') : undefined,
          edge: { clean: true },
          wall: v.by === 'wall' ? {} : undefined,
        },
        { op: 'encode', format: 'png' },
      ],
      pattern: '{stem}-cutout.png',
    }),
  }),
  form({
    id: 'restore',
    name: 'Enlarge and restore',
    summary: 'Two or four times larger, or cleaner at the same size',
    icon: 'brush',
    group: 'Images',
    aliases: 'upscale super resolution enlarge denoise sharpen old photo bigger quality',
    kinds: I,
    many: true,
    button: 'Enlarge',
    caution:
      'Fine detail is made up by a local model. Don’t use the result as evidence, for reading faces or for identity photos.',
    fields: [
      {
        key: 'scale',
        label: 'Size',
        type: 'choice',
        value: '2',
        options: [
          ['1', 'Same'],
          ['2', '2×'],
          ['4', '4×'],
        ],
      },
      { key: 'gentle', label: 'Keep the grain', type: 'toggle', value: false, hint: 'Cleans less and looks less smooth' },
    ],
    build: (v) => ({
      steps: [
        { op: 'restore', scale: n(v, 'scale'), gentle: b(v, 'gentle') },
        { op: 'encode', format: 'png' },
      ],
      pattern: '{stem}-{width}x{height}.png',
    }),
  }),
  form({
    id: 'contact-sheet',
    name: 'Contact sheet',
    summary: 'Many pictures on each page',
    icon: 'nup',
    group: 'Images',
    aliases: 'proof thumbnails grid collage index overview',
    kinds: I,
    many: true,
    ordered: true,
    button: 'Create contact sheet',
    fields: [
      paper(),
      turned,
      { key: 'columns', label: 'Columns', type: 'number', value: 3, min: 1 },
      { key: 'rows', label: 'Rows', type: 'number', value: 4, min: 1 },
      { key: 'gap', label: 'Space between', type: 'length', value: 12, min: 0 },
    ],
    build: (v, f) => {
      const [width, height] = sheet(v),
        c = n(v, 'columns'),
        r = n(v, 'rows'),
        g = n(v, 'gap'),
        cell: [number, number] = [Math.max(36, (width - g * (c + 1)) / c), Math.max(36, (height - g * (r + 1)) / r)];
      return {
        steps: [
          { ...assemble(f, v), imagePage: cell, imageMargin: 0 } as Operation,
          { op: 'n-up', columns: c, rows: r, width, height, gap: g },
        ],
        combine: true,
        pattern: '{stem}-contact-sheet.pdf',
      };
    },
  }),
  form({
    id: 'image-privacy',
    name: 'Remove photo details',
    summary: 'Delete location, camera and personal data',
    icon: 'shield',
    group: 'Images',
    aliases: 'exif gps metadata location privacy strip',
    kinds: I,
    many: true,
    button: 'Remove details',
    fields: [
      {
        key: 'all',
        label: 'Remove',
        type: 'choice',
        value: 'remove-personal',
        options: [
          ['remove-personal', 'Personal data'],
          ['strip', 'Everything'],
        ],
        hint: 'Colour information is kept with the first choice',
      },
    ],
    build: (v) => ({
      steps: [{ op: 'metadata', policy: s(v, 'all') === 'strip' ? 'strip' : 'remove-personal' }],
      pattern: '{stem}-clean.{ext}',
    }),
  }),

  form({
    id: 'protect',
    name: 'Protect PDF',
    summary: 'Add a password with AES-256 encryption',
    icon: 'lock',
    group: 'Protect and review',
    aliases: 'encrypt password secure permissions restrict',
    many: true,
    button: 'Protect',
    caution: 'A forgotten password can’t be recovered. Keep it somewhere safe.',
    fields: [
      { key: 'user', label: 'Password to open', type: 'password', value: '' },
      { key: 'again', label: 'Repeat the password', type: 'password', value: '' },
      {
        key: 'owner',
        label: 'Permissions password',
        type: 'password',
        value: '',
        optional: true,
        hint: 'Needed later to lift the limits below',
        advanced: true,
      },
      { key: 'print', label: 'Allow printing', type: 'toggle', value: true, advanced: true },
      { key: 'copy', label: 'Allow copying', type: 'toggle', value: true, advanced: true },
      { key: 'edit', label: 'Allow changes', type: 'toggle', value: true, advanced: true },
    ],
    build: (v) => {
      if (v.user !== v.again) throw { code: 'invalidRequest', detail: 'the passwords don’t match' };
      return {
        steps: [
          {
            op: 'protect',
            user: String(v.user),
            owner: String(v.owner),
            allow: { print: b(v, 'print'), copy: b(v, 'copy'), edit: b(v, 'edit') },
          },
        ],
        pattern: '{stem}-protected.pdf',
      };
    },
  }),
  form({
    id: 'sign',
    name: 'Sign with a certificate',
    summary: 'Prove who signed and that nothing changed',
    icon: 'signature',
    group: 'Protect and review',
    aliases: 'digital signature certificate pkcs12 p12 pfx pades',
    button: 'Sign',
    extra: { label: 'Certificate file', hint: 'A .p12 or .pfx file. It’s read once and never stored.', kinds: ['file'] },
    caution: 'The time comes from this computer, not from an independent time service.',
    fields: [
      { key: 'password', label: 'Certificate password', type: 'password', value: '' },
      { key: 'reason', label: 'Reason', type: 'text', value: '', optional: true, placeholder: 'Optional' },
      { key: 'place', label: 'Place', type: 'text', value: '', optional: true, placeholder: 'Optional' },
      { key: 'visible', label: 'Show a signature on the page', type: 'toggle', value: true },
      { key: 'page', label: 'Page', type: 'number', value: 1, min: 1, when: (v) => b(v, 'visible') },
      { key: 'at', label: 'Position', type: 'anchor', value: 'bottom-right', when: (v) => b(v, 'visible') },
      {
        key: 'certify',
        label: 'Changes allowed afterwards',
        type: 'select',
        value: '',
        options: [
          ['', 'Don’t set a rule'],
          ['1', 'None'],
          ['2', 'Filling in and signing'],
          ['3', 'Also comments'],
        ],
        hint: 'Certifies the document. Only its first signature can do this.',
        advanced: true,
      },
      {
        key: 'field',
        label: 'Signature field',
        type: 'text',
        value: '',
        optional: true,
        placeholder: 'Name of an empty field',
        hint: 'Its place on the page is used',
        advanced: true,
      },
    ],
    build: (v, f) => {
      const info = f[0]?.info,
        list = info?.type === 'pdf' ? info.pages : [],
        page = n(v, 'page') - 1,
        p = list[page];
      if (!p)
        throw { code: 'invalidRequest', detail: `this document has ${list.length} ${list.length === 1 ? 'page' : 'pages'}` };
      const w = Math.min(210, p.width * 0.6),
        h = 66,
        m = 36,
        at = s(v, 'at'),
        x = at.includes('left') ? m : at.includes('right') ? p.width - w - m : (p.width - w) / 2,
        y = at.includes('top') ? m : at.includes('bottom') ? p.height - h - m : (p.height - h) / 2;
      return {
        steps: [
          {
            op: 'sign-pdf',
            certificate: f.length - 1,
            password: String(v.password),
            reason: s(v, 'reason'),
            location: s(v, 'place'),
            page: b(v, 'visible') ? page : undefined,
            area: b(v, 'visible') ? { x, y, w, h } : undefined,
            field: s(v, 'field') || undefined,
            certify: some(v, 'certify'),
          },
        ],
        combine: true,
        pattern: '{stem}-signed.pdf',
      };
    },
  }),
  {
    id: 'check',
    view: 'check',
    name: 'Check document',
    summary: 'Contents, signatures, printing and privacy',
    icon: 'checklist',
    group: 'Protect and review',
    aliases: 'accessibility preflight verify signature inspect audit fonts dpi properties facts',
    kinds: ['pdf', 'image'],
  },
  simple(
    'unlock',
    'Remove password',
    'Save a copy that opens freely',
    'unlock',
    'Protect and review',
    'decrypt unlock password',
    'Remove password',
    { op: 'unlock' },
    '{stem}-unlocked.pdf',
  ),
  {
    id: 'sanitise',
    view: 'page',
    name: 'Clean before sharing',
    summary: 'Find and remove hidden data, comments and details',
    icon: 'shield',
    group: 'Protect and review',
    aliases: 'sanitize sanitise remove hidden data metadata gps privacy javascript attachments layers versions',
    kinds: P,
  },
  {
    id: 'compare',
    view: 'compare',
    name: 'Compare documents',
    summary: 'See what changed between two PDFs',
    icon: 'compare',
    group: 'Protect and review',
    aliases: 'diff difference changes versions',
    kinds: P,
    many: true,
  },

  {
    id: 'prepare-upload',
    view: 'prepare',
    name: 'Prepare for upload',
    summary: 'Meet written requirements and check every one',
    icon: 'checklist',
    group: 'Automate',
    aliases: 'requirements form portal application photo passport visa id size limit under kb scan rules preset',
    kinds: ['image', 'pdf'],
    many: true,
  },
  {
    id: 'batch',
    view: 'batch',
    name: 'Batch and recipes',
    summary: 'Repeat steps on many files or a whole folder',
    icon: 'batch',
    group: 'Automate',
    aliases: 'bulk many folder automate recipe watch hot folder',
    kinds: ['image', 'pdf', 'document'],
    many: true,
  },
  {
    id: 'copy-files',
    view: 'page',
    name: 'Copy files safely',
    summary: 'Copy a folder, stick or card and compare every file',
    icon: 'copy',
    group: 'Automate',
    aliases: 'transfer move backup usb sd card camera drive stick verify checksum hash digest folder import',
    kinds: [],
  },
];
export const groups: Group[] = [
  'Edit PDF',
  'Organise pages',
  'Convert',
  'Images',
  'Video Tools',
  'Audio Tools',
  'Protect and review',
  'Automate',
];
const byId = new Map(tools.map((t) => [t.id, t]));
export const toolById = (id: string): Tool | undefined => byId.get(id);
export const start = (fields: Field[]): Values => Object.fromEntries(fields.map((f) => [f.key, f.value]));

/** Words match anywhere in the name, description or aliases; names rank first. */
export function findTools(query: string): Tool[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return tools;
  const score = (t: Tool): number => {
    // “sign pdf” asks for a tool that signs and takes PDFs, whether or not its words say “PDF”.
    const takesPdf = t.kinds.includes('pdf');
    const name = t.name.toLowerCase(),
      rest = `${t.summary} ${t.aliases}`.toLowerCase();
    // Whoever types a whole name means that tool.
    let total = name === words.join(' ') ? 10 : 0;
    for (const w of words) {
      const p = name.startsWith(w)
        ? 6
        : name.includes(w)
          ? 4
          : rest.split(/[\s,]+/).some((x) => x.startsWith(w))
            ? 2
            : rest.includes(w) || (takesPdf && /^pdfs?$/.test(w))
              ? 1
              : 0;
      if (!p) return 0;
      total += p;
    }
    // The order of words matters in names such as “md to pdf”.
    return words.length > 1 && ` ${name}  ${t.aliases} `.includes(` ${words.join(' ')} `) ? total + 6 : total;
  };
  return tools
    .map((t): [Tool, number] => [t, score(t)])
    .filter((x) => x[1] > 0)
    .sort((a, z) => z[1] - a[1])
    .map((x) => x[0]);
}

/** Tools most people need on Home, beside their own favourites. */
export function homeTools(ids: string[], homeSet = 'kept'): { chosen: Tool[]; popular: Tool[] } {
  const chosen = ids.map(toolById).filter((t): t is Tool => !!t);
  const shown = new Set(chosen.map((t) => t.id));
  const everyday = homeSet === 'fresh' ? FRESH_HOME : KEPT_HOME;
  const popular = everyday.map(toolById).filter((t): t is Tool => !!t && !shown.has(t.id));
  return { chosen, popular };
}

/** Tools that suit an open file, from what is known about it. Its facts come before what everybody needs. */
export function suited(f: Pick<OpenedFile, 'bytes' | 'info'>): Tool[] {
  const i = f.info,
    ids: string[] = [];
  if (i?.type === 'pdf') {
    if (i.encrypted) ids.push('unlock');
    if (i.formFields) ids.push('fill-form');
    if (!i.fonts.length) ids.push('ocr');
    if (f.bytes > 5_000_000) ids.push('compress-pdf');
    if (i.signed) ids.push('check');
    if (i.pages.length > 1) ids.push('organise', 'split');
    ids.push('merge', 'sign', 'sanitise', 'pdf-to-word');
  } else if (i?.type === 'image') {
    if (i.hasGps) ids.push('image-privacy');
    if (f.bytes > 1_000_000) ids.push('compress-image');
    ids.push('resize-image', 'convert', 'crop-image', 'images-to-pdf', 'remove-background');
  }
  return ids.map(toolById).filter((t): t is Tool => !!t);
}

/** Problems shown beside a field; empty when the form can run. */
export function problems(fields: Field[], v: Values): Record<string, string> {
  const out: Record<string, string> = {};
  for (const f of fields) {
    if (f.when && !f.when(v)) continue;
    const x = v[f.key];
    if (f.key === 'limit' && v.preset === 'target' && !x) out[f.key] = 'Enter a target size';
    if (f.key === 'approve' && v.preset === 'reconstruct' && x !== true)
      out[f.key] = 'Approve the loss of interactive content to proceed';
    if ((f.type === 'choice' || f.type === 'select') && !f.options.some(([value]) => value === x))
      out[f.key] = 'Choose an available option';
    if (f.type === 'number' || f.type === 'length') {
      if (x === null || x === '') {
        if (f.type === 'length' || !f.optional) out[f.key] = 'Enter a number';
      } else if (typeof x !== 'number' || !Number.isFinite(x)) out[f.key] = 'Enter a number';
      else if (f.min !== undefined && Number(x) < f.min)
        out[f.key] = f.type === 'length' ? 'Use a larger value' : `Use ${f.min} or more`;
      else if (f.max !== undefined && Number(x) > f.max)
        out[f.key] = f.type === 'length' ? 'Use a smaller value' : `Use ${f.max} or less`;
      else if (f.type === 'number' && !f.decimal && !Number.isInteger(Number(x))) out[f.key] = 'Use a whole number';
    } else if ((f.type === 'text' || f.type === 'password') && !f.optional && !String(x ?? '').trim())
      out[f.key] = 'This can’t be empty';
    else if ((f.key === 'cuts' && !readParts(String(x))) || (f.key === 'times' && !readTimes(String(x))))
      out[f.key] = f.key === 'cuts' ? 'Write parts as 0:05-0:09, 1:20-1:31' : 'Write times as 0:12 1:30.5';
    else if (f.type === 'pages' && !String(x ?? '').trim()) out[f.key] = 'Enter pages, or all';
    else if (f.type === 'page-languages') {
      const c = (x as string[]).map(readChoice);
      if (c.some((r) => !r.pages.trim() || !(r.languages.length || r.turn)))
        out[f.key] = 'Enter the pages and what differs on them';
    } else if (f.type === 'languages' && !f.optional && !(x as string[]).length) out[f.key] = 'Choose at least one language';
    else if (f.type === 'translation' && (x as string[])[0] === (x as string[])[1]) out[f.key] = 'Choose two different languages';
  }
  return out;
}
