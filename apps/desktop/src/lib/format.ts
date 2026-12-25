import type { CleanPart } from '@/bindings/CleanPart';
import type { FfError } from '@/bindings/FfError';
import type { JobItem } from '@/bindings/JobItem';
import type { LengthUnit } from '@/bindings/LengthUnit';
import type { PictureDifference } from '@/bindings/PictureDifference';
import type { Warning } from '@/bindings/Warning';
import { languageName } from './languages';
import { parts } from './sharing';

const digits = (n: number, max: number) => n.toLocaleString(undefined, { maximumFractionDigits: max });
export function bytes(n: number): string {
  if (n < 1000) return `${n} B`;
  const units = ['KB', 'MB', 'GB'];
  let v = n / 1000,
    i = 0;
  while (v >= 999.95 && i < 2) {
    v /= 1000;
    i++;
  }
  return `${digits(v, v < 10 ? 2 : v < 100 ? 1 : 0)} ${units[i]}`;
}
export const exact = (n: number) => `${n.toLocaleString()} bytes`;
export function change(before: number, after: number): string {
  if (!before || before === after) return 'Same size';
  const p = Math.abs(1 - after / before) * 100;
  return `${p < 1 || (after < before && p > 99) ? digits(Math.min(99.9, p), 1) : Math.round(p)}% ${after < before ? 'smaller' : 'larger'}`;
}
/** Conversion from points. */
export const perPoint: Record<LengthUnit, number> = { mm: 25.4 / 72, cm: 2.54 / 72, in: 1 / 72 };
export const fromPt = (pt: number, u: LengthUnit) =>
  Math.round(pt * perPoint[u] * (u === 'mm' ? 10 : 100)) / (u === 'mm' ? 10 : 100);
export const toPt = (v: number, u: LengthUnit) => v / perPoint[u];
export const byteUnits = { KB: 1e3, MB: 1e6, GB: 1e9, KiB: 1024, MiB: 1048576, GiB: 1073741824 };
export type ByteUnit = keyof typeof byteUnits;
/** Byte limit for a size such as 200 KB. Strictly below when asked. */
export function byteLimit(value: number, unit: ByteUnit, strict = false): number | null {
  const n = value * byteUnits[unit];
  if (!Number.isFinite(n) || n < 1) return null;
  const r = strict ? Math.ceil(n - 1) : Math.floor(n);
  return Number.isSafeInteger(r) && r >= 1 ? r : null;
}
/** Time in words a person would use. Exact seconds would promise more than an estimate can hold. */
export function timeLeft(seconds: number): string {
  if (seconds < 10) return 'a few seconds left';
  if (seconds < 55) return `about ${Math.round(seconds / 10) * 10} seconds left`;
  const m = Math.max(1, Math.round(seconds / 60));
  if (m < 60) return `about ${plural(m, 'minute')} left`;
  return `about ${plural(Math.round(m / 60), 'hour')} left`;
}
export const stem = (n: string) => n.replace(/(.)\.[^.]{1,8}$/, '$1');
export const plural = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString()} ${n === 1 ? one : many}`;
export const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** What a saved picture lost, in sentences, from numbers measured in both files. */
export function differs(d: PictureDifference): string[] {
  if (d.identical) return ['Every pixel is identical'];
  const out: string[] = [],
    part = d.changed * 100,
    share = part > 0 && part < 0.1 ? 'Less than 0.1%' : part < 100 && part > 99.9 ? 'More than 99.9%' : `${digits(part, 1)}%`;
  out.push(
    d.changed
      ? `${share} of the pixels differ, by ${digits(d.mean, 2)} of 255 on average and ${digits(d.most, 0)} at most`
      : 'No pixel differs by a visible step',
  );
  if (d.edgeMean !== null && d.edgeMost !== null)
    out.push(
      d.edgeMost
        ? `Transparency of soft edges differs by ${digits(d.edgeMean, 1)} of 255 on average and ${digits(d.edgeMost, 0)} at most`
        : 'Transparency is identical',
    );
  const [a, b] = d.frames;
  if (a !== b) out.push(`${plural(a, 'frame')} became ${b}`);
  else if (a > 1) out.push(`${a} frames, ${d.timing ? `times off by up to ${d.timing} ms` : 'times unchanged'}`);
  return out;
}

/** What went wrong and what to do next, for every error the application can report. */
export function explain(e: FfError): { title: string; next: string; stays?: boolean } {
  switch (e.code) {
    case 'unsupportedFormat':
      if (e.what === 'camera raw')
        return {
          title: 'Camera raw files can’t be opened',
          next: 'Export the photo as TIFF, JPG or PNG from the camera’s software first.',
        };
      if (e.what?.includes('save the file as'))
        return {
          title: 'This older or rarer format can’t be read',
          next: `Open it in the program it was made with and save it as ${e.what.match(/\.\w+(?= first)/)?.[0] ?? 'a newer format'}, then try again.`,
        };
      return { title: 'This file type isn’t supported', next: 'Choose a PDF, image, Office, text or HTML file.' };
    case 'unsupportedFont':
      return e.detail.includes('not included')
        ? {
            title: `${e.font || 'A font'} is missing from this file`,
            next: e.detail.includes('no matching')
              ? 'No similar font is available. Export the document again with its fonts included.'
              : 'Allow similar fonts, or export the document again with its fonts included.',
          }
        : {
            title: `${e.font || 'The font'} can’t show this text`,
            next: 'Allow a similar font, or use characters already in the document.',
          };
    case 'unsupportedEdit':
      return { title: 'This part can’t be edited safely', next: `${capital(e.detail)}. Cover it or add new content instead.` };
    case 'passwordRequired':
      return { title: 'This file is protected', next: 'Enter its password to continue.' };
    case 'wrongPassword':
      return { title: 'That password didn’t work', next: 'Check it and try again. Passwords are case-sensitive.' };
    case 'permissionDenied':
      return {
        title: 'This file is marked as restricted',
        next: 'Unlock it or save your changes as a new copy. If it requires a password to open, enter that password first.',
      };
    case 'sizeUnreachable':
      return {
        title: `The smallest acceptable result is ${bytes(e.smallestBytes)}`,
        next: e.dpi
          ? `That is with pictures at ${e.dpi} DPI and quality ${e.quality}. Raise the size limit, choose a lower quality, or split the document.`
          : e.height
            ? `That is ${e.width} × ${e.height} pixels${e.quality ? ` at quality ${e.quality}` : ''}. Raise the size limit, lower the minimum quality, or allow smaller dimensions.`
            : e.width
              ? `Page ${e.width} alone is that large. Raise the size limit, or compress the document first.`
              : 'That is without lowering the quality of pictures. Raise the size limit, choose a smaller profile, or split the document.',
      };
    case 'diskFull':
      return { title: 'The disk is full', next: 'Free some space or choose another folder, then try again.' };
    case 'lowSpace':
      return {
        title: e.scratch ? 'There is too little space for temporary files' : 'There is too little space in this folder',
        next: `It needs about ${digits(e.neededMib, 0)} MB and ${digits(e.freeMib, 0)} MB is free. Free some space${
          e.scratch ? ', or choose another folder for temporary files under Settings, Privacy' : ' or choose another folder'
        }.`,
      };
    case 'inputChanged':
      return {
        title: 'The file changed on disk',
        next: 'Open the file again to use its new version, or save your changes as a working copy under another name.',
      };
    case 'destinationExists':
      return { title: 'A file with this name already exists', next: 'Keep both, or choose another name.' };
    case 'packMissing':
      if (e.pack === 'heif')
        return {
          title: 'This computer can’t open HEIC photos',
          next: 'Its system has no HEIC codec. Add the one from your system’s maker, or save the photo as JPG on the phone.',
        };
      if (e.pack === 'media')
        return {
          title: 'The video and sound engine is missing',
          next: 'It is part of this application, so some of its files were lost. Run its installer again.',
        };
      return {
        title: `${packName(e.pack)} isn’t installed`,
        next: `See Settings, then ${/^ocr-/.test(e.pack) ? 'Text recognition' : 'Extras'}, for how to add it.`,
      };
    case 'verificationFailed':
      return { title: 'The result didn’t pass its check', next: `Nothing was saved: ${e.detail}.` };
    case 'cancelled':
      return { title: 'Cancelled', next: 'Nothing was saved. You can run it again.' };
    case 'memoryBudget':
      return {
        title: 'This file is too large to process safely',
        next: `It needs about ${digits(e.neededMib, 0)} MB of memory${e.budgetMib ? `, and one task may use ${digits(e.budgetMib, 0)} MB` : ''}. Try fewer pages, a lower resolution or smaller dimensions, or split the file first.`,
      };
    case 'damaged':
      // Repairing was what found nothing, so it must not be suggested again.
      return e.detail.startsWith('nothing could be recovered')
        ? { title: 'Nothing could be recovered from this file', next: 'No complete page is left in it. Get another copy.' }
        : { title: 'This file is damaged or incomplete', next: 'For a PDF, try Repair PDF. Otherwise, get another copy.' };
    case 'signedDocument':
      return { title: 'This document is signed', next: 'Save your changes as a new copy. The signed original stays as it is.' };
    case 'invalidRequest':
      if (e.detail.startsWith('a compared file has changed'))
        return { title: capital(e.detail), next: 'Compare the two files again, or remove this entry on Home.' };
      return renaming(e.detail) ?? { title: capital(e.detail), next: 'Check what you chose and try again.' };
    case 'workerCrashed':
      return { title: 'Processing stopped unexpectedly', next: 'Your original is unchanged. Try again.' };
    case 'io':
      if (/too large/i.test(e.detail))
        return {
          title: 'The drive can’t hold a file this large',
          next: 'Many memory cards and sticks stop at 4 GB for one file. Use a drive with another format, or split the file.',
        };
      return {
        title: 'The file couldn’t be read or written',
        next: `Check that the folder is available and you have permission (${e.detail}).`,
      };
  }
}
/** A rename that stopped or was put back names files, so it says what to do with those and stays on screen. */
function renaming(detail: string): { title: string; next: string; stays: boolean } | undefined {
  const [, why, kept] = /^the rename stopped \((.*?)\)\. (.+)$/s.exec(detail) ?? [];
  if (kept)
    return {
      title: 'The rename stopped',
      next: `${kept}. Check these files in their folder, then preview again. (${why})`,
      stays: true,
    };
  const [, state, left] =
    /^an interrupted rename in this folder (has been undone|needs attention)[^.]*(?:\. Check [^.]*)?(?:\. (.+))?$/s.exec(
      detail,
    ) ?? [];
  if (!state) return undefined;
  const files = left ? `${left}. ` : '';
  return state === 'has been undone'
    ? {
        title: 'An interrupted rename was undone',
        next: `${files}Check the names in this folder, then choose the files again.`,
        stays: true,
      }
    : {
        title: 'An interrupted rename needs attention',
        next: `${files}Check the names in this folder, then rename again.`,
        stays: true,
      };
}
/** `ocr` is the engine; `ocr-ben` and `ocr-ben (fast)` name a language and the kind of file. */
function recognition(p: string): string {
  const [, id, kind] = /^ocr-([^ ]+)(?: \((\w+)\))?$/.exec(p) ?? [];
  return id ? `Text recognition for ${languageName(id)}${kind ? ` (${kind})` : ''}` : 'The text recognition engine';
}
export const packName = (p: string) =>
  p.startsWith('translate-')
    ? `The translation model ${p.slice(10).replace('-', ' to ')}`
    : p.startsWith('restore')
      ? 'The picture model'
      : otherPack(p);
const otherPack = (p: string) =>
  p === 'office'
    ? 'The Office converter'
    : p.startsWith('ocr')
      ? recognition(p)
      : p === 'heif'
        ? 'HEIC support'
        : p === 'background'
          ? 'The background model'
          : p === 'pdfium'
            ? 'The PDF engine'
            : `The ${p} component`;

const notes: Record<string, string> = {
  'alpha-flattened': 'Transparent areas were filled with the background colour',
  'depth-reduced': 'Fine colour steps were reduced to 8 bits',
  'depth-ten': 'Fine colour steps were reduced to 10 bits',
  'colours-converted': 'Colours outside the ordinary range of screens were moved into it, because this format can’t store them',
  'hdr-tone-mapped': 'HDR brightness was brought down to an ordinary screen, because this format can’t store it',
  'colours-unknown': 'What the colours of this photo stand for couldn’t be read, so they can look different',
  'gain-map-dropped': 'The extra brightness this photo has for HDR screens isn’t kept',
  'still-only': 'The file also holds moving pictures. Only its still picture was used',
  'palette-reduced': 'GIF holds 256 colours in a picture, so fine shades were lost',
  'edges-hardened': 'GIF has no half-transparent pixels, so soft edges became hard',
  'timing-rounded': 'GIF counts time in hundredths of a second, so frame times were rounded',
  'density-dropped': 'The print resolution isn’t stored in this format',
  'icon-size': 'An icon holds at most 256 pixels on a side',
  'cmyk-converted': 'Print colours were converted for screens',
  'first-frame-only': 'Only the first frame was kept',
  'first-page-only': 'Only the first page was used',
  'primary-image-only': 'Only the main picture was used',
  'metadata-dropped': 'Camera details aren’t stored in this format',
  'dimensions-reduced': 'Dimensions were reduced to meet the size limit',
  'signature-removed': 'This copy is no longer signed',
  'picture-remains': 'The old picture is no longer shown but is still stored in the file',
  'field-font-changed': 'Field text was drawn in a standard font',
  'field-glyphs-missing': 'Some letters have no shape in the field’s font, so a fallback shape was drawn',
  'formula-cycle': 'A field calculation refers to itself, so it was not calculated',
  'formula-missing': 'A calculation names a field that is not in this form',
  'formula-conflict': 'A choice field has a starting value that is not one of its choices',
  'page-not-found': 'No sheet of paper was recognised, so the picture wasn’t straightened',
  'protection-removed': 'This copy opens without a password',
  'labels-removed': 'Custom page labels were removed',
  'fields-renamed': 'Form fields with the same name were renamed',
  'fields-not-duplicated': 'Form fields stay on the original page only',
  'xfa-removed': 'Dynamic form data was removed',
  'already-small': 'No smaller version was found, so the original was kept',
  'small-print': 'Check that small text in pictures is still readable',
  'crop-is-reversible': 'Cropped content is hidden, not deleted',
  'text-became-pixels': 'The redacted copy is made of page pictures. Run text recognition to search it',
  'no-permissions-password': 'The limits can be removed from a copy',
  'pages-without-text': 'Some pages have no text',
  'comments-without-appearance':
    'Some comments have no drawing of their own, so they weren’t made part of the page. Compare with the original',
  'script-to-check':
    'Arabic, Hebrew, Indic or South-East Asian text may have letters missing, doubled or out of order, because a PDF doesn’t keep them reliably. Compare it with the original',
  'layout-approximated': 'Text stays editable, but fonts and spacing may differ',
  'no-tables': 'No tables were found, so each line became a row',
  'look-kept': 'Every line stands on its own, so text doesn’t move to the next line as you type',
  'slide-sizes': 'Pages of other sizes were fitted onto the same slide',
  'md-encoding-guessed': 'The file isn’t in UTF-8. It was read as Western text, so compare letters with accents',
  'macros-ignored': 'Macros were not run',
  'active-content-removed': 'Scripts and linked files were not loaded',
  'uneven-inputs': 'The files have different page counts',
  'blank-pages-kept': 'Empty pages were not trimmed',
  'skipped-existing': 'A file with this name already exists, so this one was skipped',
  'archive-validated': 'An independent check confirmed PDF/A-2b',
  'archive-checked': 'Checked against the main rules of PDF/A-2b',
  'past-edge': 'Part of it is now past the edge of the page',
  'layers-merged': 'The finished picture stored in the file was used, not its layers',
  'machine-translation': 'Made by a small local model. Have somebody who reads both languages check it',
  'translated-twice': 'Translated by way of English, which loses more than a direct model',
  'detail-invented': 'Fine detail was made up by a local model. Not for evidence or identity photos',
  'check-edges': 'Look closely at hair, glass and fine edges',
  'no-scanned-pages': 'Every page already contains text',
  'av1-instead':
    'This computer couldn’t write H.264, so the video was saved as AV1. Newer players and browsers show it; for older ones, choose AVI',
  'card-not-used': 'The graphics card couldn’t write this video, so the processor did',
  'tracks-left-out': 'Some tracks were left out because this format can’t hold them',
  'cut-at-key-frames': 'Each part begins at the nearest place that allows copying. Choose another quality for exact times',
  'first-audio-track': 'Only the first sound track was used',
};
const phases: Record<string, string> = {
  reading: 'Reading',
  verifying: 'Checking the result',
  merging: 'Merging',
  splitting: 'Splitting',
  rendering: 'Drawing pages',
  recognising: 'Recognising text',
  measuring: 'Measuring pages',
  'reading-text': 'Reading text',
  encode: 'Finding the best quality',
  probing: 'Reading',
  firstPass: 'Looking through the video',
  encoding: 'Converting',
  listening: 'Listening',
  captions: 'Drawing subtitles',
  pictures: 'Taking pictures',
  repairing: 'Saving what can be read',
  preview: 'Preparing a preview',
  stopping: 'Stopping',
};
/** What a job is doing now. Video and sound count in thousandths, which read better as per cent. */
export function doing(phase: string, done: number, total?: number | null, otherwise = 'Working'): string {
  const p = phases[phase] ?? otherwise;
  if (!total || total < 2) return p;
  return total === 1000 ? `${p}, ${Math.min(100, Math.round(done / 10))}%` : `${p}, ${Math.min(done + 1, total)} of ${total}`;
}
/** How fast a file goes and how long its present step still takes, when that is known. */
export function pace(x: Pick<JobItem, 'pace' | 'total'>): string {
  const p = x.pace;
  if (!p?.rate) return '';
  const speed = x.total === 1000 ? '' : p.rate >= 1 ? `${digits(p.rate, 1)} a second` : `${digits(p.rate * 60, 1)} a minute`;
  return [speed, p.left === null ? '' : `${timeLeft(p.left)} in this step`].filter(Boolean).join(' · ');
}
/** Notes that name what they are about. */
const detailed: Record<string, string> = {
  'field-overflow': 'Some text doesn’t fit its field',
  'field-text-smaller': 'Text was made smaller to fit its field',
  'not-a-number': 'Counted as zero because it isn’t a number',
  'rows-same-name': 'A number was added to repeated file names in rows',
  'rows-without-name': 'Named by number because the value is empty in rows',
  'rows-repeated': 'These rows repeat an earlier one',
  'rows-incomplete': 'A required answer is missing in rows',
  'md-not-found': 'A link, reference or note leads nowhere',
  'md-cells-left-out': 'A table row has more cells than its heading, so the rest was left out',
  'md-kept-as-source': 'Shown as it was written',
  'md-too-deep': 'Nested too deeply, so what is further in stands at the last level',
  'md-drawing-failed': 'A drawing has a mistake, so its source is shown',
  'md-drawings-as-source': 'Drawings in a language this version doesn’t draw, so their source is shown',
  'md-drawing-part': 'Something in a drawing was left out or isn’t complete',
  'md-drawing-small': 'A drawing is too large to be read well on this page',
  'md-formulas-as-source': 'Formulas shown as their source',
  'md-tables-fitted': 'Wide tables were fitted to the page',
  'md-overflow': 'Something reaches over the margin of a page',
  'md-style-ignored': 'Parts of the style file were not used',
  'md-no-title': 'There is no title for a cover, so the cover was left out',
  'md-links-dropped': 'Links to files on this computer lead nowhere in the result',
  'docx-table-narrow': 'A table has more columns than fit well. Turn its page or make letters smaller in the word processor',
  'docx-pages-differ': 'Lines and pages can end elsewhere, because the word processor lays the text out itself',
  'docx-look-simple': 'Style files and wrapped-line signs are left out. Drawings and formulas become pictures',
  'html-no-pages': 'A web page has no pages, so margins, headers, footers and page numbers are left out',
  'markdown-no-look': 'Only the source and its files leave, without page settings',
  'svg-drawings-only': 'Only drawings leave. Text, tables and formulas do not',
};
export function note(w: Warning): string {
  if (w.code === 'media-repaired') return `Saved without converting: ${w.detail}`;
  if (w.code === 'media-rebuilt') return `Damaged places were skipped and the rest was converted: ${w.detail}`;
  if (w.code === 'look-flattened') return `Shown as a picture that can’t be edited: ${w.detail}`;
  if (w.code === 'drawings-flattened') return `Drawings became pictures: ${w.detail}`;
  if (w.code === 'decoration-left-out') return `Some lines or decoration were left out on page ${w.detail}`;
  if (w.code === 'pictures-left-out') return `Pictures were left out on page ${w.detail}`;
  if (w.code === 'scan-is-picture')
    return `Scanned pages stay pictures: page ${w.detail}. Turn the background off to get their recognised text`;
  if (w.code === 'background-kept') return `Drawings became the background of slide ${w.detail}`;
  if (w.code === 'cells-to-check') return `${plural(Number(w.detail), 'cell')} should be compared with the page`;
  if (w.code === 'fonts-missing') return `Fonts that aren’t on this computer: ${w.detail}. Lines may break in other places`;
  if (w.code === 'formulas-empty')
    return `Cells left empty: ${w.detail}. The file holds their formulas without results, which aren’t worked out here. Open and save it in a spreadsheet program, then convert it again`;
  if (w.code === 'sheets-hidden') return `Hidden sheets were left out: ${w.detail}`;
  if (w.code === 'office-left-out') return `Not carried over or shown differently: ${w.detail}`;
  if (w.code === 'letters-missing') return `No font on this computer has these characters: ${w.detail}`;
  if (w.code === 'slides-hidden') return `${plural(Number(w.detail), 'hidden slide')} left out`;
  if (w.code === 'bundle-entry') return `Included in the ZIP: ${w.detail}`;
  if (w.code === 'files-not-chosen') return `It asks for files you didn’t choose: ${w.detail}`;
  if (w.code === 'pictures-unreadable')
    return `These files are no pictures that can be read, so their descriptions stand in their place: ${w.detail}`;
  if (w.code === 'replaced') return `${plural(Number(w.detail), 'match', 'matches')} replaced`;
  if (w.code === 'replace-skipped')
    return `${plural(Number(w.detail), 'match', 'matches')} left alone because the text can’t be changed safely`;
  if (w.code === 'replace-overlaps') return `${plural(Number(w.detail), 'match', 'matches')} now run into something beside them`;
  if (w.code === 'replace-left-out') return `${plural(Number(w.detail), 'match', 'matches')} left alone as you chose`;
  if (w.code === 'blank-pages-added') return `${plural(Number(w.detail), 'empty page')} added to fill the last sheet`;
  if (w.code === 'broken-links')
    return `${plural(Number(w.detail), 'link or bookmark', 'links or bookmarks')} removed, because the page it led to is gone`;
  if (w.code === 'upscaled') return `Enlarged to ${w.detail} of its size, so it can look soft`;
  if (w.code === 'already-that-size') return `Already ${w.detail}, so it wasn’t resized`;
  if (w.code === 'calculations-not-run') return `Not calculated, because it needs a script: ${w.detail}`;
  if (w.code === 'ticks-not-written')
    return `Ticked boxes and chosen buttons are drawings, so the text may not show them: ${w.detail}`;
  if (w.code === 'holes-filled') return `${plural(Number(w.detail), 'punch hole')} painted over`;
  if (w.code === 'direction-unknown') return 'It has too few clear letters to tell which way is up';
  if (w.code === 'crop-hides') return 'The hidden part of the picture stays in the file';
  if (w.code === 'pictures-skipped') return `Pictures not extracted: ${w.detail}`;
  if (w.code === 'comments-skipped') return `Comments not taken over: ${w.detail}`;
  if (w.code === 'comments-known')
    return `${plural(Number(w.detail), 'comment was', 'comments were')} already there and left alone`;
  if (w.code === 'structure-guessed') return `Structure made: ${w.detail}`;
  const about = detailed[w.code];
  if (about) return w.detail ? `${about}: ${w.detail}` : about;
  if (w.code === 'still-inside')
    return `Still inside: ${w.detail
      .split(', ')
      .map((p) => parts[p as CleanPart]?.name.toLowerCase() ?? p)
      .join(', ')}`;
  if (w.code === 'columns-unused') return `Columns without a matching field: ${w.detail}`;
  if (w.code === 'font-similar') return `A similar font was used in place of ${w.detail}`;
  if (w.code === 'archive-removed') return `Removed for archiving: ${w.detail}`;
  if (w.code === 'numbers-differ') return `Numbers differ in ${w.detail}`;
  if (w.code === 'references-differ') return `A reference or address differs in ${w.detail}`;
  if (w.code === 'translation-short') return `Something may be missing in ${w.detail}`;
  if (w.code === 'translation-unsure') return `Uncertain wording in ${w.detail}`;
  if (w.code === 'not-translated') return `Not translated completely: ${w.detail}`;
  if (w.code === 'kept-original') return `Left as it was: ${w.detail}`;
  if (w.code === 'words-absent') return `Not in this document: ${w.detail}`;
  if (w.code === 'recognised' || w.code === 'ocr-omitted') return capital(w.detail);
  return notes[w.code] ?? capital(w.detail);
}
