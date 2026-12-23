/** Finding and replacing. Patterns run apart from the page, so that a bad one can be stopped. */
export interface Ask {
  text: string;
  find: string;
  pattern: boolean;
  matchCase: boolean;
  word: boolean;
  replace: string;
  /** Only inside of these places. */
  from: number;
  to: number;
}
export interface Hit {
  start: number;
  end: number;
  /** What a replacement would write. */
  now: string;
}
export type Found = { hits: Hit[]; more: boolean } | { wrong: string };
export const MOST = 20_000;

export function expression(a: Pick<Ask, 'find' | 'pattern' | 'matchCase' | 'word'>): RegExp {
  let s = a.pattern ? a.find : a.find.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  if (a.word) s = `(?<![\\p{L}\\p{N}_])(?:${s})(?![\\p{L}\\p{N}_])`;
  return new RegExp(s, `gmu${a.matchCase ? '' : 'i'}`);
}
/** `$1`, `$<name>`, `$&` and `$$`, and `\n` and `\t` for signs that can't be typed into one line. */
export function filled(to: string, m: RegExpExecArray): string {
  return to.replace(
    /\\([nt\\])|\$(?:(\d{1,2})|<([^>]+)>|(&|\$))/g,
    (all, sign?: string, n?: string, name?: string, own?: string) => {
      if (sign) return { n: '\n', t: '\t' }[sign] ?? '\\';
      if (own) return own === '$' ? '$' : m[0];
      if (n) return Number(n) < m.length ? (m[Number(n)] ?? '') : all;
      return m.groups?.[name!] ?? '';
    },
  );
}
export function search(a: Ask): Found {
  if (!a.find) return { hits: [], more: false };
  let e: RegExp;
  try {
    e = expression(a);
  } catch (x) {
    return { wrong: String((x as Error).message).replace(/^Invalid regular expression:\s*/, '') };
  }
  const hits: Hit[] = [];
  e.lastIndex = a.from;
  for (let m = e.exec(a.text); m && m.index <= a.to; m = e.exec(a.text)) {
    const end = m.index + m[0].length;
    if (end <= a.to) hits.push({ start: m.index, end, now: a.pattern ? filled(a.replace, m) : a.replace });
    if (hits.length >= MOST) return { hits, more: true };
    if (!m[0]) e.lastIndex += 1;
  }
  return { hits, more: false };
}

let worker: Worker | null = null,
  turn = 0;
/** Looks through a text, but not for longer than this many milliseconds. */
export function look(a: Ask, limit = 2000): Promise<Found> {
  // Plain words can't take long, and nothing has to start for them.
  if (!a.pattern && a.text.length < 2_000_000) return Promise.resolve(search(a));
  worker?.terminate();
  const own = (worker = new Worker(new URL('./find.worker.ts', import.meta.url), { type: 'module' })),
    mine = ++turn;
  return new Promise((done) => {
    const end = (f: Found) => {
      clearTimeout(clock);
      own.terminate();
      if (worker === own) worker = null;
      done(mine === turn ? f : { hits: [], more: false });
    };
    const clock = setTimeout(() => end({ wrong: 'This pattern takes too long. Try a simpler one.' }), limit);
    own.onmessage = (e: MessageEvent<Found>) => end(e.data);
    own.onerror = () => end({ wrong: 'The search could not be started.' });
    own.postMessage(a);
  });
}
