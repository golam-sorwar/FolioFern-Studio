/** Plain words, and a next step where the app has one, for each automatic finding. */
import type { Finding } from '@/bindings/Finding';
export interface Explained {
  title: string;
  text?: string;
  tool?: string;
  action?: string;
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
  layers: (d) => ({ title: 'Has layers that may be hidden', text: d }),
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
