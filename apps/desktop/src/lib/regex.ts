/** The regular expression tester. Patterns run apart from the page, so that a slow one can be stopped. */

export const REGEX_TEXT_LIMIT = 1_000_000;
/** All that is listed together, so that many long matches can't fill the memory. */
const LISTED_LIMIT = 1_000_000;

export interface RegexMatchItem {
  match: string;
  index: number;
  groups: string[];
}

export interface RegexResult {
  ok: boolean;
  matches: RegexMatchItem[];
  replacement?: string;
  /** There are more matches than are listed. */
  truncated: boolean;
  /** Only the start of the text was searched. */
  cut: boolean;
  error: string | null;
}

const failed = (error: string): RegexResult => ({ ok: false, matches: [], truncated: false, cut: false, error });

/** Bounded regex evaluation that caps pattern length, input length, and match count. */
export function testRegexBounded(pattern: string, text: string, flags = 'g', maxMatches = 200, replacement = ''): RegexResult {
  if (!pattern) return { ok: true, matches: [], truncated: false, cut: false, error: null };
  if (pattern.length > 512) return failed('Pattern exceeds 512 characters.');
  const boundedText = text.slice(0, REGEX_TEXT_LIMIT);
  const effFlags = flags.includes('g') ? flags : `${flags}g`;
  try {
    const re = new RegExp(pattern, effFlags);
    const matches: RegexMatchItem[] = [];
    let truncated = false;
    let listed = 0;
    let m: RegExpExecArray | null;
    while ((m = re.exec(boundedText)) !== null) {
      const groups = m.slice(1).map((g) => g ?? '');
      listed += groups.reduce((n, g) => n + g.length, m[0].length);
      if (listed > LISTED_LIMIT || matches.length >= maxMatches) {
        truncated = true;
        break;
      }
      matches.push({ match: m[0], index: m.index, groups });
      // A Unicode expression starting inside a surrogate pair can rematch the previous position.
      if (m[0].length === 0) {
        const unicode = effFlags.includes('u') || effFlags.includes('v');
        re.lastIndex += unicode && (boundedText.codePointAt(re.lastIndex) ?? 0) > 0xffff ? 2 : 1;
      }
    }
    const result: RegexResult = { ok: true, matches, truncated, cut: text.length > boundedText.length, error: null };
    if (replacement && !truncated && !result.cut) {
      // Limit both literal expansion and replacement tokens that can repeat the entire input.
      if (replacement.length > 4096 || /\$[\x60']/.test(replacement))
        return failed('Use a shorter replacement with numbered groups or $&.');
      const tokens = replacement.match(/\$(?:&|\d{1,2}|<[^>]*>)/g)?.length ?? 0;
      if (tokens * listed + matches.length * replacement.length + text.length > 4_000_000)
        return failed('The replacement is too large. Try a smaller selection.');
      re.lastIndex = 0;
      result.replacement = boundedText.replace(re, replacement);
    }
    return result;
  } catch (e) {
    return failed(e instanceof Error ? e.message : 'Invalid regular expression.');
  }
}

/**
 * Runs a pattern in a worker and gives up after `limit` milliseconds. `stop` ends it early,
 * and then the answer never comes.
 */
export function lookRegex(
  pattern: string,
  text: string,
  flags: string,
  limit = 2000,
  replacement = '',
): { answer: Promise<RegexResult>; stop: () => void } {
  let stop = () => {};
  const answer = new Promise<RegexResult>((done) => {
    let worker: Worker;
    try {
      worker = new Worker(new URL('./regex.worker.ts', import.meta.url), { type: 'module' });
    } catch {
      done(failed('Patterns can’t be run here.'));
      return;
    }
    const clock = setTimeout(() => end(failed('This pattern takes too long. Try a simpler one.')), limit);
    stop = () => {
      clearTimeout(clock);
      worker.terminate();
    };
    const end = (result: RegexResult) => {
      stop();
      done(result);
    };
    worker.onmessage = (e: MessageEvent<RegexResult>) => end(e.data);
    worker.onerror = () => end(failed('The pattern could not be run.'));
    worker.postMessage({ pattern, text: text.slice(0, REGEX_TEXT_LIMIT + 1), flags, replacement });
  });
  return { answer, stop: () => stop() };
}
