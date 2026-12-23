/** Colours for the source, one line after the other. Only what goes on to the next line is remembered. */
export type Hue = '' | 'mark' | 'head' | 'code' | 'link' | 'quiet' | 'meta' | 'maths' | 'strong' | 'soft' | 'html' | 'indent';
export type Bit = [Hue, number];
/** What a line begins in: nothing, a fence with its sign and length, front matter, a formula or a comment. */
export type Mood = '' | `f${string}` | 'y' | 't' | 'm' | 'c';

const fence = /^((?:\s*>)*\s*(?:(?:[-+*]|\d{1,9}[.)])\s+)*)(`{3,}|~{3,})(.*)$/;
const inline =
  /(\\[!-/:-@[-`{-~])|(`+)(?:(?!\2)[\s\S])*?\2(?!`)|(!?\[(?:[^\]\\]|\\.)*\])(\((?:[^()\\]|\\.|\([^()]*\))*\)|\[[^\]]*\])|(<(?:https?|mailto):[^>\s]*>|https?:\/\/[^\s<>)]+)|(\[\^[^\]\s]+\]|\[\[[^\]]+\]\]|\[-?@[^\]]+\]|@(?:fig|tbl?|eq|sec|lst):[\w-]+)|(<!--.*?-->)|(<\/?[a-zA-Z][^>]*>)|(\$\$?)(?=\S)(?:[^$\\]|\\.)+?\9|(\*\*|__)(?=\S)[^*_]+?\10|(~~|==)(?=\S).+?\11|(\*|_)(?=\S)[^*_]+?\12/g;

function words(s: string, base: Hue, out: Bit[]): void {
  let at = 0;
  const put = (h: Hue, n: number) => {
    if (n > 0) out.push([h, n]);
  };
  // A line of this length is not text anybody reads; colours would only slow it down.
  if (s.length > 2000) return put(base, s.length);
  for (const m of s.matchAll(inline)) {
    put(base, m.index - at);
    const n = m[0].length;
    if (m[1]) put('quiet', n);
    else if (m[2]) put('code', n);
    else if (m[3]) {
      put('link', m[3].length);
      put('quiet', n - m[3].length);
    } else if (m[5] || m[6]) put('link', n);
    else if (m[7]) put('quiet', n);
    else if (m[8]) put('html', n);
    else if (m[9]) put('maths', n);
    else if (m[10]) put('strong', n);
    else put('soft', n);
    at = m.index + n;
  }
  put(base, s.length - at);
}

/** Colours of a line and the mood it leaves. `first` is true for the first line of the document. */
export function paint(line: string, mood: Mood, first = false): { bits: Bit[]; next: Mood } {
  const all = (h: Hue): Bit[] => (line ? [[h, line.length]] : []);
  if (first && /^(---|\+\+\+)\s*$/.test(line)) return { bits: all('meta'), next: line[0] === '-' ? 'y' : 't' };
  if (mood === 'y' || mood === 't') {
    const end = mood === 'y' ? /^(---|\.\.\.)\s*$/ : /^\+\+\+\s*$/;
    if (end.test(line)) return { bits: all('meta'), next: '' };
    const key = /^\s*[\w-]+\s*[:=]/.exec(line);
    if (!key) return { bits: all('meta'), next: mood };
    return {
      bits: [
        ['strong', key[0].length],
        ['meta', line.length - key[0].length],
      ],
      next: mood,
    };
  }
  if (mood[0] === 'f') {
    const m = /^(?:\s*>)*\s*(`{3,}|~{3,})\s*$/.exec(line);
    const over = !!m && m[1]![0] === mood[1] && m[1]!.length >= mood.length - 1;
    return { bits: all(over ? 'mark' : 'code'), next: over ? '' : mood };
  }
  if (mood === 'm') return { bits: all('maths'), next: /\$\$\s*$/.test(line) ? '' : 'm' };
  if (mood === 'c') return { bits: all('quiet'), next: line.includes('-->') ? '' : 'c' };
  const f = fence.exec(line);
  if (f && !(f[2]![0] === '`' && f[3]!.includes('`')))
    return {
      bits: [
        ['mark', f[1]!.length + f[2]!.length],
        ['meta', f[3]!.length],
      ],
      next: `f${f[2]!}`,
    };
  if (/^\s*\$\$/.test(line)) return { bits: all('maths'), next: /^\s*\$\$.*\$\$\s*$/.test(line) ? '' : 'm' };
  if (/^\s*<!--/.test(line) && !line.includes('-->')) return { bits: all('quiet'), next: 'c' };
  if (/^ {0,3}(\*[ \t]*){3,}$|^ {0,3}(-[ \t]*){3,}$|^ {0,3}(_[ \t]*){3,}$|^ {0,3}=+\s*$/.test(line))
    return { bits: all('mark'), next: '' };
  const bits: Bit[] = [];
  let rest = line;
  const lead = /^[ \t]+/.exec(line);
  if (lead) {
    bits.push(['indent', lead[0].length]);
    rest = rest.slice(lead[0].length);
  }
  const m = /^((?:>\s?)+|(?:[-+*]|\d{1,9}[.)])\s+(?:\[[ xX]\]\s)?)+/.exec(rest);
  if (m) {
    bits.push(['mark', m[0].length]);
    rest = rest.slice(m[0].length);
  }
  const h = /^#{1,6}(?=\s|$)/.exec(rest);
  if (h) {
    bits.push(['mark', h[0].length]);
    words(rest.slice(h[0].length), 'head', bits);
  } else if (/^\|?[\s:|-]*-[\s:|-]*\|[\s:|-]*$/.test(rest)) bits.push(['mark', rest.length]);
  else if (/^\[\^?[^\]]+\]:/.test(rest)) {
    const n = rest.indexOf(']:') + 2;
    bits.push(['link', n]);
    words(rest.slice(n), '', bits);
  } else words(rest, '', bits);
  return { bits: bits.filter((b) => b[1] > 0), next: '' };
}

/** Moods of all lines, renewed from a changed line only as far as they differ. */
export class Moods {
  private at: Mood[] = [''];
  /** Known up to this line. */
  private sure = 0;
  constructor(private lines: () => string[]) {}
  reset(): void {
    this.at = [''];
    this.sure = 0;
  }
  /** Lines from here on changed: `gone` of them became `came`. */
  change(from: number, gone: number, came: number): void {
    if (from + gone < this.sure && came < 5000) {
      const last = from + gone,
        after = this.at[last]!;
      this.at.splice(from + 1, gone, ...Array.from<Mood>({ length: came }).fill(''));
      let mood = this.at[from]!;
      const text = this.lines();
      for (let i = from; i < from + came; i++) {
        mood = paint(text[i] ?? '', mood, i === 0).next;
        this.at[i + 1] = mood;
      }
      this.sure += came - gone;
      if (mood === after) return;
      this.sure = from + came;
    } else this.sure = Math.min(this.sure, from);
  }
  of(line: number): Mood {
    const text = this.lines();
    for (let i = this.sure; i < line; i++) this.at[i + 1] = mood(text[i] ?? '', this.at[i]!, i === 0);
    this.sure = Math.max(this.sure, line);
    return this.at[line] ?? '';
  }
}
/** Only what a line leaves for the next, without looking at its words. */
function mood(line: string, m: Mood, first: boolean): Mood {
  if (m || first || /[`~$<]/.test(line)) return paint(line, m, first).next;
  return '';
}
