import type { MdBlock } from '@/bindings/MdBlock';
import type { MdInline } from '@/bindings/MdInline';
import { mistakes, placeOf, renamed } from '@/lib/markdown/drawings';
import { describe, expect, it } from 'vitest';
import type { MdChange } from '@/bindings/MdChange';
import { search } from '@/lib/markdown/find';
import * as links from '@/lib/markdown/links';
import * as lists from '@/lib/markdown/lists';
import { Moods, paint } from '@/lib/markdown/paint';
import { spilled } from '@/lib/markdown/pages';
import * as paste from '@/lib/markdown/paste';
import { build, copied, places } from '@/lib/markdown/preview';
import * as repair from '@/lib/markdown/repair';
import * as sections from '@/lib/markdown/sections';
import * as table from '@/lib/markdown/table';
import { Lines, moved, typed } from '@/lib/markdown/text';
import * as typing from '@/lib/markdown/typing';

/** `|` in a text stands for the caret, two of them for a selection. */
function at(s: string, sign = '¦'): [Lines, number, number] {
  const a = s.indexOf(sign),
    rest = s.replace(sign, ''),
    b = rest.indexOf(sign);
  return [new Lines(rest.replace(sign, '')), a, b < 0 ? a : b];
}
function after(l: Lines, c: MdChange | null | string): string {
  if (!c || typeof c === 'string') return String(c);
  l.apply(c.edits);
  const t = l.all(),
    { start, end } = c.selection;
  return start === end ? `${t.slice(0, start)}¦${t.slice(start)}` : `${t.slice(0, start)}¦${t.slice(start, end)}¦${t.slice(end)}`;
}
const run = (f: (l: Lines, a: number, b: number) => MdChange | { start: number; end: number } | null | string, s: string) => {
  const [l, a, b] = at(s),
    c = f(l, a, b);
  return after(l, c && typeof c === 'object' && !('edits' in c) ? { edits: [], selection: c } : c);
};
let seed = 7;
const roll = (n: number) => {
  seed = (seed * 48271) % 2147483647;
  return seed % n;
};

describe('the text of a document', () => {
  it('stays the same as a plain string through random edits, with every kind of line end', () => {
    for (let round = 0; round < 150; round++) {
      let plain = 'one\r\ntwo\rthree\n\nfour';
      const l = new Lines(plain);
      for (let k = 0; k < 40; k++) {
        const edits = [];
        let from = roll(plain.length + 1);
        for (let i = 0; i <= roll(2); i++) {
          const start = Math.min(plain.length, from),
            end = Math.min(plain.length, start + roll(6));
          edits.push({ range: { start, end }, text: ['', 'x', '\n', '\r', '\r\n', 'a\nb'][roll(6)]! });
          from = end + roll(5);
        }
        const was = plain;
        for (const e of [...edits].reverse()) plain = plain.slice(0, e.range.start) + e.text + plain.slice(e.range.end);
        const { back } = l.apply(edits);
        expect(l.all()).toBe(plain);
        expect([l.text, l.ends]).toEqual([new Lines(plain).text, new Lines(plain).ends]);
        const p = roll(plain.length + 1);
        const [line, col] = l.place(p);
        expect(l.start(line) + col).toBeLessThanOrEqual(p);
        expect(l.slice(3, 9)).toBe(plain.slice(3, 9));
        const copy = new Lines(plain);
        copy.apply(back);
        expect(copy.all()).toBe(was);
      }
    }
  });
  it('finds what was typed, also when a word was put in from elsewhere', () => {
    expect(typed('aaa', 'aaaa', 2, 1)).toEqual({ start: 1, end: 1, text: 'a' });
    expect(typed('abc', 'ac', 1, 2)).toEqual({ start: 1, end: 2, text: '' });
    const t = typed('teh cat', 'the cat sat', 7, 0);
    expect('teh cat'.slice(0, t.start) + t.text + 'teh cat'.slice(t.end)).toBe('the cat sat');
    expect(moved(3, [{ range: { start: 1, end: 2 }, text: 'xyz' }])).toBe(5);
  });
});

describe('colours of the source', () => {
  it('cover each line exactly and carry fences on to the next lines', () => {
    const lines = [
      '---',
      'title: x',
      '---',
      '# A **b**',
      '- [x] c `d`',
      '```js',
      '# no heading',
      '```',
      '> | a | $x$',
      '$$',
      'a',
      '$$',
    ];
    let mood: ReturnType<typeof paint>['next'] = '';
    const seen = lines.map((l, i) => {
      const p = paint(l, mood, i === 0);
      expect(p.bits.reduce((n, b) => n + b[1], 0)).toBe(l.length);
      mood = p.next;
      return p.bits.map((b) => b[0]);
    });
    expect(seen[6]).toEqual(['code']);
    expect(seen[3]).toContain('strong');
    expect(mood).toBe('');
  });
  it('are renewed after a change as if all lines were read again', () => {
    for (let round = 0; round < 200; round++) {
      const l = new Lines(
        Array.from({ length: 30 }, () => ['a', '```', '$$', '<!-- x', '-->', '~~~', '---', ''][roll(8)]).join('\n'),
      );
      const m = new Moods(() => l.text);
      m.of(roll(30));
      for (let k = 0; k < 10; k++) {
        const start = roll(l.length + 1);
        const { touched } = l.apply([
          { range: { start, end: Math.min(l.length, start + roll(9)) }, text: ['\n```\n', 'x', '', '$$'][roll(4)]! },
        ]);
        for (const t of touched) m.change(t.from, t.gone, t.came);
        const fresh = new Moods(() => l.text);
        for (const i of [roll(l.count), l.count - 1]) expect(m.of(i)).toBe(fresh.of(i));
      }
    }
  });
});

describe('lists while writing', () => {
  it('go on with Enter and end at an empty item', () => {
    expect(run(lists.enter, '- one¦')).toBe('- one\n- ¦');
    expect(run(lists.enter, '- [x] one¦ two')).toBe('- [x] one\n- [ ] ¦two');
    expect(run(lists.enter, '- one\n- ¦')).toBe('- one\n\n¦');
    expect(run(lists.enter, '- one\n  - ¦')).toBe('- one\n- ¦');
    expect(run(lists.enter, '> words¦')).toBe('> words\n> ¦');
    expect(run(lists.enter, '> - a¦')).toBe('> - a\n> - ¦');
    expect(run(lists.enter, 'words¦')).toBe('null');
    expect(run(lists.enter, '¦- one')).toBe('null');
  });
  it('leave an empty line behind a list, so that the next words are no longer part of it', () => {
    expect(run(lists.enter, '- a\n- b\n- ¦')).toBe('- a\n- b\n\n¦');
    expect(run(lists.enter, '1. a\n2. ¦')).toBe('1. a\n\n¦');
    expect(run(lists.enter, '- [x] a\n- [ ] ¦')).toBe('- [x] a\n\n¦');
    expect(run(lists.enter, '> - a\n> - ¦')).toBe('> - a\n>\n> ¦');
    expect(run(lists.enter, '> a\n> ¦')).toBe('> a\n\n¦');
    expect(run(lists.enter, '- a\n- ¦\n- b')).toBe('- a\n\n¦\n\n- b');
    expect(run(lists.enter, '- a\n\n- ¦')).toBe('- a\n\n¦');
    expect(run(lists.enter, '- a\r\n- ¦')).toBe('- a\r\n\r\n¦');
  });
  it('go one list outward from an empty item inside of another', () => {
    expect(run(lists.enter, '1. a\n   - x\n   - ¦\n2. b')).toBe('1. a\n   - x\n2. ¦\n3. b');
    expect(run(lists.enter, '- [ ] a\n  1. x\n  2. ¦')).toBe('- [ ] a\n  1. x\n- [ ] ¦');
    expect(run(lists.enter, '> - a\n>   - ¦')).toBe('> - a\n> - ¦');
  });
  it('keep every number before a new item, and those behind it that still fit', () => {
    expect(run(lists.enter, '5. a\n7. b\n9. c¦')).toBe('5. a\n7. b\n9. c\n10. ¦');
    expect(run(lists.enter, '5. a\n7. b¦\n8. c\n12. d')).toBe('5. a\n7. b\n8. ¦\n9. c\n12. d');
  });
  it('take no room along when Enter divides words', () => {
    expect(run(lists.enter, '- [ ] one¦  two')).toBe('- [ ] one\n- [ ] ¦two');
    expect(run(lists.enter, '1. one¦ two')).toBe('1. one\n2. ¦two');
    expect(run(lists.enter, '- one ¦cut¦ two')).toBe('- one \n- ¦two');
  });
  it('count on, and keep one number for all when they are written that way', () => {
    expect(run(lists.enter, '3. a¦\n4. b\n5. c')).toBe('3. a\n4. ¦\n5. b\n6. c');
    expect(run(lists.enter, '1. a¦\n1. b')).toBe('1. a\n1. ¦\n1. b');
    expect(run(lists.enter, '1) a\n   - x¦\n2) b')).toBe('1) a\n   - x\n   - ¦\n2) b');
  });
  it('take what is inside along when they move in, out, up and down', () => {
    expect(run((l, a, b) => lists.shift(l, a, b, 1), '- a\n- b¦\n  - c\n\n    more\n- d')).toBe(
      '- a\n  - b¦\n    - c\n\n      more\n- d',
    );
    expect(run((l, a, b) => lists.shift(l, a, b, -1), '- a\n  - b¦\n    - c\n- d')).toBe('- a\n- b¦\n  - c\n- d');
    expect(run((l, a, b) => lists.shift(l, a, b, 1), '1. a\n2. b¦\n3. c')).toBe('1. a\n   1. b¦\n2. c');
    expect(run((l, a, b) => lists.shift(l, a, b, -1), '1. a\n   1. b¦\n2. c')).toBe('1. a\n2. b¦\n3. c');
    expect(run((l, a, b) => lists.shift(l, a, b, 1), '- a¦')).toBe('null');
    expect(run((l, a, b) => lists.moveLines(l, a, b, -1), '1. a\n   - x\n2. b¦\n   - y')).toBe('1. b¦\n   - y\n2. a\n   - x');
    expect(run((l, a, b) => lists.moveLines(l, a, b, 1), '- a¦\n  - x\n- b\n- c')).toBe('- b\n- a¦\n  - x\n- c');
    expect(run((l, a, b) => lists.moveLines(l, a, b, 1), 'o¦ne\ntwo')).toBe('two\no¦ne');
  });
  it('tick tasks and number again', () => {
    expect(run(lists.tick, '- [ ] a¦\n- [x] ¦b')).toBe('- [x] a¦\n- [x] ¦b');
    expect(run((l, a) => lists.renumber(l, a), '4. a¦\n4. b\n9. c')).toBe('4. a¦\n5. b\n6. c');
  });
  it('never lose a letter, whatever is moved', () => {
    const pieces = ['- a', '  - b', '1. c', '   2. d', '', 'text', '> - q', '    deep', '- [ ] t', '10. x'];
    const letters = (s: string) =>
      s
        .replace(/[\s\d]/g, '')
        .split('')
        .sort()
        .join('');
    for (let k = 0; k < 3000; k++) {
      const s = Array.from({ length: 1 + roll(9) }, () => pieces[roll(pieces.length)]).join('\n'),
        l = new Lines(s),
        p = roll(s.length + 1);
      const by = roll(2) ? 1 : -1;
      const c = roll(2) ? lists.shift(l, p, p, by) : lists.moveLines(l, p, p, by);
      if (!c) continue;
      l.apply(c.edits);
      expect(letters(l.all()), `${s}\n-- ${p} ${by} -->\n${l.all()}`).toBe(letters(s));
      expect(c.selection.start).toBeGreaterThanOrEqual(0);
      expect(c.selection.start).toBeLessThanOrEqual(l.length);
    }
  });
});

const small = '| Name | Price |\n|:-----|------:|\n| Tea ¦| 3 |\n| Milk \\| cream | `a` |';
const doing = (what: table.Act) => (l: Lines, a: number) => table.act(l, a, what);
describe('tables in the source', () => {
  it('are found, and the caret goes from cell to cell', () => {
    const [l, a] = at(small);
    const t = table.around(l, l.line(a))!;
    expect(t.rows).toEqual([
      ['Name', 'Price'],
      ['Tea', '3'],
      ['Milk \\| cream', '`a`'],
    ]);
    expect(t.sides).toEqual(['left', 'right']);
    const next = table.step(l, a, 1) as { start: number; end: number };
    expect(l.slice(next.start, next.end)).toBe('3');
    const end = table.step(l, l.length - 3, 1) as MdChange;
    expect(after(l, end)).toBe(
      '| Name          | Price |\n| :------------ | ----: |\n| Tea           |     3 |\n| Milk \\| cream |   `a` |\n| ¦              |       |',
    );
    expect(table.around(new Lines('a | b\n\nc'), 0)).toBeNull();
  });
  it('get rows and columns, keep the heading on top and never lose a cell', () => {
    expect(run(doing('row-below'), small)).toContain('|     3 |\n| ¦');
    expect(run(doing('column-right'), small).split('\n')[0]).toBe('| Name          |     | Price |');
    expect(run(doing('column-on'), small).split('\n')[0]).toBe('| Price | Name          |');
    expect(run(doing('row-up'), small)).toMatch(/heading stays/);
    expect(run(doing('align-centre'), small)).toContain(':-----------:');
    expect(run(doing('format'), '| a | b |\n|---|---|\n| 1¦ | 2 | 3 |')).toMatch(/nothing is lost/);
    expect(run(doing('heading-down'), '|a¦|\n|-|\n|1|').split('\n').length).toBe(4);
  });
  it('sort whole rows, numbers as numbers and words as words', () => {
    const rows = [
      ['b', '10'],
      ['', ''],
      ['a', '9'],
      ['c', '1,000.50'],
    ];
    expect(table.sort(rows, 1, 1, 'en').map((r) => r[1])).toEqual(['9', '10', '1,000.50', '']);
    expect(table.sort(rows, 0, -1, 'en').map((r) => r[0])).toEqual(['c', 'b', 'a', '']);
    expect([
      table.amount('€ 1.234,5'),
      table.amount('(12)'),
      table.amount('00123'),
      table.amount('12a'),
      table.amount('−3 %'),
    ]).toEqual([1234.5, -12, 123, null, -3]);
  });
  it('end with Enter in an empty row', () => {
    const s = '| a | b |\n|---|---|\n| 1 | 2 |';
    expect(run(table.row, `${s}¦`)).toBe(`${s}\n| ¦ |  |`);
    expect(run(table.row, `${s}\n|  |  |¦`)).toBe(`${s}\n\n¦`);
  });
  it('go down one row with Enter and never break a row', () => {
    const s = '| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |',
      l = new Lines(s);
    const chosen = (at: number) => {
      const c = table.row(l, at, at)!;
      return 'edits' in c ? 'a change' : l.slice(c.start, c.end);
    };
    expect(chosen(s.indexOf('b'))).toBe('2');
    expect(chosen(s.indexOf('1'))).toBe('3');
    expect(chosen(s.indexOf('---|'))).toBe('1');
    expect(run(table.row, s.replace('4', '4¦'))).toBe(`${s}\n|  | ¦ |`);
    expect(run(table.row, '| wo¦rd | b |\n|---|---|')).toBe('| word | b |\n|---|---|\n| ¦ |  |');
    expect(run(table.lineBreak, s.replace('1', '1¦'))).toBe(s.replace('1', '1<br>¦'));
    expect(run(table.lineBreak, 'no table¦')).toBe('null');
  });
  it('take 5,000 rows without getting slow', () => {
    const l = new Lines('| n | v |\n|---|---|\n' + Array.from({ length: 5000 }, (_, i) => `| ${5000 - i} | x${i} |`).join('\n'));
    const t = performance.now();
    const c = table.act(l, 23, 'sort-up') as MdChange;
    expect(performance.now() - t).toBeLessThan(1500);
    l.apply(c.edits);
    expect(table.around(l, 2)!.rows[1]).toEqual(['1', 'x4999']);
  });
});

describe('tables from the clipboard', () => {
  it('keep zeros, currencies, dates, formulas, quotes and line breaks', () => {
    const csv = 'id,price,when,sum,note\r\n00123,"€1,50",2026-01-02,=A1*B1*2,"two\nlines ""q"" | x"\r\n';
    expect(paste.guess(csv)).toBe(',');
    const { rows } = paste.values(csv, ',');
    expect(rows[1]).toEqual(['00123', '€1,50', '2026-01-02', '=A1*B1*2', 'two\nlines "q" | x']);
    const t = paste.toTable(rows);
    expect(t.rows[1]).toEqual(['00123', '€1,50', '2026-01-02', '=A1\\*B1\\*2', 'two<br>lines "q" \\| x']);
    // And back again without a difference.
    expect(paste.values(paste.divided(t.rows, ','), ',').rows).toEqual(rows);
    expect(paste.values(paste.divided(t.rows, '\t'), '\t').rows).toEqual(rows);
  });
  it('are told from ordinary text', () => {
    expect(paste.guess('Dear Ann, how are you')).toBeNull();
    expect(paste.guess('one\ttwo')).toBe('\t');
    expect(paste.guess('a;b\n1,5;2,5')).toBe(';');
    for (const words of [
      'Dear Ann,\nthank you, see you soon',
      'First, we go.\nThen, we rest.',
      'Well, we went home early that day, which was good\nSo, she said that all was fine, which it was',
      'let a = 1;\nlet b = 2;',
      'call(a, b)\ncall(c, d)',
      'for (a; b; c) {\nfor (d; e; f) {',
      'if (a || b)\nif (c || d)',
      '\tconst a = 1\n\tconst b = 2',
    ])
      expect(paste.guess(words), words).toBeNull();
    expect(paste.guess('name,town\nAnn,Oslo\nBo,Rome')).toBe(',');
    expect(paste.guess('id,name,town\n1,Ann,Oslo')).toBe(',');
    expect(paste.guess('a\tb\n1\t2')).toBe('\t');
    expect(paste.markdown('|a|b|\n|-|-|\n|1|2|')).toEqual([
      ['a', 'b'],
      ['1', '2'],
    ]);
    expect(paste.values('"a\tb', '\t').open).toBe(true);
  });
  it('become HTML without anything active', () => {
    const t = paste.toTable([['a'], ['<script>x</script>']]);
    const h = paste.html({ ...t, rows: [...t.rows, ['**b** [l](x.md) `<i>`']] }).join('\n');
    expect(h).not.toContain('<script');
    expect(h).toContain('<strong>b</strong> <a href="x.md">l</a> <code>&lt;i&gt;</code>');
  });
});

describe('repair of tables', () => {
  const look = (s: string) => {
    const l = new Lines(s),
      [a, z] = repair.stretch(l, 0)!;
    return { l, a, z, list: repair.examine(l, a, z) };
  };
  const sure = (s: string) => {
    const { l, a, z, list } = look(s);
    return repair
      .mended(
        l,
        a,
        z,
        list,
        list.map((t) => t.sure),
      )
      .join('\n');
  };
  it('mends what is certain', () => {
    expect(sure('| a | b |\n| 1 | 2 |')).toBe('| a | b |\n| --- | --- |\n| 1 | 2 |');
    expect(sure('| a | b |\n|:==|—:|\n| 1 |')).toBe('| a | b |\n| :-- | --: |\n| 1 |  |');
    expect(sure('| a | b |\n|---|---|\n| `x|y` | 2 |')).toBe('| a | b |\n|---|---|\n| `x\\|y` | 2 |');
    expect(look('| a | b |\n|---|---|\n| [t](x.md) |  |').list).toEqual([]);
  });
  it('asks where a boundary is not certain, and changes nothing by itself', () => {
    const s = '| a | b |\n|---|---|\n| 1 | 2 | 3 |\nmore';
    const { list } = look(s);
    expect(list.map((t) => t.sure)).toEqual([null, null]);
    expect(sure(s)).toBe(s);
    expect(list[0]!.ways.map((w) => w.lines[0])).toEqual(['| 1 | 2 \\| 3 |', '| 1 \\| 2 | 3 |']);
  });
});

describe('find and replace', () => {
  const ask = {
    text: 'Tea tea\nteapot 12-34',
    find: 'tea',
    pattern: false,
    matchCase: false,
    word: false,
    replace: 'x',
    from: 0,
    to: 99,
  };
  const hits = (a: Partial<typeof ask>) => {
    const f = search({ ...ask, ...a });
    return 'hits' in f ? f.hits : f.wrong;
  };
  it('knows words, cases, patterns and parts', () => {
    expect(hits({})).toHaveLength(3);
    expect(hits({ word: true })).toHaveLength(2);
    expect(hits({ matchCase: true })).toHaveLength(2);
    expect(hits({ from: 4 })).toHaveLength(2);
    expect(hits({ pattern: true, find: '(\\d+)-(\\d+)', replace: '$2\\n$1 $$ $&' })).toEqual([
      { start: 15, end: 20, now: '34\n12 $ 12-34' },
    ]);
    expect(hits({ pattern: true, find: '^', replace: '> ' })).toHaveLength(2);
    expect(typeof hits({ pattern: true, find: '(' })).toBe('string');
  });
});

describe('the preview', () => {
  const range = { start: 0, end: 0 };
  const shows = {
    picture: () => undefined,
    formula: () => undefined,
    drawing: () => undefined,
    contents: () => undefined,
    note: (s: string) => s,
  };
  it('takes over only known elements of written HTML, even when it was not cleaned before', () => {
    const box = document.createElement('div');
    box.append(
      copied(
        '<p onclick="x()" style="color:red;position:fixed">a<script>bad()</script><object data="x"></object><b>b</b></p><a href="javascript:x()">c</a><svg onload="x()"></svg>',
        shows.picture,
      ),
    );
    expect(box.querySelector('script, object, svg, [onclick], [href]')).toBeNull();
    expect(box.querySelector('b')?.textContent).toBe('b');
    expect(box.querySelector('p')?.style.position).toBe('');
  });
  /** One paragraph made of these inlines. */
  const paragraph = (list: Partial<MdInline>[]): HTMLElement =>
    build(
      {
        part: [1, 0, 0, 0, 10],
        assets: [],
        html: [],
        hues: [],
        names: [],
        blocks: [
          {
            id: 1,
            kind: { type: 'paragraph' },
            range,
            content: range,
            parent: null,
            next: 1,
            attributes: { id: null, classes: [], pairs: [] },
            inlines: list.map((x, i) => ({ kind: { type: 'text' }, range, text: '', parent: null, next: i + 1, ...x })),
          },
        ],
      },
      shows,
    );
  const html = (text: string): Partial<MdInline> => ({ kind: { type: 'html' }, text });
  it('leaves out words inside of scripts and drawings, as every export does', () => {
    const box = document.createElement('div');
    box.append(
      copied('<div>a<svg><text>t</text></svg><script>x()</script><style>p{}</style><video>v</video>b</div>', shows.picture),
    );
    expect(box.textContent).toBe('ab');
    const own = [html('<svg>'), html('<script>'), { text: 'x()' }, html('</script>'), html('</svg>')];
    expect(paragraph([{ text: 'a' }, ...own, { text: 'b' }]).textContent).toBe('ab');
    expect(paragraph([{ text: 'a' }, html('<svg/>'), { text: 'b' }]).textContent).toBe('ab');
  });
  it('shows a link that can lead nowhere as plain text', () => {
    const link = (to: string) =>
      paragraph([{ kind: { type: 'link', to, title: '', form: 'inline' }, next: 2 }, { text: 'words' }]);
    for (const to of ['javascript:x()', 'JaVa\nscript:x()', ' data:text/html,x', 'vbscript:x', 'file:///etc/x']) {
      expect(link(to).querySelector('a, [data-to], [role=link]'), to).toBeNull();
      expect(link(to).textContent).toBe('words');
    }
    for (const to of ['https://a.example', 'mailto:a@b.example', '#part', 'other.md', '//a.example/x'])
      expect(link(to).querySelector('a')?.dataset.to, to).toBe(to);
    const box = document.createElement('div');
    box.append(copied('<a>one</a> <a href="javascript:x()">two</a> <a href="#x">three</a>', shows.picture));
    expect([...box.querySelectorAll('a')].map((a) => a.textContent)).toEqual(['three']);
    expect(box.textContent).toBe('one two three');
  });
  it('shows a paragraph with too many parts as its words, and says so', () => {
    const many = (n: number) =>
      paragraph(Array.from({ length: n }, (_, i) => (i % 2 ? { text: 'a ' } : { kind: { type: 'strong' }, next: i + 2 })));
    expect(many(6000).querySelectorAll('strong')).toHaveLength(3000);
    const plain = many(6002);
    expect(plain.querySelectorAll('strong')).toHaveLength(0);
    expect(plain.querySelector('.crowded')?.textContent).toContain('too many parts');
    expect(plain.textContent).toContain('a '.repeat(3001));
    const box = document.createElement('div');
    box.append(copied(`<p>${'<b>x</b> '.repeat(20000)}<script>no</script></p>`, shows.picture));
    expect(box.querySelectorAll('b')).toHaveLength(0);
    expect(box.textContent).toContain('x '.repeat(20000));
    expect(box.textContent).not.toContain('no');
  });
  it('shows words of a document as words, whatever they are', () => {
    const attributes = { id: null, classes: [], pairs: [] };
    const words = '<img src=x onerror=y>';
    const el = build(
      {
        part: [1, 0, 0, 0, words.length],
        assets: [],
        html: [],
        hues: [],
        names: [],
        blocks: [
          {
            id: 1,
            kind: { type: 'paragraph' },
            range,
            content: range,
            parent: null,
            next: 1,
            attributes,
            inlines: [{ kind: { type: 'text' }, range: { start: 0, end: words.length }, text: words, parent: null, next: 1 }],
          },
        ],
      },
      shows,
    );
    expect(el.querySelector('img')).toBeNull();
    expect(el.textContent).toBe(words);
    expect(places.get(el.querySelector('p')!.firstChild!)).toEqual([0, words.length]);
  });
});

describe('sections', () => {
  const text = '# T\n\n## A\n\na\n\n### A1\n\n## B\n\nb';
  const l = new Lines(text);
  const list = [1, 2, 3, 2].map((level, i) => {
    const words = ['T', 'A', 'A1', 'B'][i]!;
    return { id: i, level, anchor: words.toLowerCase(), words, start: text.indexOf(`${'#'.repeat(level)} ${words}\n`) };
  });
  it('move with everything in them', () => {
    expect(sections.current(list, text.length)).toBe(3);
    const after2 = '# T\n\n## B\n\nb\n\n## A\n\na\n\n### A1';
    for (const [i, by] of [
      [1, 1],
      [3, -1],
    ] as const) {
      const own = new Lines(text);
      own.apply(sections.move(own, list, i, by)!.edits);
      expect(own.all()).toBe(after2);
    }
    expect(sections.move(l, list, 2, 1)).toBeNull();
  });
  it('keep the empty lines between them where they were, at the end of a file too', () => {
    const swap = (own: string, starts: [string, number][]) => {
      const x = new Lines(own);
      const h = starts.map(([words, level], id) => ({ id, level, words, anchor: words, start: own.indexOf(words) }));
      x.apply(sections.move(x, h, 0, 1)!.edits);
      return x.all();
    };
    const two: [string, number][] = [
      ['# A', 1],
      ['# B', 1],
    ];
    expect(swap('# A\n\na\n\n\n# B\n\nb\n', two)).toBe('# B\n\nb\n\n\n# A\n\na\n');
    expect(swap('# A\r\na\r\n# B\r\nb', two)).toBe('# B\r\nb\r\n# A\r\na');
    // An underlined heading would take the paragraph above it into itself.
    const under: [string, number][] = [
      ['A\n=', 1],
      ['# B', 1],
    ];
    expect(swap('A\n=\na\n# B\nb\n', under)).toBe('# B\nb\n\nA\n=\na\n');
  });
  it('are listed with links, and the list is renewed where it stands', () => {
    const own = new Lines(text);
    own.apply(sections.refresh(own, list, 5).edits);
    expect(own.all()).toContain('<!-- contents -->\n\n- [A](#a)\n  - [A1](#a1)\n- [B](#b)\n\n<!-- /contents -->\n\n## A');
    const once = own.all();
    own.apply(sections.refresh(own, list, 0).edits);
    expect(own.all()).toBe(once);
  });
});

describe('several cursors, brackets and folds', () => {
  it('write at every place and keep the order', () => {
    const l = new Lines('ab ab ab');
    const r = typing.several(
      [
        { start: 3, end: 5 },
        { start: 0, end: 2 },
        { start: 6, end: 8 },
      ],
      (s) => ({ ...s, text: 'xyz' }),
    );
    l.apply(r.change.edits);
    expect(l.all()).toBe('xyz xyz xyz');
    expect(r.change.selection.start).toBe(7);
    expect(r.extras.map((s) => s.start)).toEqual([3, 11]);
  });
  it('count a flag or a family as one letter and find the bracket that belongs to one', () => {
    const l = new Lines('a👩‍👩‍👧b (x [y] \\) z)');
    expect(typing.beside(l, 9, -1)).toBe(1);
    const at = l.all().indexOf('(');
    expect(typing.brackets(l, at)).toEqual([at, l.length - 1]);
    expect(typing.word(new Lines('one two'), 7, -1)).toBe(4);
  });
  it('fold a section up to the next one and code up to its end', () => {
    const l = new Lines('# a\n## b\nx\n```\n# no\n```\n\n## c');
    const m = new Moods(() => l.text);
    const f = (i: number) => typing.foldable(l, (k) => m.of(k), i);
    expect([f(0), f(1), f(2), f(3), f(7)]).toEqual([7, 5, null, 5, null]);
  });
});

describe('links and pictures', () => {
  it('are read from the source and written back the same', () => {
    for (const s of ['[a](b.md)', '![a [b] c](<my pic.png> "Say \\"hi\\""){width=50%}', '[x](a(b)c)', '[](#top)']) {
      const l = new Lines(`Words ${s} more`),
        k = links.linkAt(l, 8)!;
      expect(l.slice(k.range.start, k.range.end), s).toBe(s);
      expect(links.write(k), s).toBe(s);
    }
    expect(links.linkAt(new Lines('Words [a](b.md) more'), 2)).toBeNull();
  });
  it('never end early, whatever the words and the address are', () => {
    for (const [words, address] of [
      ['a] b', 'x) y'],
      ['a [b', 'x(y'],
      ['two\nlines', 'a <b>.png'],
    ] as const) {
      const s = links.write({ picture: true, words, address, title: 'a "b"', attributes: '' }),
        k = links.linkAt(new Lines(s), 1)!;
      expect(k.range, s).toEqual({ start: 0, end: s.length });
    }
  });
});

describe('blocks that are put in', () => {
  it('stand between empty lines and keep the line ends of the document', () => {
    const l = new Lines('one\r\ntwo\r\n\r\nthree');
    const c = links.block(l, 1, 'a\nXb', 2, 3);
    l.apply(c.edits);
    expect(l.all()).toBe('one\r\ntwo\r\n\r\na\r\nXb\r\n\r\nthree');
    expect(l.slice(c.selection.start, c.selection.end)).toBe('X');
  });
  it('take the place of an empty line', () => {
    const l = new Lines('one\n\nthree');
    l.apply(links.block(l, 4, '---').edits);
    expect(l.all()).toBe('one\n\n---\n\nthree');
  });
});

describe('values put into a table', () => {
  it('go into the cells from the cursor on and make room for more', () => {
    const l = new Lines('| a | b |\n|---|--:|\n| 1 | 2 |');
    const c = table.fill(l, l.all().indexOf('2'), [
      ['007', '€ 5'],
      ['x', '=A1'],
    ]);
    expect(typeof c).toBe('object');
    l.apply((c as MdChange).edits);
    const t = table.around(l, 0)!;
    expect(t.rows).toEqual([
      ['a', 'b', ''],
      ['1', '007', '€ 5'],
      ['', 'x', '=A1'],
    ]);
    expect(t.sides[1]).toBe('right');
  });
  it('are refused where a cell would be lost', () => {
    const l = new Lines('| a |\n|---|\n| 1 | 2 |');
    expect(typeof table.fill(l, 2, [['x']])).toBe('string');
  });
});

describe('drawings', () => {
  const block = {
    range: { start: 0, end: 60 },
    content: { start: 10, end: 50 },
    inlines: [
      // Two lines behind the marks of a quote, each on its own.
      { text: 'pie\n', range: { start: 12, end: 16 } },
      { text: '"😀b" : x\n', range: { start: 18, end: 28 } },
    ],
  } as unknown as MdBlock;
  it('finds a mistake behind the marks of a quote and after letters of two units', () => {
    expect(placeOf(block, { line: 0, column: 1, message: '' })).toBe(13);
    expect(placeOf(block, { line: 1, column: 2, message: '' })).toBe(21);
    expect(placeOf(block, { line: 1, column: 99, message: '' })).toBe(27);
    expect(placeOf(block, { line: 7, column: 0, message: '' })).toBe(50);
  });
  it('finds the page and the line of what reaches over a margin', () => {
    const detail = 'page 2: text (line 14); page 3: a drawing or line; 4 more';
    expect(spilled([{ code: 'md-overflow', detail }])).toEqual([
      { page: 2, what: 'Text', line: 14 },
      { page: 3, what: 'A drawing or line', line: null },
    ]);
  });
  it('lists every mistake that would be printed as its source', () => {
    const w = (code: string, detail: string) => ({ code, detail });
    const all = [w('md-not-found', 'line 1: x'), w('md-drawing-failed', 'line 4: Pie chart: a; b is wrong; line 19: Map: no')];
    expect(mistakes(all)).toEqual([
      { line: 4, words: 'Line 4: Pie chart: a; b is wrong' },
      { line: 19, words: 'Line 19: Map: no' },
    ]);
  });
  it('changes the name of a file only where it stands as a whole', () => {
    const source = '{"data":{"url":"a.csv"},"title":"from a.csv"}';
    expect(renamed(source, 'a.csv', 'b "$&".csv')).toBe('{"data":{"url":"b \\"$&\\".csv"},"title":"from a.csv"}');
    expect(renamed(source, 'c.csv', 'd.csv')).toBeNull();
  });
});
