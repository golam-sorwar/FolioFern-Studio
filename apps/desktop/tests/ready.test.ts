import { describe, expect, it } from 'vitest';
import type { Verdict } from '@/bindings/Verdict';
import { fromNeeds, needFields, parseRatio, summarise, toNeeds } from '@/lib/ready';
import { start } from '@/lib/tools';

const first = () => start(needFields);
describe('requirements for an upload', () => {
  it('keeps a file strictly below a limit when asked', () => {
    expect(toNeeds({ ...first(), limit: 200_000 }).maxBytes).toBe(200_000);
    expect(toNeeds({ ...first(), limit: 200_000, below: true }).maxBytes).toBe(199_999);
  });
  it('asks only for what the form shows', () => {
    const image = toNeeds({ ...first(), limit: null, minQuality: 60, longest: 900, languages: ['eng'] });
    expect([image.minQuality, image.longest, image.languages, image.minDpi]).toEqual([undefined, undefined, [], undefined]);
    const pdf = toNeeds({ ...first(), kind: 'pdf', limit: 4_000_000, languages: ['eng', 'ben'] });
    expect([pdf.width, pdf.maxBytes, pdf.languages, pdf.minDpi]).toEqual([undefined, 4_000_000, ['eng', 'ben'], 150]);
  });
  it('shows a saved preset in the form again', () => {
    for (const v of [
      { ...first(), limit: 199_999, minQuality: 50, fill: true, review: 'The face is centred\nEyes open', ppi: 300 },
      { ...first(), size: 'ratio', ratio: '35:45', metadata: 'keep-date' },
      { ...first(), kind: 'pdf', paper: 'letter', limit: 4e6, split: true, languages: ['eng'], maxPages: 12 },
      { ...first(), size: 'none', format: 'png' },
    ]) {
      const n = toNeeds(v);
      expect(toNeeds(fromNeeds(n, 'x'))).toEqual(n);
    }
    expect(parseRatio('4 x 3')).toEqual([4, 3]);
    expect(parseRatio('four')).toBeNull();
  });
  it('counts the worst result of all files', () => {
    const v = (state: Verdict['state'], found = ''): Verdict => ({ check: 'bytes', state, wanted: 'at most 200 KB', found });
    const lines = summarise([
      { name: 'a.jpg', verdicts: [v('passed')] },
      { name: 'b.jpg', verdicts: [v('failed', '210 KB')] },
      { name: 'c.jpg', verdicts: [{ check: 'person', state: 'review', wanted: 'Eyes open', found: '' }] },
    ]);
    expect(lines.map((l) => [l.check, l.state, l.files])).toEqual([
      ['bytes', 'failed', ['b.jpg']],
      ['person', 'review', ['c.jpg']],
    ]);
  });
});
