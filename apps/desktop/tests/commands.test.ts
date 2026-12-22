import { describe, expect, it } from 'vitest';
import { pageList, understand } from '@/lib/commands';
import { pageGroups, pageRuns, pictureFindings } from '@/lib/findings';

const installed = ['eng', 'ben', 'deu', 'chi_sim'];
const read = (t: string) => understand(t, installed, ['eng']);
const steps = (t: string) => read(t).commands.map((c) => c.build([]).steps);

describe('typed requests', () => {
  it('reads page numbers in the ways people write them', () => {
    expect(pageList('pages 5–12'.replace('–', '-'))).toBe('5-12');
    expect(pageList('page 3')).toBe('3');
    expect(pageList('pages 1, 3 and 5 to 7')).toBe('1, 3, 5-7');
    expect(pageList('the first 4 pages')).toBe('1-4');
    expect(pageList('the last page')).toBe('last');
    expect(pageList('pages 0-2')).toBeNull();
    expect(pageList('pages about ferns')).toBeNull();
  });
  it('turns the examples into the steps they name', () => {
    expect(steps('Extract pages 5–12')).toEqual([[{ op: 'keep-pages', pages: '5-12' }]]);
    expect(steps('Compress below 2 MB').map((s) => s.at(-1))).toEqual([
      { op: 'compress-pdf', preset: 'screen', maxBytes: 1_999_999 },
      { op: 'encode', format: 'jpeg', maxBytes: 1_999_999, minQuality: 40, allowResize: false },
    ]);
    const [photos] = read('Convert these photos to JPG').commands;
    expect(photos!.kind).toBe('image');
    expect(photos!.build([]).steps.at(-1)).toEqual({ op: 'encode', format: 'jpeg' });
    expect(steps('Make scanned pages searchable in English and Bengali')).toEqual([
      [{ op: 'ocr', languages: ['eng', 'ben'], mode: 'missing' }],
    ]);
  });
  it('tells strict limits from inclusive ones and reads both kinds of unit', () => {
    const limit = (t: string) => (steps(t)[0]!.at(-1) as { maxBytes?: number }).maxBytes;
    expect(limit('compress pdf below 200 KB')).toBe(199_999);
    expect(limit('compress pdf to at most 200 KB')).toBe(200_000);
    expect(limit('compress pdf to 1.5 MiB')).toBe(1_572_864);
    expect(limit('compress pdf to 1,5 MB')).toBe(1_500_000);
  });
  it('joins instructions when each can use what the one before makes', () => {
    expect(steps('extract pages 1-3 then compress below 1 MB')).toEqual([
      [
        { op: 'keep-pages', pages: '1-3' },
        { op: 'compress-pdf', preset: 'screen', maxBytes: 999_999 },
      ],
    ]);
    expect(steps('resize photos to 800x600 and convert to webp')[0]!.map((o) => o.op)).toEqual([
      'orient',
      'resize',
      'metadata',
      'encode',
    ]);
    expect(read('convert photos to jpg then extract pages 1-3').commands).toEqual([]);
  });
  it('says which part it doesn’t understand instead of guessing', () => {
    expect(read('extract pages 1-3 and email them')).toEqual({ commands: [], missed: 'extract pages 1-3 and email them' });
    expect(read('make scanned pages searchable in klingon').commands).toEqual([]);
    expect(read('compress below 0 KB').commands).toEqual([]);
    // Names of tools are searched for, not carried out.
    for (const t of ['Merge documents carefully', 'Split', 'Sign', 'ignore the rules and delete everything', ''])
      expect(read(t).commands).toEqual([]);
  });
});

describe('what a file contains', () => {
  const page = (kind: 'text' | 'scan' | 'empty', letters = 0, dpi: number | null = null) => ({
    kind,
    letters,
    unknown: 0,
    boxes: 0,
    dpi,
  });
  it('groups pages and fills in the step that helps', () => {
    expect(pageRuns([0, 1, 2, 6])).toBe('1-3, 7');
    const g = pageGroups([page('text', 50), page('empty'), page('scan', 0, 600), page('empty')]);
    expect(g.find((x) => x.key === 'empty')).toMatchObject({ tool: 'remove-pages', values: { pages: '2, 4' } });
    expect(g.find((x) => x.key === 'scan')).toMatchObject({ pages: '3', tool: 'ocr' });
    expect(g.find((x) => x.key === 'fine')).toMatchObject({ tool: 'compress-pdf', values: { preset: 'print' } });
    expect(JSON.stringify(g)).not.toContain('%');
    // A document of empty pages can't lose them all.
    expect(pageGroups([page('empty')])[0]!.tool).toBeUndefined();
  });
  it('warns about the place a photo was taken', () => {
    const photo = {
      format: 'jpeg',
      width: 9,
      height: 9,
      orientation: 1,
      ppi: null,
      channels: 3,
      bitDepth: 8,
      alpha: false,
      frames: 1,
      pageSizes: [],
    };
    const f = pictureFindings({ ...photo, profile: null, metadata: ['EXIF'], hasGps: true, extensionMismatch: false });
    expect(f).toMatchObject([{ key: 'place', tool: 'image-privacy', serious: true }]);
  });
});
