/** Plain words, and a next step where the app has one, for each automatic finding. */
import type { Finding } from '@/bindings/Finding';
import type { ImageInfo } from '@/bindings/ImageInfo';
import type { PageNote } from '@/bindings/PageNote';
import { formatName } from './describe';
import { plural } from './format';
import type { Values } from './tools';
export interface Explained {
  title: string;
  text?: string;
  tool?: string;
  action?: string;
  /** What the tool should already have filled in. */
  values?: Values;
}
const known: Record<string, (d: string) => Explained> = {
  tagged: () => ({ title: 'Has reading structure' }),
  'not-tagged': () => ({
    title: 'No reading structure',
    text: 'Screen readers have to guess the order. Add tags in the program that made the document; this app can’t create them.',
  }),
  titled: () => ({ title: 'Has a title' }),
  'no-title': () => ({
    title: 'No title',
    text: 'Readers hear or see only the file name.',
    tool: 'pdf-details',
    action: 'Add a title',
  }),
  language: (d) => ({ title: `Language set to ${d}` }),
  'no-language': () => ({
    title: 'No language',
    text: 'Text may be read aloud with the wrong voice.',
    tool: 'pdf-details',
    action: 'Set the language',
  }),
  'pictures-of-text': () => ({
    title: 'Pages without readable text',
    text: 'They look like scans, so they can’t be searched or read aloud.',
    tool: 'ocr',
    action: 'Recognise text',
  }),
  'no-alternative-text': (d) => ({
    title: 'Pictures without a description',
    text: `${d} tagged pictures say nothing to a screen reader.`,
  }),
  'alternative-text': (d) => ({
    title: 'Tagged pictures have descriptions',
    text: `${d} found. Read them to judge their quality.`,
  }),
  'fields-without-description': (d) => ({
    title: 'Form fields without a description',
    text: `${d} found. Screen readers announce only their internal names.`,
  }),
  'no-bookmarks': (d) => ({ title: 'No bookmarks', text: `They help people move around ${d} pages.` }),
  'needs-a-person': () => ({ title: 'Needs a person', text: 'Check reading order, colour contrast and meaning yourself.' }),
  'fonts-included': () => ({ title: 'All fonts are included' }),
  'fonts-missing': (d) => ({
    title: 'Fonts are missing',
    text: `${d}. Another computer may show different letters.`,
    tool: 'archive-pdf',
    action: 'Make a copy with fonts included',
  }),
  'empty-boxes': (d) => ({
    title: 'Some letters show as empty boxes',
    text: `${d} letters have no shape in their font. Export the document again from the program that made it.`,
  }),
  'unknown-letters': (d) => ({
    title: 'Some letters can’t be copied or read aloud',
    text: `${d} letters are drawn but don’t say what they are. Export the document again, or recognise the text on a scan of it.`,
  }),
  'soft-pictures': (d) => ({
    title: 'Pictures may look soft in print',
    text: `The lowest is ${d} pixels per inch. 300 is usual for printing.`,
  }),
  'print-colour': () => ({ title: 'Uses print colour (CMYK)', text: 'Colours on screen are approximate.' }),
  'screen-colour': () => ({
    title: 'Uses screen colour or grey',
    text: 'A print shop may convert it, which can shift bright colours.',
  }),
  'mixed-sizes': () => ({
    title: 'Page sizes differ',
    text: 'Compared with the first page.',
    tool: 'page-size',
    action: 'Use one page size',
  }),
  transparency: () => ({ title: 'Uses transparency', text: 'Older print systems may need it flattened.' }),
  'descriptive-data': (d) => ({
    title: 'Contains descriptive details',
    text: `Includes ${d}.`,
    tool: 'sanitise',
    action: 'Remove hidden data',
  }),
  scripts: (d) => ({
    title: 'Contains scripts',
    text: `${d} found. This app never runs them.`,
    tool: 'sanitise',
    action: 'Remove hidden data',
  }),
  attachments: (d) => ({ title: 'Has attached files', text: d, tool: 'sanitise', action: 'Remove hidden data' }),
  layers: (d) => ({ title: 'Has layers that may be hidden', text: d, tool: 'sanitise', action: 'Look for hidden data' }),
  comments: () => ({
    title: 'Has comments or drawings',
    text: 'They may show names and earlier thoughts.',
    tool: 'sanitise',
    action: 'Remove hidden data',
  }),
  'earlier-versions': (d) => ({
    title: 'Earlier versions are stored inside',
    text: `${d} saved updates found. Older content may be recoverable.`,
    tool: 'sanitise',
    action: 'Remove hidden data',
  }),
  'nothing-hidden': () => ({ title: 'Nothing hidden was found' }),
};
export const explainFinding = (f: Finding): Explained =>
  known[f.code]?.(f.detail) ?? { title: f.code.replaceAll('-', ' '), text: f.detail };

/** Page numbers from one, with runs joined: 1-3, 7. */
export function pageRuns(pages: number[]): string {
  const out: [number, number][] = [];
  for (const p of pages) {
    const last = out.at(-1);
    if (last && last[1] === p - 1) last[1] = p;
    else out.push([p, p]);
  }
  return out.map(([a, z]) => (a === z ? `${a + 1}` : `${a + 1}-${z + 1}`)).join(', ');
}
export interface PageGroup extends Explained {
  key: string;
  pages: string;
}
const which = (notes: PageNote[], f: (n: PageNote) => boolean) => notes.flatMap((n, i) => (f(n) ? [i] : []));
/** What the pages are made of, each group with the step that helps. */
export function pageGroups(notes: PageNote[]): PageGroup[] {
  const out: PageGroup[] = [];
  const add = (key: string, pages: number[], x: (n: string) => Explained) => {
    if (pages.length) out.push({ key, pages: pageRuns(pages), ...x(plural(pages.length, 'page')) });
  };
  add(
    'text',
    which(notes, (n) => n.kind === 'text'),
    (n) => ({ title: `${n} with text` }),
  );
  add(
    'scan',
    which(notes, (n) => n.kind === 'scan'),
    (n) => ({
      title: `${n} scanned, without text`,
      text: 'The words can’t be searched, copied or read aloud yet.',
      tool: 'ocr',
      action: 'Recognise text',
    }),
  );
  add(
    'searchable',
    which(notes, (n) => n.kind === 'scan-with-words'),
    (n) => ({ title: `${n} scanned, with recognised text` }),
  );
  add(
    'drawing',
    which(notes, (n) => n.kind === 'graphics'),
    (n) => ({ title: `${n} with pictures or drawings only` }),
  );
  add(
    'outlines',
    which(notes, (n) => n.kind === 'outlines'),
    (n) => ({
      title: `${n} with letters drawn as shapes`,
      text: 'They look like text but can’t be searched or edited. Recognising the text adds words behind them.',
      tool: 'ocr',
      action: 'Recognise text',
    }),
  );
  const empty = which(notes, (n) => n.kind === 'empty');
  add('empty', empty, (n) => ({
    title: `${n} empty`,
    ...(empty.length < notes.length
      ? { tool: 'remove-pages', action: 'Remove empty pages', values: { pages: pageRuns(empty) } }
      : {}),
  }));
  // Every picture on these pages is finer than a printer can show.
  add(
    'fine',
    which(notes, (n) => (n.dpi ?? 0) > 330),
    (n) => ({
      title: `${n} with finer pictures than printing needs`,
      text: 'Reducing them to 300 DPI makes the file smaller. The result shows by how much.',
      tool: 'compress-pdf',
      action: 'Compress for printing',
      values: { preset: 'print' },
    }),
  );
  return out;
}

/** What the facts about a picture mean for sharing and printing it. */
export function pictureFindings(i: ImageInfo): (Explained & { key: string; serious: boolean })[] {
  const out: (Explained & { key: string; serious: boolean })[] = [];
  const format = formatName[i.format] ?? i.format.toUpperCase();
  if (i.hasGps)
    out.push({
      key: 'place',
      serious: true,
      title: 'Says where it was taken',
      text: 'The place is stored inside the file.',
      tool: 'image-privacy',
      action: 'Remove photo details',
    });
  else if (i.metadata.length)
    out.push({
      key: 'details',
      serious: false,
      title: 'Contains hidden details',
      text: i.metadata.join(', '),
      tool: 'image-privacy',
      action: 'Remove photo details',
    });
  if (i.extensionMismatch)
    out.push({
      key: 'name',
      serious: true,
      title: `This is really a ${format} file`,
      text: 'Its name says otherwise, so some programs may refuse it.',
      tool: 'convert',
      action: 'Save in the right format',
    });
  if (i.channels === 4 && !i.alpha)
    out.push({
      key: 'print-colour',
      serious: false,
      title: 'Uses print colour (CMYK)',
      text: 'Websites often can’t show it.',
      tool: 'convert',
      action: 'Convert for screens',
    });
  if (i.frames > 1)
    out.push({
      key: 'frames',
      serious: false,
      title: `Holds ${plural(i.frames, 'picture')}`,
      text: 'Most tools use the first one.',
    });
  return out;
}
