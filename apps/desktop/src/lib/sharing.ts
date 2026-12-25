/** Words for what a document holds besides its pages, and for text that often should not be shared. */
import type { CleanPart } from '@/bindings/CleanPart';
import type { HiddenItem } from '@/bindings/HiddenItem';
import type { SensitiveKind } from '@/bindings/SensitiveKind';
import { pageRuns } from './findings';

export const parts: Record<CleanPart, { name: string; about: string }> = {
  details: { name: 'Document details', about: 'Title, author, dates and program names' },
  'picture-details': { name: 'Picture details', about: 'Camera, date and place stored in pictures' },
  attachments: { name: 'Attached files', about: 'Files that travel inside this one' },
  comments: { name: 'Comments and drawings', about: 'Notes, highlights and names of reviewers' },
  forms: { name: 'Form fields', about: 'Fields become plain text. Answers that show on the page stay there' },
  scripts: { name: 'Scripts and actions', about: 'Things that start by themselves or run code' },
  links: { name: 'Web links', about: 'Addresses may hold personal codes' },
  thumbnails: { name: 'Small page pictures', about: 'They may show an older state of a page' },
  'hidden-layers': { name: 'Hidden layers', about: 'Content that is switched off' },
  'hidden-text': { name: 'Invisible text', about: 'Often from text recognition. Without it, scans can’t be searched' },
  'outside-page': { name: 'Content outside the page', about: 'Cropped away, but still in the file' },
  signatures: { name: 'Certificate signatures', about: 'A changed copy can’t keep them' },
  'earlier-versions': { name: 'Earlier versions', about: 'Saved states that can be brought back' },
  covered: {
    name: 'Covered content',
    about: 'Check faint or tiny text and anything hidden by another object. Use Redact to remove it.',
  },
};
/** Every new copy loses these, whatever is chosen. */
export const always: CleanPart[] = ['signatures', 'earlier-versions'];
/** Removing these changes what people can do with the document, so they are left on until asked. */
const careful: CleanPart[] = ['forms', 'links', 'hidden-text'];
export const suggested = (found: HiddenItem[]): CleanPart[] =>
  found.filter((f) => f.removable && !careful.includes(f.part)).map((f) => f.part);
export function whereabouts(i: HiddenItem): string {
  const bits = [
    i.count > 1 && `${i.count.toLocaleString()} found`,
    i.pages.length > 0 && `${i.pages.length === 1 ? 'page' : 'pages'} ${pageRuns(i.pages)}`,
    i.examples.join(', '),
  ].filter(Boolean);
  const s = bits.join(' · ');
  return s.charAt(0).toUpperCase() + s.slice(1);
}

export const kinds: [SensitiveKind, string][] = [
  ['email', 'Email addresses'],
  ['phone', 'Phone numbers'],
  ['card', 'Card numbers'],
  ['bank-account', 'Bank accounts'],
  ['identity', 'Identity numbers'],
  ['date', 'Dates'],
  ['web', 'Web addresses'],
];
export const kindName: Record<SensitiveKind, string> = {
  term: 'Your words',
  ...(Object.fromEntries(kinds) as Record<Exclude<SensitiveKind, 'term'>, string>),
};
