/** Every tool in the catalogue. Form tools describe their settings and the operations they build. */
import type { Anchor } from '@/bindings/Anchor';
import type { ImageFormat } from '@/bindings/ImageFormat';
import type { Kind } from '@/bindings/Kind';
import type { NumberStyle } from '@/bindings/NumberStyle';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import type { PageFit } from '@/bindings/PageFit';
import type { Preset } from '@/bindings/Preset';
import type { SplitBy } from '@/bindings/SplitBy';
import type { IconName } from './icons';

export type Value = string | number | boolean | string[] | null;
export type Values = Record<string, Value>;
interface Base { key: string; label: string; hint?: string; when?: (v: Values) => boolean; advanced?: boolean }
export type Field = Base & (
  | { type: 'number'; value: number | null; min?: number; max?: number; step?: number; unit?: string; optional?: boolean }
  | { type: 'length'; value: number; min?: number; max?: number }
  | { type: 'text'; value: string; placeholder?: string; optional?: boolean; lines?: number }
  | { type: 'pages'; value: string }
  | { type: 'password'; value: string; optional?: boolean }
  | { type: 'toggle'; value: boolean }
  | { type: 'colour'; value: string }
  | { type: 'anchor'; value: Anchor }
  | { type: 'choice' | 'select'; value: string; options: [string, string, string?][] }
  | { type: 'limit'; value: null }
  | { type: 'languages'; value: string[] }
);
export interface Plan { steps: Operation[]; pattern: string; combine?: boolean }
export type Group = 'Edit PDF' | 'Organise pages' | 'Convert' | 'Images' | 'Protect and review' | 'Automate';
export type Mode = 'view' | 'edit' | 'add' | 'annotate' | 'form' | 'redact' | 'pages';
interface Common { id: string; name: string; summary: string; icon: IconName; group: Group; aliases: string; kinds: Kind[]; many?: boolean }
export type Tool = Common & (
  | { view: 'form'; min?: number; ordered?: boolean; blank?: boolean; fields: Field[]; button: string; extra?: { label: string; kinds: Kind[]; optional?: boolean }; caution?: string; build: (v: Values, files: OpenedFile[]) => Plan }
  | { view: 'document'; mode: Mode }
  | { view: 'image'; panel: 'resize' | 'crop' | 'rotate' | 'adjust' | 'mark' | 'export' }
  | { view: 'compress' | 'batch' | 'compare' }
);

const n = (v: Values, k: string) => Number(v[k] ?? 0);
const s = (v: Values, k: string) => String(v[k] ?? '').trim();
const b = (v: Values, k: string) => v[k] === true;
const some = (v: Values, k: string) => (v[k] === null || v[k] === '' || v[k] === undefined ? undefined : Number(v[k]));

export const papers: Record<string, [number, number]> = { a4: [595.28, 841.89], letter: [612, 792], legal: [612, 1008], a3: [841.89, 1190.55], a5: [419.53, 595.28], square: [595.28, 595.28] };
const paperNames: [string, string][] = [['a4', 'A4'], ['letter', 'US Letter'], ['legal', 'US Legal'], ['a3', 'A3'], ['a5', 'A5'], ['square', 'Square']];
const paper = (label = 'Paper size'): Field => ({ key: 'paper', label, type: 'select', value: 'a4', options: paperNames });
const turned: Field = { key: 'landscape', label: 'Orientation', type: 'choice', value: 'portrait', options: [['portrait', 'Portrait'], ['landscape', 'Landscape']] };
const sheet = (v: Values): [number, number] => { const [w, h] = papers[s(v, 'paper')] ?? [595.28, 841.89]; return v.landscape === 'landscape' ? [h, w] : [w, h]; };
const pages = (label = 'Pages', hint = 'For example 1-5, 8 or odd'): Field => ({ key: 'pages', label, type: 'pages', value: 'all', hint });
const dpi = (value = 150): Field => ({ key: 'dpi', label: 'Resolution', type: 'select', value: String(value), options: [['96', '96 DPI, screens'], ['150', '150 DPI, general use'], ['300', '300 DPI, printing'], ['600', '600 DPI, fine detail']] });
const P: Kind[] = ['pdf'], I: Kind[] = ['image'], D: Kind[] = ['document'];

const form = (t: Omit<Extract<Tool, { view: 'form' }>, 'view' | 'kinds'> & { kinds?: Kind[] }): Tool => ({ kinds: P, ...t, view: 'form' });
const simple = (id: string, name: string, summary: string, icon: IconName, group: Group, aliases: string, button: string, op: Operation, pattern: string): Tool => form({ id, name, summary, icon, group, aliases, many: true, fields: [], button, build: () => ({ steps: [op], pattern }) });
const images = (id: string, format: ImageFormat, label: string, aliases: string): Tool => form({
  id, name: `PDF to ${label}`, summary: `Save each page as a ${label} picture`, icon: 'image', group: 'Convert', aliases, many: true, button: 'Convert',
  fields: [pages(), dpi(), ...(format === 'png' ? [] : [{ key: 'quality', label: 'Quality', type: 'number', value: 88, min: 1, max: 100, unit: '%' } satisfies Field])],
  build: (v) => ({ steps: [{ op: 'render-pages', pages: s(v, 'pages'), dpi: n(v, 'dpi'), format, quality: some(v, 'quality') }], pattern: '{stem}-{part}.{ext}' }),
});
const assemble = (files: OpenedFile[], v: Values): Operation => ({ op: 'assemble', items: files.map((_, input) => ({ input, pages: 'all', rotate: 0 })), outlinePerSource: b(v, 'outline'), padToEven: b(v, 'even'), imagePage: !v.paper || v.paper === 'original' ? undefined : papers[s(v, 'paper')], imageMargin: n(v, 'margin') });
const office = (id: string, name: string, icon: IconName, aliases: string): Tool => form({ id, name, summary: 'Turn documents into PDFs on this computer', icon, group: 'Convert', aliases, kinds: D, many: true, fields: [], button: 'Convert to PDF', build: () => ({ steps: [{ op: 'office-to-pdf' }], pattern: '{stem}.pdf' }) });

export const tools: Tool[] = [
  { id: 'edit-pdf', view: 'document', mode: 'edit', name: 'Edit PDF', summary: 'Change existing text and pictures', icon: 'pen', group: 'Edit PDF', aliases: 'modify correct original text typo replace', kinds: P },
  { id: 'view-pdf', view: 'document', mode: 'view', name: 'Read and search', summary: 'View, search and copy from a PDF', icon: 'book', group: 'Edit PDF', aliases: 'open viewer reader find', kinds: P },
  { id: 'add-content', view: 'document', mode: 'add', name: 'Add text and pictures', summary: 'Place new text, shapes, pictures or a signature', icon: 'text', group: 'Edit PDF', aliases: 'insert type shape arrow logo sign signature initials', kinds: P },
  { id: 'annotate', view: 'document', mode: 'annotate', name: 'Highlight and comment', summary: 'Mark up a document for review', icon: 'highlight', group: 'Edit PDF', aliases: 'note underline strikeout draw ink markup', kinds: P },
  { id: 'fill-form', view: 'document', mode: 'form', name: 'Fill or build a form', summary: 'Complete fields or add new ones', icon: 'form', group: 'Edit PDF', aliases: 'fields checkbox acroform', kinds: P },
  { id: 'redact', view: 'document', mode: 'redact', name: 'Redact', summary: 'Permanently remove sensitive content', icon: 'redact', group: 'Protect and review', aliases: 'black out hide censor gdpr', kinds: P },
  { id: 'organise', view: 'document', mode: 'pages', name: 'Organise pages', summary: 'Reorder, rotate, delete and insert pages', icon: 'grid', group: 'Organise pages', aliases: 'move delete remove sort arrange duplicate blank', kinds: P },
  form({ id: 'find-replace', name: 'Find and replace text', summary: 'Change a word or phrase throughout PDFs', icon: 'search', group: 'Edit PDF', aliases: 'replace all wording', many: true, button: 'Replace',
    fields: [{ key: 'find', label: 'Find', type: 'text', value: '' }, { key: 'replace', label: 'Replace with', type: 'text', value: '', optional: true }, pages(), { key: 'case', label: 'Match case', type: 'toggle', value: false }, { key: 'whole', label: 'Whole words only', type: 'toggle', value: true }, { key: 'sub', label: 'Allow a substitute font', type: 'toggle', value: false, hint: 'Used only when the original font lacks a character' }],
    build: (v) => ({ steps: [{ op: 'find-replace', find: String(v.find), replace: String(v.replace), pages: s(v, 'pages'), matchCase: b(v, 'case'), wholeWord: b(v, 'whole'), allowSubstitute: b(v, 'sub') }], pattern: '{stem}-edited.pdf' }) }),

  form({ id: 'merge', name: 'Merge', summary: 'Join PDFs and pictures into one PDF', icon: 'merge', group: 'Organise pages', aliases: 'join combine append bind together', kinds: ['pdf', 'image'], many: true, min: 2, ordered: true, button: 'Merge',
    fields: [{ key: 'outline', label: 'Bookmark each file', type: 'toggle', value: true }, { key: 'even', label: 'Start each file on a front page', type: 'toggle', value: false, hint: 'Adds an empty page after files with an odd page count' }, { key: 'paper', label: 'Pages for pictures', type: 'select', value: 'original', options: [['original', 'Match the picture'], ...paperNames] }],
    build: (v, f) => ({ steps: [assemble(f, v)], combine: true, pattern: '{stem}-merged.pdf' }) }),
  form({ id: 'interleave', name: 'Combine front and back scans', summary: 'Alternate pages from two scans', icon: 'layers', group: 'Organise pages', aliases: 'duplex interleave alternate mix odd even', many: true, min: 2, ordered: true, button: 'Combine',
    fields: [{ key: 'group', label: 'Pages from each file in turn', type: 'number', value: 1, min: 1, max: 100 }, { key: 'reverse', label: 'Later files are in reverse order', type: 'toggle', value: true, hint: 'Usual when a stack is turned over to scan the backs' }, { key: 'pad', label: 'Fill missing pages with empty ones', type: 'toggle', value: false }],
    build: (v) => ({ steps: [{ op: 'interleave', group: n(v, 'group'), reverseOthers: b(v, 'reverse'), padMissing: b(v, 'pad') }], combine: true, pattern: '{stem}-combined.pdf' }) }),
  form({ id: 'split', name: 'Split', summary: 'Divide a PDF into several files', icon: 'split', group: 'Organise pages', aliases: 'separate divide cut burst spreads bookmarks chapters', many: true, button: 'Split',
    fields: [
      { key: 'by', label: 'Split by', type: 'select', value: 'every', options: [['every', 'Number of pages'], ['ranges', 'Page ranges'], ['bookmarks', 'Bookmarks'], ['size', 'File size'], ['blank-pages', 'Empty separator pages'], ['spreads', 'Two-page spreads']] },
      { key: 'count', label: 'Pages in each file', type: 'number', value: 1, min: 1, when: (v) => v.by === 'every' },
      { key: 'ranges', label: 'Ranges', type: 'text', value: '1-3; 4-last', hint: 'One file per range, separated by semicolons', when: (v) => v.by === 'ranges' },
      { key: 'depth', label: 'Bookmark level', type: 'number', value: 1, min: 1, max: 6, when: (v) => v.by === 'bookmarks' },
      { key: 'megabytes', label: 'Largest file', type: 'number', value: 5, min: 0.05, step: 0.5, unit: 'MB', when: (v) => v.by === 'size' },
      { key: 'drop', label: 'Leave out the empty pages', type: 'toggle', value: true, when: (v) => v.by === 'blank-pages' },
      { key: 'rtl', label: 'Right page comes first', type: 'toggle', value: false, when: (v) => v.by === 'spreads' },
    ],
    build: (v) => { const rules: Record<string, SplitBy> = { every: { by: 'every', pages: n(v, 'count') }, ranges: { by: 'ranges', ranges: s(v, 'ranges').split(';').map((r) => r.trim()).filter(Boolean) }, bookmarks: { by: 'bookmarks', depth: n(v, 'depth') }, size: { by: 'size', maxBytes: Math.floor(n(v, 'megabytes') * 1e6) }, 'blank-pages': { by: 'blank-pages', dropBlank: b(v, 'drop') }, spreads: { by: 'spreads', gutter: 0, rightToLeft: b(v, 'rtl') } }; return { steps: [{ op: 'split', rule: rules[s(v, 'by')]! }], pattern: '{stem}-{part}.pdf' }; } }),
  form({ id: 'extract', name: 'Extract pages', summary: 'Save selected pages as a new PDF', icon: 'extract', group: 'Organise pages', aliases: 'pull take keep subset', many: true, button: 'Extract', fields: [{ ...pages('Pages to keep', 'Kept in the order you type, such as 3, 1-2'), value: '1' } as Field], build: (v) => ({ steps: [{ op: 'keep-pages', pages: s(v, 'pages') }], pattern: '{stem}-pages.pdf' }) }),
  form({ id: 'remove-pages', name: 'Remove pages', summary: 'Delete pages you don’t need', icon: 'trash', group: 'Organise pages', aliases: 'delete drop', many: true, button: 'Remove pages', fields: [{ ...pages('Pages to remove'), value: '1' } as Field], build: (v) => ({ steps: [{ op: 'delete-pages', pages: s(v, 'pages') }], pattern: '{stem}-edited.pdf' }) }),
  form({ id: 'rotate-pdf', name: 'Rotate pages', summary: 'Turn sideways or upside-down pages', icon: 'rotate', group: 'Organise pages', aliases: 'turn orientation', many: true, button: 'Rotate', fields: [pages(), { key: 'degrees', label: 'Turn', type: 'choice', value: '90', options: [['270', 'Left'], ['90', 'Right'], ['180', 'Upside down']] }], build: (v) => ({ steps: [{ op: 'rotate-pages', pages: s(v, 'pages'), degrees: n(v, 'degrees') }], pattern: '{stem}-rotated.pdf' }) }),
  form({ id: 'crop-pdf', name: 'Crop pages', summary: 'Trim margins by hand or automatically', icon: 'crop', group: 'Organise pages', aliases: 'trim margins cut', many: true, button: 'Crop', caution: 'Cropped content is hidden, not deleted. Use Redact to remove it.',
    fields: [pages(), { key: 'auto', label: 'Trim to the content', type: 'toggle', value: true }, { key: 'margin', label: 'Margin to leave', type: 'length', value: 12, min: 0, when: (v) => b(v, 'auto') }, ...(['left', 'top', 'right', 'bottom'] as const).map((k): Field => ({ key: k, label: `Trim ${k}`, type: 'length', value: 0, min: 0, when: (v) => !b(v, 'auto') }))],
    build: (v) => ({ steps: [b(v, 'auto') ? { op: 'auto-trim', pages: s(v, 'pages'), margin: n(v, 'margin') } : { op: 'crop-pages', pages: s(v, 'pages'), left: n(v, 'left'), top: n(v, 'top'), right: n(v, 'right'), bottom: n(v, 'bottom') }], pattern: '{stem}-cropped.pdf' }) }),
  form({ id: 'page-size', name: 'Change page size', summary: 'Fit pages to A4, Letter or another size', icon: 'page', group: 'Organise pages', aliases: 'resize scale paper a4 letter', many: true, button: 'Resize pages', fields: [pages(), paper(), turned, { key: 'fit', label: 'Content', type: 'choice', value: 'fit', options: [['fit', 'Fit'], ['fill', 'Fill'], ['centre', 'Actual size']] }], build: (v) => { const [width, height] = sheet(v); return { steps: [{ op: 'resize-pages', pages: s(v, 'pages'), width, height, fit: s(v, 'fit') as PageFit }], pattern: '{stem}-resized.pdf' }; } }),
  form({ id: 'imposition', name: 'Several pages per sheet', summary: 'Handouts, booklets and posters', icon: 'nup', group: 'Organise pages', aliases: 'n-up 2-up booklet poster handout tile imposition', many: true, button: 'Create',
    fields: [{ key: 'kind', label: 'Layout', type: 'choice', value: 'nup', options: [['nup', 'Handout'], ['booklet', 'Booklet'], ['poster', 'Poster']] }, paper('Sheet size'), { ...turned, value: 'landscape' } as Field, { key: 'columns', label: 'Columns', type: 'number', value: 2, min: 1, max: 10, when: (v) => v.kind !== 'booklet' }, { key: 'rows', label: 'Rows', type: 'number', value: 1, min: 1, max: 10, when: (v) => v.kind !== 'booklet' }, { key: 'gap', label: 'Gap or overlap', type: 'length', value: 8.5, min: 0, when: (v) => v.kind !== 'booklet' }, { key: 'marks', label: 'Cut marks', type: 'toggle', value: true, when: (v) => v.kind === 'poster' }, { key: 'rtl', label: 'Read right to left', type: 'toggle', value: false, when: (v) => v.kind === 'booklet' }],
    build: (v) => { const [width, height] = sheet(v), at = { columns: n(v, 'columns'), rows: n(v, 'rows'), width, height }; return { steps: [v.kind === 'booklet' ? { op: 'booklet', width, height, rightToLeft: b(v, 'rtl') } : v.kind === 'poster' ? { op: 'poster', ...at, overlap: n(v, 'gap'), cutMarks: b(v, 'marks') } : { op: 'n-up', ...at, gap: n(v, 'gap') }], pattern: `{stem}-${s(v, 'kind') === 'nup' ? 'handout' : s(v, 'kind')}.pdf` }; } }),
  form({ id: 'new-pdf', name: 'New PDF', summary: 'Start with empty or squared pages', icon: 'plus-page', group: 'Organise pages', aliases: 'blank create empty grid graph', kinds: [], blank: true, button: 'Create',
    fields: [paper(), turned, { key: 'count', label: 'Pages', type: 'number', value: 1, min: 1, max: 2000 }, { key: 'grid', label: 'Squared paper', type: 'toggle', value: false }, { key: 'spacing', label: 'Square size', type: 'length', value: 14.17, min: 5, when: (v) => b(v, 'grid') }],
    build: (v) => { const [width, height] = sheet(v); return { steps: [{ op: 'blank-document', width, height, pages: n(v, 'count'), grid: b(v, 'grid') ? n(v, 'spacing') : undefined }], pattern: 'Untitled.pdf' }; } }),
  form({ id: 'number-pages', name: 'Page numbers', summary: 'Number pages, with Bates numbering', icon: 'hash', group: 'Edit PDF', aliases: 'bates header footer numbering', many: true, button: 'Add numbers',
    fields: [{ key: 'text', label: 'Text', type: 'text', value: '{page} / {total}', hint: '{page}, {total} and {bates} are filled in' }, pages(), { key: 'position', label: 'Position', type: 'anchor', value: 'bottom' }, { key: 'start', label: 'First number', type: 'number', value: 1, min: 0 }, { key: 'style', label: 'Style', type: 'choice', value: 'arabic', options: [['arabic', '1, 2, 3'], ['roman-lower', 'i, ii, iii'], ['roman-upper', 'I, II, III']] }, { key: 'digits', label: 'Bates digits', type: 'number', value: 6, min: 1, max: 12, when: (v) => s(v, 'text').includes('{bates}') }, { key: 'size', label: 'Text size', type: 'number', value: 10, min: 4, max: 72, unit: 'pt' }, { key: 'margin', label: 'Distance from the edge', type: 'length', value: 28, min: 0 }, { key: 'colour', label: 'Colour', type: 'colour', value: '#333333' }],
    build: (v) => ({ steps: [{ op: 'stamp', pages: s(v, 'pages'), text: s(v, 'text'), position: s(v, 'position') as Anchor, size: n(v, 'size'), margin: n(v, 'margin'), colour: s(v, 'colour'), start: n(v, 'start'), style: s(v, 'style') as NumberStyle, digits: n(v, 'digits') }], pattern: '{stem}-numbered.pdf' }) }),
  form({ id: 'watermark-pdf', name: 'Watermark PDF', summary: 'Stamp text across pages', icon: 'stamp', group: 'Edit PDF', aliases: 'draft confidential overlay stamp', many: true, button: 'Add watermark',
    fields: [{ key: 'text', label: 'Text', type: 'text', value: 'Draft' }, pages(), { key: 'position', label: 'Position', type: 'anchor', value: 'centre' }, { key: 'size', label: 'Text size', type: 'number', value: 64, min: 4, max: 400, unit: 'pt' }, { key: 'angle', label: 'Angle', type: 'number', value: 45, min: -180, max: 180, unit: '°' }, { key: 'opacity', label: 'Strength', type: 'number', value: 20, min: 1, max: 100, unit: '%' }, { key: 'colour', label: 'Colour', type: 'colour', value: '#7a7a7a' }, { key: 'tile', label: 'Repeat across the page', type: 'toggle', value: false }],
    build: (v) => ({ steps: [{ op: 'stamp', pages: s(v, 'pages'), text: s(v, 'text'), position: s(v, 'position') as Anchor, size: n(v, 'size'), margin: 36, colour: s(v, 'colour'), opacity: n(v, 'opacity') / 100, angle: n(v, 'angle'), tile: b(v, 'tile') }], pattern: '{stem}-watermarked.pdf' }) }),
  form({ id: 'pdf-details', name: 'Title and details', summary: 'Edit title, author, subject and keywords', icon: 'info', group: 'Edit PDF', aliases: 'metadata properties author language', many: true, button: 'Save details',
    fields: [...([['title', 'Title'], ['author', 'Author'], ['subject', 'Subject'], ['keywords', 'Keywords']] as const).map(([key, label]): Field => ({ key, label, type: 'text', value: '', optional: true, placeholder: 'Leave unchanged' })), { key: 'language', label: 'Language', type: 'text', value: '', optional: true, placeholder: 'For example en-IE' }, { key: 'clear', label: 'Clear the fields left empty', type: 'toggle', value: false }],
    build: (v) => { const f = (k: string) => (s(v, k) || b(v, 'clear') ? s(v, k) : undefined); return { steps: [{ op: 'pdf-info', title: f('title'), author: f('author'), subject: f('subject'), keywords: f('keywords'), language: s(v, 'language') || undefined }], pattern: '{stem}-edited.pdf' }; } }),
  form({ id: 'flatten', name: 'Flatten', summary: 'Make comments and form entries permanent', icon: 'flatten', group: 'Edit PDF', aliases: 'merge layers lock form print', many: true, button: 'Flatten', fields: [{ key: 'notes', label: 'Comments and drawings', type: 'toggle', value: true }, { key: 'forms', label: 'Form fields', type: 'toggle', value: true }], build: (v) => ({ steps: [{ op: 'flatten', annotations: b(v, 'notes'), forms: b(v, 'forms') }], pattern: '{stem}-flattened.pdf' }) }),
  form({ id: 'compress-pdf', name: 'Compress PDF', summary: 'Make a PDF smaller, or fit a size limit', icon: 'compress', group: 'Edit PDF', aliases: 'shrink reduce smaller under 200 kb email optimise size', many: true, button: 'Compress',
    fields: [{ key: 'preset', label: 'Best for', type: 'select', value: 'screen', options: [['lossless', 'No quality loss'], ['print', 'Printing, 300 DPI'], ['screen', 'Email and screens, 150 DPI'], ['smallest', 'Smallest file, 96 DPI']] }, { key: 'limit', label: 'Size limit', type: 'limit', value: null, hint: 'Optional. The clearest version under the limit is chosen' }],
    build: (v) => ({ steps: [{ op: 'compress-pdf', preset: s(v, 'preset') as Preset, maxBytes: some(v, 'limit') }], pattern: '{stem}-compressed.pdf' }) }),
  simple('grayscale-pdf', 'PDF to greyscale', 'Remove colour, keeping text sharp', 'contrast', 'Edit PDF', 'black white grey gray ink', 'Convert', { op: 'grayscale-pdf' }, '{stem}-greyscale.pdf'),
  simple('repair-pdf', 'Repair PDF', 'Recover pages from a damaged file', 'repair', 'Edit PDF', 'fix broken corrupt recover', 'Repair', { op: 'repair-pdf' }, '{stem}-repaired.pdf'),
  form({ id: 'ocr', name: 'Recognise text', summary: 'Make scans searchable', icon: 'scan-text', group: 'Convert', aliases: 'ocr make searchable scan text recognition', many: true, button: 'Recognise text', fields: [{ key: 'languages', label: 'Languages in the document', type: 'languages', value: ['eng'] }, { key: 'replace', label: 'Redo earlier recognition', type: 'toggle', value: false }], build: (v) => ({ steps: [{ op: 'ocr', languages: v.languages as string[], mode: b(v, 'replace') ? 'replace' : 'missing' }], pattern: '{stem}-searchable.pdf' }) }),

  form({ id: 'images-to-pdf', name: 'Images to PDF', summary: 'Turn pictures or phone scans into a PDF', icon: 'page', group: 'Convert', aliases: 'jpg png heic webp photo scan scanner receipt', kinds: I, many: true, ordered: true, button: 'Create PDF',
    fields: [{ key: 'paper', label: 'Page size', type: 'select', value: 'a4', options: [['original', 'Match each picture'], ...paperNames] }, { key: 'margin', label: 'Margin', type: 'length', value: 0, min: 0 }, { key: 'ocr', label: 'Recognise text', type: 'toggle', value: false, hint: 'Makes the PDF searchable' }, { key: 'languages', label: 'Languages', type: 'languages', value: ['eng'], when: (v) => b(v, 'ocr') }],
    build: (v, f) => ({ steps: [assemble(f, v), ...(b(v, 'ocr') ? [{ op: 'ocr', languages: v.languages as string[], mode: 'missing' } satisfies Operation] : [])], combine: true, pattern: '{stem}.pdf' }) }),
  office('office-to-pdf', 'Documents to PDF', 'doc', 'word excel powerpoint docx xlsx pptx odt rtf office'),
  form({ id: 'text-to-pdf', name: 'Web page or text to PDF', summary: 'HTML, Markdown and plain text files', icon: 'code', group: 'Convert', aliases: 'html markdown md txt', kinds: D, many: true, button: 'Convert to PDF', fields: [paper(), turned, { key: 'margin', label: 'Margin', type: 'length', value: 56.7, min: 0 }], build: (v) => { const [width, height] = sheet(v); return { steps: [{ op: 'markup-to-pdf', width, height, margin: n(v, 'margin') }], pattern: '{stem}.pdf' }; } }),
  images('pdf-to-jpg', 'jpeg', 'JPG', 'jpeg picture export pages'),
  images('pdf-to-png', 'png', 'PNG', 'picture export pages transparent'),
  images('pdf-to-webp', 'webp', 'WebP', 'picture export pages web'),
  simple('extract-images', 'Extract pictures', 'Save the original pictures inside a PDF', 'extract', 'Convert', 'photos embedded', 'Extract', { op: 'extract-images' }, '{stem}-{part}.{ext}'),
  simple('pdf-to-word', 'PDF to Word', 'An editable document with approximate layout', 'doc', 'Convert', 'docx', 'Convert', { op: 'pdf-to-docx' }, '{stem}.docx'),
  simple('pdf-to-excel', 'PDF to Excel', 'Tables become spreadsheet cells', 'table', 'Convert', 'xlsx spreadsheet', 'Convert', { op: 'pdf-to-xlsx' }, '{stem}.xlsx'),
  simple('pdf-to-csv', 'PDF to CSV', 'Tables as plain data', 'table', 'Convert', 'data', 'Convert', { op: 'pdf-to-csv' }, '{stem}-{part}.csv'),
  simple('pdf-to-powerpoint', 'PDF to PowerPoint', 'One slide per page with editable text', 'slides', 'Convert', 'pptx slides', 'Convert', { op: 'pdf-to-pptx' }, '{stem}.pptx'),
  simple('pdf-to-text', 'PDF to text', 'Just the words', 'text', 'Convert', 'txt plain extract copy', 'Convert', { op: 'pdf-to-text' }, '{stem}.txt'),
  simple('pdf-to-markdown', 'PDF to Markdown', 'Headings, lists and tables as Markdown', 'code', 'Convert', 'md notes', 'Convert', { op: 'pdf-to-markdown' }, '{stem}.md'),
  simple('pdf-to-html', 'PDF to web page', 'A simple HTML version', 'code', 'Convert', 'html', 'Convert', { op: 'pdf-to-html' }, '{stem}.html'),

  { id: 'resize-image', view: 'image', panel: 'resize', name: 'Resize image', summary: 'Exact pixels, print size or percentage', icon: 'resize', group: 'Images', aliases: 'scale dimensions id passport photo width height upscale enlarge', kinds: I },
  { id: 'compress-image', view: 'compress', name: 'Compress image', summary: 'Without loss, or under an exact size', icon: 'compress', group: 'Images', aliases: 'shrink reduce smaller under 200 kb target size optimise', kinds: I },
  { id: 'convert', view: 'image', panel: 'export', name: 'Convert', summary: 'JPG, PNG, WebP, AVIF, TIFF, HEIC and more', icon: 'convert', group: 'Images', aliases: 'heic format jpg png webp avif svg tiff ico change', kinds: I },
  { id: 'crop-image', view: 'image', panel: 'crop', name: 'Crop image', summary: 'Trim to a shape or ratio', icon: 'crop', group: 'Images', aliases: 'cut trim ratio square', kinds: I },
  { id: 'rotate-image', view: 'image', panel: 'rotate', name: 'Rotate and flip', summary: 'Straighten, turn or mirror', icon: 'rotate', group: 'Images', aliases: 'straighten mirror turn', kinds: I },
  { id: 'adjust-image', view: 'image', panel: 'adjust', name: 'Light and colour', summary: 'Brightness, contrast, colour, sharpness', icon: 'sliders', group: 'Images', aliases: 'enhance exposure saturation grayscale black white sharpen denoise blur', kinds: I },
  { id: 'mark-image', view: 'image', panel: 'mark', name: 'Text, watermark and blur', summary: 'Label a picture or hide parts of it', icon: 'stamp', group: 'Images', aliases: 'watermark caption hide face pixelate censor', kinds: I },
  form({ id: 'image-privacy', name: 'Remove photo details', summary: 'Delete location, camera and personal data', icon: 'shield', group: 'Images', aliases: 'exif gps metadata location privacy strip', kinds: I, many: true, button: 'Remove details', fields: [{ key: 'all', label: 'Remove', type: 'choice', value: 'remove-personal', options: [['remove-personal', 'Personal data'], ['strip', 'Everything']], hint: 'Colour information is kept with the first choice' }], build: (v) => ({ steps: [{ op: 'metadata', policy: s(v, 'all') === 'strip' ? 'strip' : 'remove-personal' }], pattern: '{stem}-clean.{ext}' }) }),

  form({ id: 'protect', name: 'Protect PDF', summary: 'Add a password with AES-256 encryption', icon: 'lock', group: 'Protect and review', aliases: 'encrypt password secure permissions restrict', many: true, button: 'Protect', caution: 'A forgotten password can’t be recovered. Keep it somewhere safe.',
    fields: [{ key: 'user', label: 'Password to open', type: 'password', value: '' }, { key: 'again', label: 'Repeat the password', type: 'password', value: '' }, { key: 'owner', label: 'Permissions password', type: 'password', value: '', optional: true, hint: 'Needed later to lift the limits below', advanced: true }, { key: 'print', label: 'Allow printing', type: 'toggle', value: true, advanced: true }, { key: 'copy', label: 'Allow copying', type: 'toggle', value: true, advanced: true }, { key: 'edit', label: 'Allow changes', type: 'toggle', value: true, advanced: true }],
    build: (v) => { if (v.user !== v.again) throw { code: 'invalidRequest', detail: 'the passwords don’t match' }; return { steps: [{ op: 'protect', user: String(v.user), owner: String(v.owner), allow: { print: b(v, 'print'), copy: b(v, 'copy'), edit: b(v, 'edit') } }], pattern: '{stem}-protected.pdf' }; } }),
  simple('unlock', 'Remove password', 'Save a copy that opens freely', 'unlock', 'Protect and review', 'decrypt unlock password', 'Remove password', { op: 'unlock' }, '{stem}-unlocked.pdf'),
  simple('sanitise', 'Remove hidden data', 'Scripts, attachments, comments and metadata', 'shield', 'Protect and review', 'sanitize clean metadata privacy javascript', 'Clean', { op: 'sanitise' }, '{stem}-clean.pdf'),
  { id: 'compare', view: 'compare', name: 'Compare documents', summary: 'See what changed between two PDFs', icon: 'compare', group: 'Protect and review', aliases: 'diff difference changes versions', kinds: P, many: true },

  { id: 'batch', view: 'batch', name: 'Batch and recipes', summary: 'Repeat steps on many files or a whole folder', icon: 'batch', group: 'Automate', aliases: 'bulk many folder automate recipe watch hot folder', kinds: ['image', 'pdf', 'document'], many: true },
];
export const groups: Group[] = ['Edit PDF', 'Organise pages', 'Convert', 'Images', 'Protect and review', 'Automate'];
const byId = new Map(tools.map((t) => [t.id, t]));
export const toolById = (id: string): Tool | undefined => byId.get(id);
export const start = (fields: Field[]): Values => Object.fromEntries(fields.map((f) => [f.key, f.value]));

/** Words match anywhere in the name, description or aliases; names rank first. */
export function findTools(query: string): Tool[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return tools;
  const score = (t: Tool): number => {
    const name = t.name.toLowerCase(), rest = `${t.summary} ${t.aliases}`.toLowerCase();
    let total = 0;
    for (const w of words) { const p = name.startsWith(w) ? 6 : name.includes(w) ? 4 : rest.split(/[\s,]+/).some((x) => x.startsWith(w)) ? 2 : rest.includes(w) ? 1 : 0; if (!p) return 0; total += p; }
    return total;
  };
  return tools.map((t): [Tool, number] => [t, score(t)]).filter((x) => x[1] > 0).sort((a, z) => z[1] - a[1]).map((x) => x[0]);
}

/** Problems shown beside a field; empty when the form can run. */
export function problems(fields: Field[], v: Values): Record<string, string> {
  const out: Record<string, string> = {};
  for (const f of fields) {
    if (f.when && !f.when(v)) continue;
    const x = v[f.key];
    if (f.type === 'number' || f.type === 'length') {
      if (x === null || x === '') { if (f.type === 'length' || !f.optional) out[f.key] = 'Enter a number'; }
      else if (!Number.isFinite(Number(x))) out[f.key] = 'Enter a number';
      else if (f.min !== undefined && Number(x) < f.min) out[f.key] = f.type === 'length' ? 'Use a larger value' : `Use ${f.min} or more`;
      else if (f.max !== undefined && Number(x) > f.max) out[f.key] = f.type === 'length' ? 'Use a smaller value' : `Use ${f.max} or less`;
    } else if ((f.type === 'text' || f.type === 'password') && !f.optional && !String(x ?? '').trim()) out[f.key] = 'This can’t be empty';
    else if (f.type === 'pages' && !String(x ?? '').trim()) out[f.key] = 'Enter pages, or all';
    else if (f.type === 'languages' && !(x as string[]).length) out[f.key] = 'Choose at least one language';
  }
  return out;
}
