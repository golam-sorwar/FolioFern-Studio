/** Blocks that can be put in, and what can be done to a table. */
import type { IconName } from '@/lib/icons';
import type { Desk } from './desk';
import type { Act } from './table';

export interface Snippet {
  id: string;
  label: string;
  icon: IconName;
  words?: string;
  /** Between two \u0001 stands what is selected afterwards. One alone is where the cursor goes. */
  text: (d: Desk) => string;
}
/** The first number that no note has yet. */
function note(d: Desk): number {
  const text = d.lines.all();
  let n = 1;
  while (text.includes(`[^${n}]`)) n++;
  return n;
}
export const snippets: Snippet[] = [
  {
    id: 'table',
    label: 'Table',
    icon: 'table',
    text: () => '| \u0001Heading\u0001 | Heading |\n| :------ | :------ |\n|         |         |',
  },
  { id: 'code', label: 'Code', icon: 'code', words: 'fence block program', text: () => '```\u0001\n\n```' },
  { id: 'formula', label: 'Formula', icon: 'nup', words: 'maths equation tex', text: () => '$$\n\u0001x = y\u0001\n$$' },
  { id: 'call-note', label: 'Note box', icon: 'info', words: 'callout alert', text: () => '> [!note]\n> \u0001' },
  { id: 'call-tip', label: 'Tip box', icon: 'star', words: 'callout alert', text: () => '> [!tip]\n> \u0001' },
  { id: 'call-warning', label: 'Warning box', icon: 'warning', words: 'callout alert', text: () => '> [!warning]\n> \u0001' },
  { id: 'rule', label: 'Line across the page', icon: 'minus', words: 'rule divider separator', text: () => '---\n\n\u0001' },
  { id: 'page-break', label: 'Page break', icon: 'plus-page', words: 'print', text: () => '<!-- pagebreak -->\n\n\u0001' },
  {
    id: 'terms',
    label: 'Term and meaning',
    icon: 'book',
    words: 'definition list glossary',
    text: () => '\u0001Term\u0001\n: Meaning',
  },
  { id: 'footnote', label: 'Text of a footnote', icon: 'note', words: 'note', text: (d) => `[^${note(d)}]: \u0001` },
  {
    id: 'details',
    label: 'Part that can be opened',
    icon: 'chevron-down',
    words: 'details fold collapse',
    text: () => '> [!note]- \u0001Title\u0001\n> ',
  },
  {
    id: 'date',
    label: 'Date of today',
    icon: 'history',
    words: 'today',
    text: () => new Date().toLocaleDateString(undefined, { dateStyle: 'long' }),
  },
];
export const tableActs: { act: Act; label: string; icon: IconName }[] = [
  { act: 'format', label: 'Put the columns in line', icon: 'align-justify' },
  { act: 'row-above', label: 'Row above', icon: 'plus' },
  { act: 'row-below', label: 'Row below', icon: 'plus' },
  { act: 'row-copy', label: 'Copy the row below', icon: 'copy' },
  { act: 'row-up', label: 'Move the row up', icon: 'up' },
  { act: 'row-down', label: 'Move the row down', icon: 'down' },
  { act: 'row-delete', label: 'Delete the row', icon: 'trash' },
  { act: 'column-left', label: 'Column to the left', icon: 'plus' },
  { act: 'column-right', label: 'Column to the right', icon: 'plus' },
  { act: 'column-copy', label: 'Copy the column', icon: 'copy' },
  { act: 'column-back', label: 'Move the column left', icon: 'left' },
  { act: 'column-on', label: 'Move the column right', icon: 'chevron' },
  { act: 'column-delete', label: 'Delete the column', icon: 'trash' },
  { act: 'align-left', label: 'Column to the left edge', icon: 'align-left' },
  { act: 'align-centre', label: 'Column in the middle', icon: 'align-centre' },
  { act: 'align-right', label: 'Column to the right edge', icon: 'align-right' },
  { act: 'align-none', label: 'Column without a side', icon: 'align-justify' },
  { act: 'sort-up', label: 'Sort rows, smallest first', icon: 'down' },
  { act: 'sort-down', label: 'Sort rows, largest first', icon: 'up' },
  { act: 'heading-down', label: 'Turn the heading into a row', icon: 'text' },
  { act: 'heading-up', label: 'Turn the first row into the heading', icon: 'text' },
];
