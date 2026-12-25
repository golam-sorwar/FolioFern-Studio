import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { MarkdownAsk } from '@/bindings/MarkdownAsk';
import type { MarkdownOpened } from '@/bindings/MarkdownOpened';
import type { MdStep } from '@/bindings/MdStep';
import { Desk } from '@/lib/markdown/desk';
import { put } from '@/lib/markdown/text';

/** What the engine was asked, with the way to answer it. */
const asked: { ask: MarkdownAsk; answer: (r: unknown) => void }[] = [];
vi.mock('@/lib/bridge', () => ({
  call: (_: string, { ask }: { ask: MarkdownAsk }) => new Promise((answer) => asked.push({ ask, answer })),
}));
vi.mock('@/lib/store', () => ({ report: vi.fn(), settings: {} }));

const state = { version: 1, guessed: false, undo: false, redo: false };
const desk = (text = '') =>
  new Desk({
    session: 's',
    name: 'a.md',
    folder: null,
    saved: true,
    text,
    frame: { parts: [], headings: [], diagnostics: [], meta: [], state },
  } as unknown as MarkdownOpened);
const patch = {
  answer: { type: 'patch', data: [{ from: 0, gone: 0, by: 0, parts: [], pieces: [], redraw: [], meta: [], state }, null] },
  saved: false,
};
const saved = { state: 'saved', name: 'a.md', folder: null };
const steps = (n: number): MdStep[] => {
  const a = asked[n]!.ask;
  return a.act === 'wish' && a.wish.ask === 'steps' ? a.wish.steps : [];
};
const words = (n: number) => steps(n).map((s) => (s.step === 'change' ? s.change.edits[0]!.text : s.step));
const write = (d: Desk, s: string) => {
  for (const c of s) d.edit(put(d.lines.length, d.lines.length, c), 'typed');
};
const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms);

describe('a document that is written while the engine works', () => {
  beforeEach(() => {
    asked.length = 0;
    vi.useFakeTimers();
  });
  it('is saved before letters that were written after the command', async () => {
    const d = desk();
    write(d, 'a');
    await pass(1);
    write(d, 'b');
    const done = d.save();
    write(d, 'c');
    asked[0]!.answer(patch);
    await pass(1);
    expect(words(1)).toEqual(['b', 'c']);
    write(d, 'd');
    asked[1]!.answer(patch);
    await pass(1);
    expect(asked[2]!.ask.act).toBe('save');
    expect(asked).toHaveLength(3);
    asked[2]!.answer(saved);
    expect((await done).state).toBe('saved');
    expect(d.saved.value).toBe(false);
    await pass(1);
    expect(words(3)).toEqual(['d']);
  });
  it('is saved at once when the engine has everything', async () => {
    const d = desk();
    void d.save();
    expect(asked[0]!.ask.act).toBe('save');
  });
  it('keeps ordinary typing in words through undo and redo even when the preview falls behind', async () => {
    const d = desk();
    write(d, '# Notes\n\n');
    await pass(500);
    write(d, 'Hello *there* world');
    asked[0]!.answer(patch);
    await pass(1);
    expect(steps(1).filter((s) => s.step === 'change' && !s.joined)).toHaveLength(3);
    await d.undo();
    expect(d.lines.all()).toBe('# Notes\n\nHello *there* ');
    await d.undo();
    expect(d.lines.all()).toBe('# Notes\n\nHello ');
    await d.redo();
    await d.redo();
    expect(d.lines.all()).toBe('# Notes\n\nHello *there* world');
  });
  it.each([
    ['many lines', '\n'.repeat(3000)],
    ['one long line', 'x'.repeat(200_001)],
  ])('makes one step of words that wait for a slow answer in a large document with %s', async (_, prefix) => {
    const d = desk(prefix),
      single = () => steps(asked.length - 1).filter((s) => s.step === 'change' && !s.joined).length;
    write(d, 'a');
    await pass(1);
    write(d, ' few quick words');
    asked[0]!.answer(patch);
    await pass(1);
    expect(single(), 'a quick answer keeps every word apart').toBe(3);
    await pass(500);
    write(d, ' more');
    write(d, ' and more of them');
    asked[1]!.answer(patch);
    await pass(1);
    expect(single(), 'all of it goes on with the last word').toBe(0);
    await d.undo();
    expect(d.lines.all()).toBe(prefix + 'a few quick ');
  });
});
