/** The form behind “Prepare for upload” and its translation to requirements and back. */
import type { Anchor } from '@/bindings/Anchor';
import type { ImageFormat } from '@/bindings/ImageFormat';
import type { Needs } from '@/bindings/Needs';
import type { NeedsColour } from '@/bindings/NeedsColour';
import type { NeedsMetadata } from '@/bindings/NeedsMetadata';
import type { NeedsTurn } from '@/bindings/NeedsTurn';
import type { ResizeMode } from '@/bindings/ResizeMode';
import type { ScanLook } from '@/bindings/ScanLook';
import type { Verdict } from '@/bindings/Verdict';
import { papers, start, type Field, type Values } from './tools';

const pictures = (v: Values) => v.kind === 'image',
  pages = (v: Values) => v.kind === 'pdf',
  shaped = (v: Values) => pictures(v) && (v.size === 'exact' || v.size === 'ratio');
export const needFields: Field[] = [
  {
    key: 'kind',
    label: 'Make',
    type: 'choice',
    value: 'image',
    options: [
      ['image', 'Pictures'],
      ['pdf', 'One PDF'],
    ],
  },
  {
    key: 'format',
    label: 'Format',
    type: 'select',
    value: 'jpeg',
    options: [
      ['jpeg', 'JPG'],
      ['png', 'PNG'],
      ['webp', 'WebP'],
      ['avif', 'AVIF'],
      ['tiff', 'TIFF'],
      ['bmp', 'BMP'],
      ['gif', 'GIF'],
    ],
    when: pictures,
  },
  {
    key: 'size',
    label: 'Size',
    type: 'select',
    value: 'exact',
    options: [
      ['exact', 'Exact width and height'],
      ['longest', 'Longest side at most'],
      ['ratio', 'Only the shape'],
      ['none', 'As it is'],
    ],
    when: pictures,
  },
  {
    key: 'width',
    label: 'Width',
    type: 'number',
    value: 600,
    min: 1,
    unit: 'px',
    when: (v) => pictures(v) && v.size === 'exact',
  },
  {
    key: 'height',
    label: 'Height',
    type: 'number',
    value: 600,
    min: 1,
    unit: 'px',
    when: (v) => pictures(v) && v.size === 'exact',
  },
  {
    key: 'longest',
    label: 'Longest side',
    type: 'number',
    value: 1920,
    min: 1,
    unit: 'px',
    when: (v) => pictures(v) && v.size === 'longest',
  },
  {
    key: 'ratio',
    label: 'Shape, width to height',
    type: 'text',
    value: '4:3',
    placeholder: '4:3',
    when: (v) => pictures(v) && v.size === 'ratio',
  },
  {
    key: 'fit',
    label: 'Pictures of another shape',
    type: 'choice',
    value: 'cover',
    options: [
      ['cover', 'Crop'],
      ['pad', 'Borders'],
      ['fit', 'Fit inside'],
    ],
    when: (v) => pictures(v) && v.size === 'exact',
  },
  {
    key: 'anchor',
    label: 'Keep this side',
    type: 'anchor',
    value: 'centre',
    hint: 'Or choose Crop beside a picture to set it by hand.',
    when: (v) => shaped(v) && (v.size === 'ratio' || v.fit === 'cover'),
  },
  {
    key: 'paper',
    label: 'Paper size',
    type: 'select',
    value: 'a4',
    options: [
      ['a4', 'A4'],
      ['letter', 'US Letter'],
      ['legal', 'US Legal'],
      ['a3', 'A3'],
      ['a5', 'A5'],
      ['none', 'As it is'],
    ],
    when: pages,
  },
  {
    key: 'straighten',
    label: 'Straighten photographed pages',
    type: 'toggle',
    value: true,
    hint: 'Finds the sheet, removes what is around it and corrects the angle.',
    when: pages,
  },
  {
    key: 'look',
    label: 'Page look',
    type: 'choice',
    value: 'keep',
    options: [
      ['keep', 'Photo'],
      ['colour', 'Clean'],
      ['grey', 'Grey'],
      ['black-white', 'Black'],
    ],
    when: pages,
  },
  { key: 'languages', label: 'Recognise text in', type: 'languages', value: [], optional: true, when: pages },
  { key: 'limit', label: 'Largest file', type: 'limit', value: null },
  {
    key: 'below',
    label: 'Must stay below this size',
    type: 'toggle',
    value: false,
    hint: 'For rules such as “under 200 KB”. A file of exactly that size is refused.',
    when: (v) => !!v.limit,
  },
  {
    key: 'split',
    label: 'Several files are allowed',
    type: 'toggle',
    value: false,
    hint: 'Starts a new file before a page would pass the limit.',
    when: (v) => pages(v) && !!v.limit,
  },
  {
    key: 'minDpi',
    label: 'Lowest resolution',
    type: 'number',
    value: 150,
    min: 36,
    max: 1200,
    unit: 'DPI',
    optional: true,
    hint: 'Pictures on the pages are never reduced below this.',
    when: pages,
  },
  {
    key: 'minQuality',
    label: 'Lowest quality',
    type: 'number',
    value: null,
    min: 1,
    max: 100,
    unit: '%',
    optional: true,
    when: (v) => (pages(v) || ['jpeg', 'webp', 'avif'].includes(String(v.format))) && !!v.limit,
  },
  { key: 'minPages', label: 'Pages, at least', type: 'number', value: null, min: 1, optional: true, advanced: true, when: pages },
  { key: 'maxPages', label: 'Pages, at most', type: 'number', value: null, min: 1, optional: true, advanced: true, when: pages },
  {
    key: 'fill',
    label: 'Plain background',
    type: 'toggle',
    value: false,
    hint: 'Fills transparent areas and added borders.',
    when: pictures,
  },
  {
    key: 'background',
    label: 'Background colour',
    type: 'colour',
    value: '#ffffff',
    when: (v) => pictures(v) && v.fill === true,
  },
  {
    key: 'replaceBackground',
    label: 'Replace what is behind the person',
    type: 'toggle',
    value: false,
    hint: 'Look closely at hair and edges afterwards.',
    when: (v) => pictures(v) && v.fill === true,
  },
  {
    key: 'metadata',
    label: 'Hidden details',
    type: 'select',
    value: 'remove',
    options: [
      ['remove', 'Remove place, camera and names'],
      ['keep-date', 'Keep only the capture date'],
      ['keep', 'Keep everything'],
    ],
  },
  {
    key: 'colour',
    label: 'Colour',
    type: 'select',
    value: 'srgb',
    options: [
      ['any', 'As it is'],
      ['srgb', 'Standard colour (sRGB)'],
      ['grey', 'Grey'],
    ],
    advanced: true,
  },
  {
    key: 'turn',
    label: 'Orientation',
    type: 'choice',
    value: 'any',
    options: [
      ['any', 'Any'],
      ['portrait', 'Upright'],
      ['landscape', 'Sideways'],
    ],
    advanced: true,
  },
  {
    key: 'ppi',
    label: 'Print density',
    type: 'number',
    value: null,
    min: 1,
    max: 10000,
    unit: 'PPI',
    optional: true,
    advanced: true,
    when: pictures,
  },
  {
    key: 'margin',
    label: 'Margin',
    type: 'length',
    value: 0,
    min: 0,
    advanced: true,
    when: (v) => pages(v) && v.paper !== 'none',
  },
  {
    key: 'review',
    label: 'For you to check',
    type: 'text',
    value: '',
    lines: 3,
    optional: true,
    placeholder: 'The face is centred',
    hint: 'One per line, for rules only a person can judge.',
  },
  {
    key: 'name',
    label: 'File name',
    type: 'text',
    value: '{stem}-ready.{ext}',
    hint: '{stem} is the old name and {n} a number. “photo-{n}” gives neutral names.',
    advanced: true,
  },
];

const some = (x: unknown) => (x === null || x === undefined || x === '' ? undefined : Number(x));
export function parseRatio(s: string): [number, number] | null {
  const m = /^\s*([\d.]+)\s*(?::|x|×|\/|to)\s*([\d.]+)\s*$/i.exec(s);
  const a = Number(m?.[1]),
    b = Number(m?.[2]);
  return a > 0 && b > 0 ? [a, b] : null;
}
export function toNeeds(v: Values): Needs {
  const pdf = v.kind === 'pdf',
    size = pdf ? 'none' : String(v.size),
    limit = some(v.limit),
    paper = pdf ? papers[String(v.paper)] : undefined;
  return {
    kind: pdf ? 'pdf' : 'image',
    format: v.format as ImageFormat,
    width: size === 'exact' ? some(v.width) : undefined,
    height: size === 'exact' ? some(v.height) : undefined,
    longest: size === 'longest' ? some(v.longest) : undefined,
    ratio: size === 'ratio' ? (parseRatio(String(v.ratio)) ?? [0, 0]) : undefined,
    fit: v.fit as ResizeMode,
    anchor: v.anchor as Anchor,
    background: !pdf && v.fill ? String(v.background) : undefined,
    replaceBackground: !pdf && v.fill === true && v.replaceBackground === true,
    ppi: pdf ? undefined : some(v.ppi),
    maxBytes: limit === undefined ? undefined : v.below ? limit - 1 : limit,
    minQuality:
      limit === undefined || (!pdf && !['jpeg', 'webp', 'avif'].includes(String(v.format))) ? undefined : some(v.minQuality),
    colour: (pdf && v.colour === 'srgb' ? 'any' : v.colour) as NeedsColour,
    metadata: (pdf && v.metadata === 'keep-date' ? 'remove' : v.metadata) as NeedsMetadata,
    turn: v.turn as NeedsTurn,
    paper,
    margin: paper ? Number(v.margin ?? 0) : 0,
    straighten: pdf && v.straighten === true,
    look: pdf ? (v.look as ScanLook) : 'keep',
    minDpi: pdf ? some(v.minDpi) : undefined,
    minPages: pdf ? some(v.minPages) : undefined,
    maxPages: pdf ? some(v.maxPages) : undefined,
    languages: pdf ? (v.languages as string[]) : [],
    split: pdf && limit !== undefined && v.split === true,
    review: String(v.review ?? '')
      .split('\n')
      .map((x) => x.trim())
      .filter(Boolean),
  };
}
/** Shows saved requirements in the form again. */
export function fromNeeds(n: Needs, name: string): Values {
  const near = (p: [number, number], q: [number, number]) => Math.abs(p[0] - q[0]) < 1 && Math.abs(p[1] - q[1]) < 1;
  const sheet = n.paper;
  const named = sheet ? Object.keys(papers).find((k) => near(papers[k]!, sheet)) : 'none';
  return {
    ...start(needFields),
    kind: n.kind ?? 'image',
    format: n.format ?? 'jpeg',
    size: n.width || n.height ? 'exact' : n.longest ? 'longest' : n.ratio ? 'ratio' : 'none',
    width: n.width ?? null,
    height: n.height ?? null,
    longest: n.longest ?? null,
    ratio: n.ratio ? n.ratio.join(':') : '4:3',
    fit: n.fit ?? 'cover',
    anchor: n.anchor ?? 'centre',
    fill: !!n.background,
    background: n.background ?? '#ffffff',
    replaceBackground: n.replaceBackground ?? false,
    ppi: n.ppi ?? null,
    limit: n.maxBytes ?? null,
    below: false,
    minQuality: n.minQuality ?? null,
    colour: n.colour ?? 'any',
    metadata: n.metadata ?? 'remove',
    turn: n.turn ?? 'any',
    paper: named ?? 'a4',
    margin: n.margin ?? 0,
    straighten: n.straighten ?? false,
    look: n.look ?? 'keep',
    minDpi: n.minDpi ?? null,
    minPages: n.minPages ?? null,
    maxPages: n.maxPages ?? null,
    languages: n.languages ?? [],
    split: n.split ?? false,
    review: (n.review ?? []).join('\n'),
    name,
  };
}
/** Fields of the form that a contradiction belongs to. */
export const fieldOf = (need: string): string =>
  ({ maxBytes: 'limit', background: 'fill', languages: 'languages' })[need] ?? need;

export const checkNames: Record<string, string> = {
  format: 'File type',
  opens: 'Opens',
  pixels: 'Dimensions',
  longest: 'Longest side',
  ratio: 'Shape',
  turn: 'Orientation',
  density: 'Print density',
  opaque: 'Transparency',
  background: 'Background',
  colour: 'Colour',
  metadata: 'Hidden details',
  date: 'Capture date',
  quality: 'Quality',
  bytes: 'File size',
  pages: 'Pages',
  paper: 'Paper size',
  dpi: 'Resolution',
  text: 'Searchable text',
  spelling: 'Recognised words',
  person: 'Your check',
};
/** One line for each requirement, however many files there are. */
export interface Line {
  key: string;
  check: string;
  state: Verdict['state'];
  wanted: string;
  found: string;
  files: string[];
}
export function summarise(all: { name: string; verdicts: Verdict[] }[]): Line[] {
  const lines = new Map<string, Line>(),
    worse = { passed: 0, review: 1, failed: 2 };
  for (const { name, verdicts } of all)
    for (const v of verdicts) {
      const key = v.check === 'person' ? `person ${v.wanted}` : v.check,
        old = lines.get(key);
      if (!old) lines.set(key, { ...v, key, files: v.state === 'passed' ? [] : [name] });
      else {
        // Files that differ from the worst case so far are not listed with it.
        if (worse[v.state] > worse[old.state]) Object.assign(old, { state: v.state, found: v.found, files: [name] });
        else if (v.state === old.state && v.state !== 'passed') old.files.push(name);
      }
    }
  return [...lines.values()].sort((a, z) => worse[z.state] - worse[a.state]);
}
