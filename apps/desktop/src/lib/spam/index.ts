/** Spam analysis for the page. The rules run apart from it, so that a slow email can be given up. */
import type { SpamHit, SpamReport } from './engine';

export type { SpamHit, SpamReport } from './engine';

/** At this score SpamAssassin calls an email spam, unless somebody set it up in another way. */
export const SPAM_LIMIT = 5;
/** Points smaller than this only say that a rule was tried. */
const COUNTS = 0.05;
const TIME_LIMIT = 15_000;

export type SpamLevel = 'low' | 'near' | 'spam';
export const spamLevel = (score: number): SpamLevel => (score >= SPAM_LIMIT ? 'spam' : score >= SPAM_LIMIT / 2 ? 'near' : 'low');
export const counts = (hit: SpamHit): boolean => Math.abs(hit.score) >= COUNTS;
/** Points with one decimal, as SpamAssassin writes them. */
export function points(score: number): string {
  const text = Math.abs(score).toFixed(1);
  return score < 0 && text !== '0.0' ? `−${text}` : text;
}

/** Exported for the test that looks for rules that are gone. */
export const ADVICE: [RegExp, string][] = [
  [/^MIME_HTML_ONLY$/, 'Send a plain text version together with the HTML.'],
  [/^MPART_ALT_DIFF/, 'Let the plain text version say the same as the HTML.'],
  [/^HTML_IMAGE_(?:ONLY|RATIO)_|^HTML_SHORT_LINK_IMG_/, 'Add more text. Pictures make up most of this email.'],
  [/^HTML_FONT_LOW_CONTRAST$/, 'Give text a colour that stands out from its background.'],
  [/^HTML_MIME_NO_HTML_TAG$/, 'Put the content inside an <html> tag.'],
  [/^MISSING_DATE$|^INVALID_DATE$/, 'Add a correct Date header.'],
  [/^DATE_IN_(?:PAST|FUTURE)_/, 'Check the clock of the computer that writes the email.'],
  [/^MISSING_MID$|^INVALID_MSGID$/, 'Add a Message-ID header with a name and a domain.'],
  [/^MISSING_SUBJECT$/, 'Add a subject.'],
  [/^MISSING_FROM$|^FROM_NO_USER$/, 'Add a From header with a complete address.'],
  [/^MISSING_HEADERS$|^TO_MALFORMED$/, 'Add a To header with a complete address.'],
  [/^SUBJ_ALL_CAPS$|^UPPERCASE_/, 'Write in normal letters instead of capitals.'],
  [/^NORMAL_HTTP_TO_IP$/, 'Use a domain name in links instead of a number.'],
  [/^HTTPS_HTTP_MISMATCH$/, 'Let the text of a link show the address that it opens.'],
  [/^SUBJECT_NEEDS_ENCODING$/, 'Encode letters with accents in the subject.'],
  [/^MIME_QP_LONG_LINE$/, 'Break lines at 76 characters in quoted-printable text.'],
  [/^GTUBE$/, 'This is the standard test text for spam filters. Remove it.'],
];
/** What to change so that a rule stops matching, for the ones people meet most. */
export const advice = (name: string): string => ADVICE.find(([re]) => re.test(name))?.[1] ?? '';

let worker: Worker | null = null;
let last = 0;
const waiting = new Map<number, (report: SpamReport | null) => void>();

function stop() {
  worker?.terminate();
  worker = null;
  for (const done of waiting.values()) done(null);
  waiting.clear();
}

/** The report for an email, or null when it can't be made here. */
export function analyseSpam(source: string, sender: string): Promise<SpamReport | null> {
  return new Promise((resolve) => {
    try {
      if (!worker) {
        worker = new Worker(new URL('./spam.worker.ts', import.meta.url), { type: 'module' });
        worker.onmessage = (e: MessageEvent<{ id: number; report: SpamReport | null }>) =>
          waiting.get(e.data.id)?.(e.data.report);
        worker.onerror = stop;
      }
    } catch {
      resolve(null);
      return;
    }
    const id = ++last;
    const clock = setTimeout(stop, TIME_LIMIT);
    waiting.set(id, (report) => {
      clearTimeout(clock);
      waiting.delete(id);
      resolve(report);
    });
    worker.postMessage({ id, source, sender });
  });
}
