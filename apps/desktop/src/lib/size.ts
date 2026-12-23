/** Words for what makes a PDF large, and what can be done when a size limit can’t be met. */
import type { FfError } from '@/bindings/FfError';
import type { Losses } from '@/bindings/Losses';
import type { Preset } from '@/bindings/Preset';
import type { SizeAsk } from '@/bindings/SizeAsk';
import type { SizeItem } from '@/bindings/SizeItem';
import type { SizeKind } from '@/bindings/SizeKind';
import type { SizeReason } from '@/bindings/SizeReason';
import { bytes, plural } from './format';
import type { Values } from './tools';

export const kinds: Record<SizeKind, string> = {
  photo: 'Photographs',
  scan: 'Scanned text',
  'black-white': 'Black-and-white scans',
  drawing: 'Logos and diagrams',
  mask: 'Transparency of pictures',
  font: 'Fonts',
  content: 'Text and lines',
  attachment: 'Attached files',
  details: 'Colour profiles and hidden details',
  structure: 'Lists and earlier versions',
};
const one: Record<SizeKind, string> = {
  photo: 'Photograph',
  scan: 'Scanned text',
  'black-white': 'Black-and-white scan',
  drawing: 'Logo or diagram',
  mask: 'Transparency',
  font: 'Font',
  content: 'Text and lines',
  attachment: 'Attached file',
  details: 'Hidden detail',
  structure: 'Structure',
};
/** Why a part keeps its size, then what could change that. */
export const reasons: Record<SizeReason, string> = {
  shrinks: 'Gets smaller with these settings.',
  'already-fine': 'It already has the chosen resolution and quality. A stronger setting makes it smaller.',
  'already-packed': 'Saving it again would not make it smaller. A stronger setting may.',
  readable: 'Kept clear enough for small print. A lower image resolution and quality under More options go further.',
  sharp: 'Exact colours and hard edges would blur, so it stays exact. Only rebuilding pages as images changes it.',
  'exact-shapes': 'Black and white is already packed without loss. Only rebuilding pages as images may go further.',
  'print-colours': 'Colours for printing stay inks with this setting. Recommended, Email and Strong convert them for screens.',
  'spot-colours': 'An ink with its own name is never converted. Only rebuilding pages as images changes it.',
  'colour-key': 'Some of its colours are see-through, so every point has to stay.',
  unreadable: 'It is stored in a way that can’t be read here, so it stays as it is.',
  lossless: 'Lossless keeps every point. Any other setting makes pictures smaller.',
  'whole-font': 'It holds letters this document doesn’t use. A size limit, Email or Strong takes them out.',
  'form-font': 'Form fields may still need its letters.',
  'letters-in-use': 'Only some letters are inside. Those the document needs stay.',
  exact: 'Text and lines are already packed and always stay sharp.',
  'not-on-page': 'Part of a comment, stamp or pattern, which stays exact.',
  'kept-on-purpose': 'Compressing keeps it. Clean before sharing can remove it.',
};
/** What a part is, with its size in points where it has one. */
export function describeItem(i: SizeItem): string {
  const what = i.name ? `${one[i.kind]} ${i.name}` : one[i.kind];
  return i.width ? `${what}, ${i.width} × ${i.height}${i.dpi ? ` at ${i.dpi} DPI` : ''}` : what;
}
export function where(i: SizeItem, pages: number): string {
  if (!i.shared || pages < 2) return '';
  const list = i.pages.map((p) => p + 1);
  return i.shared === 1
    ? `Page ${list[0]}`
    : i.shared <= 4
      ? `Shared by pages ${list.slice(0, -1).join(', ')} and ${list.at(-1)}, counted once`
      : `Shared by ${i.shared} pages, counted once`;
}

/** What pages that become pictures would no longer have, counted. */
export function lost(l: Losses): string[] {
  const some = (n: number, a: string, b?: string) => (n ? [plural(n, a, b)] : []);
  return [
    ...some(l.textPages, 'page with text to search and copy', 'pages with text to search and copy'),
    ...some(l.links, 'link'),
    ...some(l.fields, 'form field'),
    ...some(l.bookmarks, 'bookmark'),
    ...some(l.comments, 'comment', 'comments, which are drawn into the pages'),
    ...some(l.attachments, 'attached file'),
    ...some(l.layers, 'layer'),
    ...(l.tagged ? ['The reading order for screen readers'] : []),
    ...(l.signed ? ['The signature'] : []),
  ];
}

/** The part of the settings of Compress PDF that decides what happens to pictures. */
export function asked(v: Values): SizeAsk {
  const n = (k: string) => (v[k] === null || v[k] === '' || v[k] === undefined ? null : Number(v[k]));
  const p = String(v.preset);
  return {
    preset: (p === 'extreme' ? 'smallest' : p === 'target' || p === 'reconstruct' ? 'screen' : p) as Preset,
    limited: !!v.limit,
    dpi: n('dpi') ?? (p === 'extreme' ? 60 : null),
    quality: n('quality') ?? (p === 'extreme' ? 32 : null),
  };
}

export interface Way {
  id: 'closest' | 'less-detail' | 'allow-loss' | 'rebuild' | 'split';
  label: string;
  hint: string;
  /** Settings to change. */
  values?: Values;
  /** Can start at once, because nothing has to be agreed to first. */
  run?: boolean;
}
/** What to try when a size limit is out of reach, from the least loss to the most. */
export function ways(e: FfError, v: Values, pages: number): Way[] {
  if (e.code !== 'sizeUnreachable') return [];
  const out: Way[] = [
    {
      id: 'closest',
      label: `Allow ${bytes(e.smallestBytes)}`,
      hint: e.dpi
        ? `The smallest result tested, with pictures at up to ${e.dpi} DPI and quality ${e.quality}.`
        : 'The smallest result tested.',
      // Rounded up, because the next attempt may differ by a few bytes.
      values: { limit: Math.ceil(e.smallestBytes / 1000) * 1000 },
      run: true,
    },
  ];
  if (v.preset === 'lossless')
    out.push({
      id: 'allow-loss',
      label: 'Allow pictures to lose detail',
      hint: 'Text and lines stay sharp.',
      values: { preset: 'target' },
      run: true,
    });
  else if (v.preset !== 'reconstruct' && ((e.dpi ?? 0) > 72 || (e.quality ?? 0) > 30))
    out.push({
      id: 'less-detail',
      label: 'Allow pictures down to 72 DPI',
      hint: 'Small print in scans may become hard to read. Check the result.',
      values: { preset: v.preset === 'extreme' ? 'target' : v.preset!, dpi: 72, quality: 30 },
      run: true,
    });
  if (v.preset !== 'reconstruct')
    out.push({
      id: 'rebuild',
      label: 'Rebuild pages as images…',
      hint: 'You see what would be lost before you agree.',
      values: { preset: 'reconstruct', approve: false, dpi: null, quality: null },
    });
  if (pages > 1) out.push({ id: 'split', label: 'Split the document', hint: 'Several smaller files may each fit.' });
  return out;
}
