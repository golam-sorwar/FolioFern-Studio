import { describe, expect, it } from 'vitest';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { asError, unpack } from '@/lib/bridge';
import { describe as say } from '@/lib/describe';
import { areasOf, moved, ranges, textOf, wordAt } from '@/lib/editor';
import { byteLimit, bytes, change, differs, explain, note, pace, stem, timeLeft, toPt } from '@/lib/format';
import { aligned, follow, inside, magnets, matches, snap, spread, union } from '@/lib/objects';
import { pageList } from '@/lib/print';
import { changes, joined, restyle, split } from '@/lib/richtext';
import {
  bent,
  clamp,
  cropped,
  extras,
  flat,
  fresh,
  inscribed,
  moved as turnedSheet,
  operations,
  separate,
  simple,
  output,
  turned,
} from '@/lib/studio';
import { findAnything } from '@/lib/search';
import { findTools, homeTools, problems, start, suited, toolById, tools } from '@/lib/tools';
import { covered, difference, fromHtml, hit, places, splice, typedPiece, vertical, wordAround } from '@/lib/typing';

describe('time that is left', () => {
  it('is told in round words and never as an exact second', () => {
    expect([4, 32, 54, 61, 600, 3600, 9000].map(timeLeft)).toEqual([
      'a few seconds left',
      'about 30 seconds left',
      'about 50 seconds left',
      'about 1 minute left',
      'about 10 minutes left',
      'about 1 hour left',
      'about 3 hours left',
    ]);
  });
  it('stays out until the engine has seen enough', () => {
    expect(pace({ total: 20 })).toBe('');
    expect(pace({ total: 20, pace: { seconds: 1, rate: null, left: null } })).toBe('');
    expect(pace({ total: 20, pace: { seconds: 9, rate: 2.5, left: 32 } })).toBe(
      '2.5 a second · about 30 seconds left in this step',
    );
    // Thousandths of a video are no pages or pictures that somebody could count.
    expect(pace({ total: 1000, pace: { seconds: 9, rate: 12, left: 70 } })).toBe('about 1 minute left in this step');
  });
  it('names the folder that has too little space', () => {
    const e = (scratch: boolean) => explain({ code: 'lowSpace', neededMib: 900, freeMib: 12, scratch });
    expect(e(true).title).toContain('temporary files');
    expect(e(false).next).toContain('900 MB');
  });
});
describe('tools for an open file', () => {
  it('follow what is known about it', () => {
    const pdf = (more: object) =>
      suited({
        bytes: 1000,
        info: { type: 'pdf', pages: [{}], fonts: ['A'], formFields: 0, encrypted: false, signed: false, ...more } as never,
      }).map((t) => t.id);
    expect(pdf({})[0]).toBe('merge');
    expect(pdf({ fonts: [], pages: [{}, {}] }).slice(0, 2)).toEqual(['ocr', 'organise']);
    expect(pdf({ encrypted: true, formFields: 3 }).slice(0, 2)).toEqual(['unlock', 'fill-form']);
    const photo = suited({ bytes: 4e6, info: { type: 'image', hasGps: true } as never }).map((t) => t.id);
    expect(photo.slice(0, 2)).toEqual(['image-privacy', 'compress-image']);
    expect(suited({ bytes: 1, info: null })).toEqual([]);
  });
});
describe('picture editor', () => {
  it('knows the size of the result when nothing is enlarged', () => {
    const s = fresh('jpeg', false);
    s.size = { w: 600, h: 600 };
    const size = (mode: typeof s.mode, upscale: boolean) => {
      Object.assign(s, { mode, upscale });
      return output(300, 200, s);
    };
    expect(size('cover', false)).toEqual([200, 200]);
    expect(size('pad', false)).toEqual([600, 600]);
    expect(size('fit', false)).toEqual([300, 200]);
    expect(size('stretch', false)).toEqual([300, 200]);
    expect(size('cover', true)).toEqual([600, 600]);
  });
  it('counts the pictures laid over and behind in the order they are sent', () => {
    const s = fresh('jpeg', false),
      file = (name: string) => ({ handle: name, name }) as OpenedFile;
    s.page = 2;
    s.turn = 90;
    s.logo = { file: file('logo'), x: 0.5, y: 0.5, width: 0.2, opacity: 1, angle: 0, tile: false };
    s.cutout = { ...separate(), fill: 'picture', picture: file('wall') };
    const all = operations(s);
    expect(extras(s).map((f) => f.name)).toEqual(['wall', 'logo']);
    expect(all.slice(0, 3).map((o) => o.op)).toEqual(['pick-page', 'orient', 'remove-background']);
    expect(all.flatMap((o) => (o.op === 'picture-overlay' ? [[o.input, !!o.behind]] : []))).toEqual([
      [1, true],
      [2, false],
    ]);
    expect(JSON.stringify(all)).not.toContain('handle');
  });
  it('draws a curve through its points without overshooting', () => {
    const f = bent([
      { x: 0, y: 0 },
      { x: 0.5, y: 0.9 },
      { x: 1, y: 1 },
    ]);
    expect(f(0.5)).toBeCloseTo(0.9);
    const all = Array.from({ length: 101 }, (_, i) => f(i / 100));
    expect(all.every((v, i) => v >= 0 && v <= 1 && (!i || v >= all[i - 1]!))).toBe(true);
    expect(bent([])(0.3)).toBe(0.3);
  });
});

describe('a separated subject', () => {
  const step = (c: Partial<ReturnType<typeof separate>>) => {
    const s = fresh('png', true);
    s.cutout = { ...separate(), ...c };
    return JSON.parse(JSON.stringify(operations(s)[1])) as Record<string, unknown>;
  };
  it('puts exactly one kind of background behind itself', () => {
    expect(step({})).not.toHaveProperty('backdrop');
    expect(step({ fill: 'colour', colour: '#112233' })).toMatchObject({ background: '#112233' });
    const g = step({ fill: 'gradient', colour: '#000000', second: '#ffffff', angle: 45 });
    expect(g).toMatchObject({ backdrop: { kind: 'gradient', from: '#000000', to: '#ffffff', angle: 45 } });
    expect(g).not.toHaveProperty('background');
    expect(step({ fill: 'blur', blur: 60 })).toMatchObject({ backdrop: { kind: 'blur', amount: 60 } });
  });
  it('is told from a wall by its colour only when that was chosen', () => {
    expect(step({})).not.toHaveProperty('wall');
    expect(step(separate(true)).wall).toEqual({ reach: 35, spill: 100 });
    expect(step({ wall: { colour: '#00b140', reach: 20, spill: 50 } }).wall).toEqual({ colour: '#00b140', reach: 20, spill: 50 });
  });
});

describe('a measured difference', () => {
  const d = {
    identical: false,
    changed: 0.1234,
    mean: 1.456,
    most: 37.6,
    edgeMean: null,
    edgeMost: null,
    frames: [1, 1] as [number, number],
    timing: 0,
  };
  it('names colours, soft edges, frames and times apart', () => {
    expect(differs(d)).toEqual(['12.3% of the pixels differ, by 1.46 of 255 on average and 38 at most']);
    expect(differs({ ...d, edgeMean: 0, edgeMost: 0, frames: [3, 3] }).slice(1)).toEqual([
      'Transparency is identical',
      '3 frames, times unchanged',
    ]);
    expect(differs({ ...d, edgeMean: 60.2, edgeMost: 128, frames: [3, 3], timing: 5 }).slice(1)).toEqual([
      'Transparency of soft edges differs by 60.2 of 255 on average and 128 at most',
      '3 frames, times off by up to 5 ms',
    ]);
    expect(differs({ ...d, frames: [3, 1] })[1]).toBe('3 frames became 1');
  });
  it('says identical only when it is', () => {
    expect(differs({ ...d, identical: true })).toEqual(['Every pixel is identical']);
    expect(differs({ ...d, changed: 0 })[0]).toBe('No pixel differs by a visible step');
    expect(differs({ ...d, changed: 0.00001 })[0]).toMatch(/^Less than 0.1%/);
  });
});

describe('sizes', () => {
  it('uses decimal units and never rounds a change to all or nothing', () => {
    expect(bytes(999)).toBe('999 B');
    expect(bytes(200_000)).toBe('200 KB');
    expect(bytes(999_960)).toBe('1 MB');
    expect(change(1_000_000, 1)).toBe('99.9% smaller');
    expect(change(100, 100)).toBe('Same size');
    expect(change(100, 150)).toBe('50% larger');
  });
  it('turns a limit into whole bytes', () => {
    expect(byteLimit(200, 'KB')).toBe(200_000);
    expect(byteLimit(200, 'KiB')).toBe(204_800);
    expect(byteLimit(1, 'KB', true)).toBe(999);
    expect(byteLimit(200, 'KB', true)).toBe(199_999);
    expect(byteLimit(1.5, 'GB')).toBe(1_500_000_000);
    expect(byteLimit(2, 'GiB', true)).toBe(2_147_483_647);
    expect(byteLimit(0, 'KB')).toBeNull();
    expect(byteLimit(NaN, 'MB')).toBeNull();
  });
  it('converts paper lengths', () => {
    expect(toPt(1, 'in')).toBe(72);
    expect(toPt(25.4, 'mm')).toBeCloseTo(72);
  });
  it('keeps the name before the last extension', () => {
    expect(stem('a.b.pdf')).toBe('a.b');
    expect(stem('.hidden')).toBe('.hidden');
  });
});

describe('image settings', () => {
  const s = () => fresh('jpeg', false);
  it('swaps sides for quarter turns', () => {
    expect(turned(400, 300, { ...s(), turn: 90 })).toEqual([300, 400]);
    expect(turned(400, 300, { ...s(), turn: 180 })).toEqual([400, 300]);
  });
  it('gives the exact size an ID photo asks for', () => {
    expect(output(4000, 3000, { ...s(), size: { w: 600, h: 600 }, mode: 'cover' })).toEqual([600, 600]);
  });
  it('does not enlarge when told not to', () => {
    expect(output(100, 80, { ...s(), size: { w: 1000, h: 800 }, upscale: false })).toEqual([100, 80]);
  });
  it('keeps the straightened crop inside the picture', () => {
    for (const straighten of [-45, -10, 0.5, 30]) {
      const x = { ...s(), straighten },
        a = inscribed(400, 300, x)!,
        [W, H] = turned(400, 300, x);
      expect(a.x >= 0 && a.y >= 0 && a.x + a.w <= W && a.y + a.h <= H).toBe(true);
      expect(a.w / a.h).toBeCloseTo(4 / 3, 1);
    }
  });
  it('orders steps so a crop applies after turning and before resizing', () => {
    const o = operations({ ...s(), turn: 90, crop: { x: 1, y: 2, w: 30, h: 40 }, size: { w: 15, h: 20 } }).map((x) => x.op);
    expect(o).toEqual(['orient', 'rotate', 'crop', 'resize', 'metadata', 'encode']);
  });
  it('removes personal details unless asked otherwise', () => {
    expect(operations(s())).toContainEqual({ op: 'metadata', policy: 'remove-personal' });
  });
  it('clamps areas to whole pixels inside', () => {
    expect(clamp({ x: -5.4, y: 90, w: 50.6, h: 50 }, 100, 100)).toEqual({ x: 0, y: 50, w: 51, h: 50 });
    expect(cropped(10, 20, s())).toEqual([10, 20]);
  });
});

describe('page text', () => {
  const w = (text: string, line: number, x: number) => ({ text, line, area: { x, y: line * 20, w: 30, h: 10 } });
  const words = [w('One', 0, 0), w('two', 0, 40), w('three', 1, 0)] as Parameters<typeof textOf>[0];
  it('copies lines and boxes in either direction', () => {
    expect(textOf(words, 2, 0)).toBe('One two\nthree');
    expect(areasOf(words, 0, 2)).toEqual([
      { x: 0, y: 0, w: 70, h: 10 },
      { x: 0, y: 20, w: 30, h: 10 },
    ]);
  });
  it('finds the word under the pointer', () => {
    expect(wordAt(words, 45, 5)).toBe(1);
    expect(wordAt(words, 300, 5)).toBe(-1);
    expect(wordAt(words, 300, 5, true)).toBe(1);
  });
  it('writes and reads page lists', () => {
    expect(ranges([4, 0, 1, 2])).toBe('1-3, 5');
    expect(pageList('1-3, 5', 6)).toEqual([0, 1, 2, 4]);
    expect(pageList('0', 6)).toBeNull();
    expect(pageList('3-1', 6)).toBeNull();
    expect(pageList('7', 6)).toBeNull();
  });
  it('moves chosen pages without losing any', () => {
    const o = moved(6, new Set([1, 4]), 0);
    expect(o).toEqual([1, 4, 0, 2, 3, 5]);
    expect([...moved(6, new Set([0, 5]), 3)].sort()).toEqual([0, 1, 2, 3, 4, 5]);
  });
});

describe('catalogue', () => {
  it('finds tools by everyday words', () => {
    for (const [q, id] of [
      ['shrink', 'compress-image'],
      ['under 200 KB', 'compress-pdf'],
      ['join', 'merge'],
      ['make searchable', 'ocr'],
    ] as const)
      expect(
        findTools(q).map((t) => t.id),
        q,
      ).toContain(id);
    expect(findTools('HEIC').length).toBeGreaterThan(0);
    expect(findTools('zzzz')).toEqual([]);
    // A whole name comes before longer names that begin with it.
    for (const t of tools) expect(findTools(t.name)[0]?.name).toBe(t.name);
  });
  it('keeps everyday tools on Home without repeating favourites', () => {
    const { chosen, popular } = homeTools(['edit-pdf', 'merge', 'compress-pdf', 'resize-image', 'compress-image', 'convert']);
    expect(chosen.map((t) => t.id)).toEqual(['edit-pdf', 'merge', 'compress-pdf', 'resize-image', 'compress-image', 'convert']);
    const ids = [...chosen, ...popular].map((t) => t.id);
    expect(new Set(ids).size).toBe(ids.length);
    for (const id of ['split', 'organise', 'pdf-to-word', 'pdf-to-excel', 'compare']) expect(ids, id).toContain(id);
  });
  it('finds tools and typed requests from Home, with a named tool first', () => {
    expect(findAnything('compress').rows[0]).toMatchObject({ tool: { id: 'compress-pdf' } });
    expect(findAnything('PDF to Word').rows[0]).toMatchObject({ tool: { id: 'pdf-to-word' } });
    expect(findAnything('compare').rows[0]).toMatchObject({ tool: { id: 'compare' } });
    const request = findAnything('compress below 2 MB');
    expect(request.rows[0]).toMatchObject({ command: { steps: ['Compress below 2 MB'] } });
    expect(findAnything('zzzz').rows).toEqual([]);
  });
  it('has a place of its own for Markdown, and finds its settings again in a recipe', () => {
    for (const q of ['md', 'markdown', 'readme', 'md to pdf', 'Markdown to PDF'])
      expect(findTools(q)[0]?.id, q).toBe('markdown-to-pdf');
    expect(findTools('pdf to markdown')[0]?.id).toBe('pdf-to-markdown');
    const t = toolById('markdown-to-pdf');
    if (t?.view !== 'form') throw new Error('not a form');
    expect(t.group).toBe('Convert');
    const v = { ...start(t.fields), paper: 'a5', landscape: 'landscape', contents: true, size: 12.5, extended: false };
    const plan = t.build(v, []);
    expect(plan.steps).toEqual([
      {
        op: 'markup-to-pdf',
        width: 595.28,
        height: 419.53,
        margin: 56.7,
        markdown: { extended: false, contents: true, lineNumbers: false, size: 12.5 },
      },
    ]);
    expect(t.kept!(plan.steps)).toEqual(v);
    expect(t.kept!([{ op: 'markup-to-pdf', width: 1, height: 1, margin: 0 }])).toBeNull();
    expect(t.kept!([])).toBeNull();
    const picture = { name: 'a.png', handle: 'h' } as OpenedFile;
    expect(t.build(v, [], [picture]).steps[0]).toMatchObject({ files: [1] });
  });
  it('makes every format of Markdown from the same settings, and finds them again in a recipe', () => {
    const t = toolById('markdown-to-pdf');
    if (t?.view !== 'form') throw new Error('not a form');
    const v = {
      ...start(t.fields),
      template: 'report',
      paper: 'custom',
      width: 400,
      height: 300,
      sides: true,
      top: 10,
      right: 20,
      bottom: 30,
      left: 40,
      font: 'Liberation Serif',
      leading: 1.6,
      cover: true,
      depth: 2,
      header: '{title}||{page}',
      newPage: '1',
      backgrounds: false,
      code: 'grey',
      wide: 'divide',
      smallest: 6,
    };
    const field = t.fields.find((f) => f.key === 'to');
    if (field?.type !== 'select') throw new Error('no formats');
    for (const [to] of field.options) {
      const now = { ...v, to, dpi: ['png', 'jpeg'].includes(to) ? 120 : 200 },
        steps = t.build(now, []).steps;
      expect(steps[0]).toMatchObject({ width: 400, height: 300, markdown: { design: { margins: [10, 20, 30, 40], depth: 2 } } });
      expect(t.kept!(steps), to).toEqual(now);
      expect(problems(t.fields, now)).toEqual({});
    }
    expect(note({ code: 'html-no-pages', detail: '' })).toMatch(/left out$/);
    expect(t.build({ ...v, to: 'png' }, []).steps.map((o) => o.op)).toEqual(['markup-to-pdf', 'render-pages']);
    expect(t.build({ ...v, to: 'docx' }, []).steps[0]).toMatchObject({ op: 'publish-markdown', format: 'docx' });
  });
  it('sends own quality settings for a PDF only when they were chosen', () => {
    const t = tools.find((x) => x.id === 'compress-pdf')!;
    if (t.view !== 'form') throw new Error('not a form');
    const v = start(t.fields);
    expect(t.build(v, []).steps[0]).toEqual({ op: 'compress-pdf', preset: 'screen' });
    Object.assign(v, { preset: 'screen', dpi: 200, quality: 80, limit: 500_000 });
    expect(t.build(v, []).steps[0]).toEqual({
      op: 'compress-pdf',
      preset: 'screen',
      maxBytes: 500_000,
      dpi: 200,
      quality: 80,
    });
  });
  it('has unique tools whose first settings are complete or explained', () => {
    expect(new Set(tools.map((t) => t.id)).size).toBe(tools.length);
    for (const t of tools)
      if (t.view === 'form') {
        const v = start(t.fields),
          p = problems(t.fields, v);
        if (!Object.keys(p).length && !t.min) {
          const plan = t.build(v, []);
          expect(plan.steps.length, t.id).toBeGreaterThan(0);
          expect(plan.pattern).not.toMatch(/quirehut/i);
          for (const s of plan.steps) expect(say(s).length).toBeGreaterThan(3);
        }
      }
  });
  it('explains missing values', () => {
    const t = toolById('protect');
    if (t?.view === 'form') expect(Object.keys(problems(t.fields, start(t.fields))).length).toBeGreaterThan(0);
  });
});

describe('messages', () => {
  it('reads pixel replies', () => {
    const warn = new TextEncoder().encode('[]'),
      b = new Uint8Array(20 + 2 + 4),
      v = new DataView(b.buffer);
    [1, 1, 10, 20, 2].forEach((n, i) => v.setUint32(i * 4, n, true));
    b.set(warn, 20);
    b.set([1, 2, 3, 255], 22);
    const p = unpack(b.buffer);
    expect([p.width, p.height, p.full, [...p.data]]).toEqual([1, 1, [10, 20], [1, 2, 3, 255]]);
  });
  it('always gives a next step', () => {
    expect(asError(new Error('x'))).toEqual({ code: 'workerCrashed' });
    expect(explain({ code: 'diskFull' }).next).not.toBe('');
    const old = explain({ code: 'unsupportedFormat', what: 'the old .doc format; save the file as .docx first' });
    expect(old.next).toContain('save it as .docx');
    expect(note({ code: 'office-left-out', detail: 'charts (2)' })).toContain('charts (2)');
    expect(note({ code: 'letters-missing', detail: 'ᚠ' })).toContain('ᚠ');
    expect(explain({ code: 'sizeUnreachable', maxBytes: 1, smallestBytes: 51_000, width: 1, height: 1 }).title).toContain(
      '51 KB',
    );
  });
});

describe('photographed pages', () => {
  const q = [
    { x: 0.2, y: 0.1 },
    { x: 0.8, y: 0.2 },
    { x: 0.9, y: 0.9 },
    { x: 0.1, y: 0.8 },
  ];
  const near = (a: typeof q, b: typeof q) =>
    a.forEach((p, i) => {
      expect(p.x).toBeCloseTo(b[i]!.x);
      expect(p.y).toBeCloseTo(b[i]!.y);
    });
  it('keeps corners in order through every turn and mirror', () => {
    for (const f of Object.values(turnedSheet)) expect(simple(f(q))).toBe(true);
    near(turnedSheet.left(turnedSheet.right(q)), q);
    near(turnedSheet.h(turnedSheet.h(q)), q);
    near(turnedSheet.right(turnedSheet.right(q)), turnedSheet.h(turnedSheet.v(q)));
  });
  it('swaps the size after a quarter turn', () => {
    const s = { ...fresh('jpeg', false), sheet: q },
      [w, h] = flat(1500, 2000, s);
    expect(flat(1500, 2000, { ...s, turn: 90, sheet: turnedSheet.right(q) })).toEqual([h, w]);
    expect(operations(s)[1]).toEqual({ op: 'straighten-page', corners: q });
  });
  it('refuses crossed corners', () => {
    expect(simple([q[0]!, q[2]!, q[1]!, q[3]!])).toBe(false);
  });
});

describe('text with looks', () => {
  const span = (from: number, to: number, bold = false) => ({
    from,
    to,
    font: 'Serif',
    size: 12,
    colour: '#000000',
    bold,
    italic: false,
    underline: false,
    strike: false,
    spacing: 0,
    words: 0,
    stretch: 100,
    script: 'normal' as const,
  });
  const spans = [span(0, 6), span(6, 10, true), span(10, 14)],
    text = 'Hello bold end';
  it('changes only the chosen part', () => {
    const p = restyle(split(text, spans), 8, 12, { italic: true }, spans);
    expect(joined(p)).toBe(text);
    expect(changes(p, spans)).toEqual([
      { from: 8, to: 10, italic: true },
      { from: 10, to: 12, italic: true },
    ]);
  });
  it('sees going back as no change', () => {
    const p = restyle(restyle(split(text, spans), 0, 14, { bold: true }, spans), 0, 14, { bold: false }, spans);
    expect(changes(p, spans)).toEqual([{ from: 6, to: 10, bold: false }]);
    expect(changes(restyle(p, 6, 10, { bold: true }, spans), spans)).toEqual([]);
  });
  it('counts characters the way the engine does', () => {
    const s = [span(0, 4)];
    expect(changes(restyle(split('a😀b', s), 3, 4, { size: 20 }, s), s)).toEqual([{ from: 3, to: 4, size: 20 }]);
  });
  it('says what new letters look like', () => {
    const p = splice(split(text, spans), 8, 8, [typedPiece(split(text, spans), 8, 8, 'xx')]);
    expect(joined(p)).toBe('Hello boxxld end');
    expect(changes(p, spans)).toEqual([{ from: 8, to: 10, like: 6 }]);
  });
});

describe('typing on laid-out lines', () => {
  it('offers the rest of a sentence first when text goes on, and no heading before the text', () => {
    const block = (index: number, text: string, y: number, size = 11) =>
      ({
        index,
        text,
        area: { x: 60, y, w: 400, h: 20 },
        angle: 0,
        blocked: '',
        spans: [{ font: 'Serif', size, colour: '#000000', bold: false, italic: false }],
      }) as unknown as Parameters<typeof places>[0];
    const mine = block(4, 'The lamps', 700),
      there = [
        block(2, 'A new section.', 300),
        block(1, 'were paid for by the fund for storms.', 90),
        block(0, 'Minutes', 40, 8),
      ];
    expect(places(mine, there).map((p) => [p.label, p.to.block, p.to.join])).toEqual([
      ['Joined with “were paid for by the fun…”', 1, true],
      ['Above “were paid for by the fun…”', 1, false],
      ['Above “A new section.”', 2, false],
      ['Joined with “A new section.”', 2, true],
      ['Above “Minutes”', 0, false],
    ]);
    const heading = block(5, 'Lamps', 60, 18);
    expect(places(mine, [...there, heading])[0]!.to).toEqual({ block: 5, old: 'Lamps', join: false });
    expect(places(mine, [])).toEqual([{ label: 'At the top', to: { block: null, old: '', join: false } }]);
  });
  const chars = (n: number) => Array.from({ length: n }, (_, k) => [k * 10, k * 10 + 10] as [number, number]);
  const text = 'Hello\nworld',
    lines = [
      { from: 0, to: 6, x: 100, y: 50, up: 9, down: 3, chars: chars(6) },
      { from: 6, to: 11, x: 100, y: 70, up: 9, down: 3, chars: chars(5) },
    ];
  it('finds the character under the pointer, also on turned text', () => {
    expect(hit(lines, 0, 121, 48, text)).toBe(2);
    expect(hit(lines, 0, 126, 72, text)).toBe(9);
    expect(hit(lines, 0, 900, 50, text)).toBe(5);
    const turned = [{ ...lines[0]! }];
    expect(hit(turned, 90, 103, 71, text)).toBe(2);
  });
  it('moves up and down in a straight line', () => {
    expect(vertical(lines, 0, 3, 1, null, text)).toEqual({ at: 9, goal: 30 });
    expect(vertical(lines, 0, 9, -1, 30, text)).toEqual({ at: 3, goal: 30 });
    expect(vertical(lines, 0, 9, 1, null, text).at).toBe(11);
  });
  it('covers a selection line by line', () => {
    expect(covered(lines, 3, 8)).toEqual([
      { line: 0, a: 30, b: 60 },
      { line: 1, a: 0, b: 20 },
    ]);
  });
  it('sees what was typed', () => {
    expect(difference('aaa', 'aaaa', 2)).toEqual({ from: 1, to: 1, text: 'a' });
    expect(difference('hello', 'hexlo', 3)).toEqual({ from: 2, to: 3, text: 'x' });
    expect(difference('hello', 'heo', 2)).toEqual({ from: 2, to: 4, text: '' });
  });
  it('keeps looks of text pasted from elsewhere', () => {
    expect(fromHtml('<p>One <b>two</b></p><p style="color:rgb(255, 0, 0)">three</p>')).toEqual([
      { text: 'One ', set: {} },
      { text: 'two', set: { bold: true } },
      { text: '\n', set: {} },
      { text: 'three', set: { colour: '#ff0000' } },
    ]);
  });
  it('selects whole words in any script', () => {
    expect(wordAround('ação, é', 1)).toEqual([0, 4]);
  });
});

describe('things on a page', () => {
  const box = (x: number, y: number, w = 10, h = 10) => ({ x, y, w, h }),
    ref = (index: number, a: ReturnType<typeof box>) => ({ kind: 'shape' as const, index, area: a });
  it('follows them through a change', () => {
    const before = [ref(0, box(0, 0)), ref(1, box(20, 0))],
      from = union(before.map((b) => b.area));
    // A quarter turn puts the left one on top.
    const now = [ref(4, box(10, 10)), ref(5, box(10, -10)), ref(6, box(90, 90))];
    expect(follow(before, now, { from, to: from, angle: 90 }).map((f) => f.index)).toEqual([5, 4]);
    expect(follow(before, [ref(9, box(0, 0)), ref(10, box(0, 0))], { from, to: from }).map((f) => f.index)).toEqual([10]);
  });
  it('knows what lies inside a dragged box', () => {
    expect(inside(box(1, 1), box(0, 0, 20, 20))).toBe(true);
    expect(inside(box(15, 1), box(0, 0, 20, 20))).toBe(false);
  });
});

describe('arranging', () => {
  const a = { x: 10, y: 10, w: 20, h: 10 },
    b = { x: 50, y: 40, w: 40, h: 20 },
    c = { x: 200, y: 90, w: 20, h: 30 };
  it('lines things up with each other or with the page', () => {
    expect(aligned([a, b], 'left').map((r) => r.x)).toEqual([10, 10]);
    expect(aligned([a, b], 'right').map((r) => r.x)).toEqual([70, 50]);
    expect(aligned([a, b], 'middle').map((r) => r.y)).toEqual([30, 25]);
    expect(aligned([a], 'centre', { x: 0, y: 0, w: 100, h: 100 })[0]).toEqual({ ...a, x: 40 });
  });
  it('spreads with equal gaps and keeps the outer two', () => {
    const r = spread([c, a, b], 'x');
    expect(r[0]).toEqual(c);
    expect(r[1]).toEqual(a);
    expect(r[2]!.x - 30).toBeCloseTo(200 - (r[2]!.x + 40));
  });
  it('snaps the nearest edge or middle and says where', () => {
    const to = magnets([b], 300, 300);
    const r = snap({ ...a, x: 48, y: 200 }, to, 4);
    expect(r.area.x).toBe(50);
    expect(r.area.y).toBe(200);
    expect(r.guides).toEqual([{ axis: 'x', at: 50 }]);
    // Resizing moves only the edge being dragged.
    const s = snap({ x: 10, y: 10, w: 38, h: 100 }, to, 4, { l: false, r: true, t: false, b: false });
    expect(s.area).toEqual({ x: 10, y: 10, w: 40, h: 100 });
    expect(snap({ ...a, x: 100 }, to, 4).guides).toEqual([]);
  });
  it('knows a thing by any place it has had', () => {
    const k = { kind: 'text' as const, areas: [a, b] };
    expect(matches(k, { kind: 'text', index: 4, area: { ...b, x: 50.2 } })).toBe(true);
    expect(matches(k, { kind: 'picture', index: 4, area: b })).toBe(false);
    expect(matches(k, { kind: 'text', index: 4, area: c })).toBe(false);
  });
});

it('passes PDF quality controls through target searches and requires reconstruction consent', () => {
  const t = toolById('compress-pdf');
  if (t?.view !== 'form') throw Error('missing compression tool');
  const v = { ...start(t.fields), preset: 'target', dpi: 110, quality: 64, limit: 500000 };
  expect(t.build(v, []).steps[0]).toMatchObject({ preset: 'screen', maxBytes: 500000, dpi: 110, quality: 64 });
  expect(problems(t.fields, { ...v, limit: null })).toHaveProperty('limit');
  expect(problems(t.fields, { ...v, preset: 'reconstruct' })).toHaveProperty('approve');
  expect(byteLimit(1.25, 'GB')).toBe(1250000000);
});

describe('what a person is told', () => {
  it('never leaves a bare number or size without saying what it counts', () => {
    const said = (code: string, detail: string) => note({ code, detail });
    expect(said('blank-pages-added', '1')).toBe('1 empty page added to fill the last sheet');
    expect(said('broken-links', '2')).toContain('2 links or bookmarks removed');
    expect(said('upscaled', '150%')).toContain('Enlarged to 150%');
    expect(said('already-that-size', '800 × 600')).toContain('wasn’t resized');
    expect(said('calculations-not-run', 'total')).toContain('needs a script: total');
  });

  it('names what a repair and an unfinished conversion left out', () => {
    expect(note({ code: 'repaired', detail: '2 pages were recovered' })).toBe('2 pages were recovered');
    expect(note({ code: 'formulas-empty', detail: '“Budget” D2' })).toContain('Cells left empty: “Budget” D2');
    const lost = explain({ code: 'damaged', detail: 'nothing could be recovered: no complete page is left in the file' });
    expect(lost.title).toBe('Nothing could be recovered from this file');
    expect(lost.next).not.toContain('Repair');
  });
});

describe('catalogue settings', () => {
  for (const tool of tools) {
    if (tool.view !== 'form') continue;
    it(`validates each setting for ${tool.name}`, () => {
      const initial = start(tool.fields);
      expect(tool.button).toBeTruthy();
      for (const field of tool.fields) {
        const { key } = field;
        const problem = (value: string | number) => problems([{ ...field, when: undefined }], { ...initial, [key]: value })[key];
        if (field.type === 'select' || field.type === 'choice') {
          const values = field.options.map(([value]) => value);
          expect(values).toContain(field.value);
          expect(new Set(values).size).toBe(values.length);
          for (const [value, label] of field.options) {
            expect(label.trim()).not.toBe('');
            expect(problem(value), key).toBeUndefined();
          }
          expect(problem('invalid-choice'), key).toBeTruthy();
        }
        if (field.type === 'number' || field.type === 'length') {
          expect(problem(Number.NaN), key).toBeTruthy();
          expect(problem(' '), key).toBeTruthy();
          if (field.min !== undefined) expect(problem(field.min - 1), key).toBeTruthy();
          if (field.max !== undefined) expect(problem(field.max + 1), key).toBeTruthy();
          if (field.type === 'number' && !field.decimal) expect(problem(1.25), key).toBeTruthy();
        }
      }
    });
  }
});
