import { beforeEach, describe, expect, it } from 'vitest';
import type { LanguageModel } from '@/bindings/LanguageModel';
import type { OcrPage } from '@/bindings/OcrPage';
import { explain, note } from '@/lib/format';
import { choices, isReady, languages, offered, readChoice, remembered, search, shelf, writeChoice } from '@/lib/languages';
import { checked, nextUnsure, settle } from '@/lib/review';
import { firstValues, settings } from '@/lib/store';
import { problems, toolById } from '@/lib/tools';

const model = (id: string, name: string, native: string, script: string, tags: string[] = []): LanguageModel => ({
  id,
  kind: 'language',
  name,
  native,
  script,
  rtl: false,
  vertical: false,
  tags,
  files: [],
});
const list = [
  model('eng', 'English', 'English', 'Latin', ['en']),
  model('enm', 'Middle English', '', 'Latin'),
  model('ben', 'Bengali', 'বাংলা', 'Bengali', ['bn', 'Bangla']),
];
beforeEach(() => {
  languages.value = {
    engine: '5.3.4',
    licence: 'Apache-2.0',
    models: list,
    installed: [
      { id: 'eng', tier: 'fast', bytes: 1, version: '', ours: false, neural: true, older: false, problem: '' },
      { id: 'ben', tier: 'fast', bytes: 1, version: '', ours: true, neural: true, older: false, problem: 'damaged' },
    ],
  };
});

describe('recognition languages', () => {
  it('are found by name, own spelling, other names and code', () => {
    for (const q of ['beng', 'বাংলা', 'bangla', 'BN']) expect(search(list, q)[0]?.id, q).toBe('ben');
    expect(search(list, 'english').map((m) => m.id)).toEqual(['eng', 'enm']);
    expect(search(list, 'zz')).toEqual([]);
  });
  it('count as ready only with a working file of the wanted kind', () => {
    expect(isReady('eng')).toBe(true);
    expect(isReady('eng', 'accurate')).toBe(false);
    expect(isReady('ben')).toBe(false);
    expect(list.map(shelf)).toEqual(['ready', 'missing', 'problem']);
  });
  it('stay chosen when their model is missing', () => {
    settings.ocrLanguages = ['enm', 'eng'];
    const t = toolById('ocr');
    expect(t?.view === 'form' && firstValues(t.fields).languages).toEqual(['enm', 'eng']);
    expect(remembered(['a', 'b'], ['b', 'c'], 3)).toEqual(['a', 'b', 'c']);
  });
  it('leave system utility files out, but keep files people added themselves', () => {
    languages.value = {
      ...languages.value!,
      models: [
        ...list.map((m) =>
          m.id === 'eng' ? { ...m, files: [{ tier: 'fast' as const, bytes: 1, sha256: '', neural: true, older: true }] } : m,
        ),
        { ...model('snum', 'snum', '', ''), files: [] },
        { ...model('mine', 'My Model', '', ''), files: [] },
      ],
      installed: [
        ...languages.value!.installed,
        { id: 'snum', tier: 'own', bytes: 1, version: '', ours: false, neural: false, older: true, problem: '' },
        { id: 'mine', tier: 'own', bytes: 1, version: '', ours: true, neural: true, older: false, problem: '' },
      ],
    };
    const byId = (id: string) => languages.value!.models.find((m) => m.id === id)!;
    expect([offered(byId('eng')), offered(byId('snum')), offered(byId('mine'))]).toEqual([true, false, true]);
  });
  it('are named when they are missing', () => {
    expect(explain({ code: 'packMissing', pack: 'ocr-ben (fast)' }).title).toBe(
      'Text recognition for Bengali (fast) isn’t installed',
    );
    expect(explain({ code: 'packMissing', pack: 'ocr' }).title).toContain('engine');
    expect(note({ code: 'ocr-omitted', detail: '3 words could not be added: Thai 3' })).toContain('Thai');
  });
  it('can differ for some pages', () => {
    const t = writeChoice({ pages: '2-3', languages: ['ben', 'eng'], turn: '90' });
    expect(readChoice(t)).toEqual({ pages: '2-3', languages: ['ben', 'eng'], turn: '90' });
    expect(choices([t, '||', '4||180'])).toEqual([
      { pages: '2-3', languages: ['ben', 'eng'], turn: 90 },
      { pages: '4', languages: [], turn: 180 },
    ]);
    const tool = toolById('ocr');
    if (tool?.view !== 'form') throw new Error('no form');
    const v = firstValues(tool.fields);
    expect(problems(tool.fields, { ...v, pages: ['||'] })).toHaveProperty('pages');
    expect(problems(tool.fields, v)).toEqual({});
  });
});

describe('checking recognised words', () => {
  const word = (text: string, confidence: number) => ({
    text,
    confidence,
    area: { x: 0, y: 0, w: 1, h: 1 },
    line: 0,
    block: 0,
    space: true,
  });
  const page: OcrPage = {
    page: 1,
    width: 9,
    height: 9,
    turn: 0,
    script: '',
    languages: ['eng'],
    vertical: false,
    words: [word('sure', 95), word('dout', 30), word('fine', 80), word('~', 5)],
  };
  it('goes through uncertain words in both directions and round the end', () => {
    expect(nextUnsure(page, -1, 1)).toBe(1);
    expect(nextUnsure(page, 1, 1)).toBe(3);
    expect(nextUnsure(page, 3, 1)).toBe(1);
    expect(nextUnsure(page, 1, -1)).toBe(3);
  });
  it('keeps corrections and drops emptied words', () => {
    const p = settle(settle(page, 1, ' doubt '), 3, '');
    expect(nextUnsure(p, -1, 1)).toBe(-1);
    expect(checked([{ ...p, page: 4 }, p]).map((x) => [x.page, x.words.map((w) => w.text)])).toEqual([
      [1, ['sure', 'doubt', 'fine']],
      [4, ['sure', 'doubt', 'fine']],
    ]);
    expect(page.words[1]?.text).toBe('dout');
  });
});
