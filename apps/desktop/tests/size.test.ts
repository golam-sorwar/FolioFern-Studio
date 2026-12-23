import { mount, flushPromises } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';
import type { FfError } from '@/bindings/FfError';
import type { Losses } from '@/bindings/Losses';
import type { SizeItem } from '@/bindings/SizeItem';
import SizeLimit from '@/components/SizeLimit.vue';
import { asked, describeItem, lost, ways, where } from '@/lib/size';
import { start, toolById } from '@/lib/tools';

const tool = () => {
  const t = toolById('compress-pdf');
  if (t?.view !== 'form') throw Error('missing compression tool');
  return t;
};
const missed = (more: object): FfError =>
  ({
    code: 'sizeUnreachable',
    maxBytes: 500_000,
    smallestBytes: 712_345,
    width: 0,
    height: 0,
    quality: 45,
    dpi: 150,
    ...more,
  }) as FfError;

describe('size limits', () => {
  it('offers common sizes and keeps “under” when another one is chosen', async () => {
    const w = mount(SizeLimit, {
      props: {
        modelValue: null,
        label: 'Size limit',
        common: true,
        'onUpdate:modelValue': (v: number | null) => w.setProps({ modelValue: v }),
      },
    });
    const press = async (name: string) => {
      await w
        .findAll('button')
        .find((b) => b.text() === name)!
        .trigger('click');
      await flushPromises();
      return w.props('modelValue');
    };
    expect(w.findAll('.common button').map((b) => b.text())).toEqual(['500 KB', '1 MB', '2 MB', '8 MB', '10 MB', '25 MB']);
    expect(await press('500 KB')).toBe(500_000);
    await w.find('select[aria-label$="at most or under"]').setValue('under');
    expect(w.props('modelValue')).toBe(499_999);
    expect(await press('2 MB')).toBe(1_999_999);
    expect(w.find('[aria-pressed="true"]').text()).toBe('2 MB');
  });

  it('names ways out of a missed limit, from the least loss to the most', () => {
    const v = { ...start(tool().fields), preset: 'target', limit: 500_000 };
    const list = ways(missed({}), v, 3);
    expect(list.map((w) => w.id)).toEqual(['closest', 'less-detail', 'rebuild', 'split']);
    expect(list[0]).toMatchObject({ label: 'Allow 712 KB', values: { limit: 713_000 }, run: true });
    // Rebuilding is only prepared: the loss has to be seen and agreed to first.
    expect(list[2]!.run).toBeUndefined();
    expect(list[2]!.values).toMatchObject({ preset: 'reconstruct', approve: false });
    // Nothing is offered that was already tried.
    expect(ways(missed({ dpi: 72, quality: 30 }), v, 1).map((w) => w.id)).toEqual(['closest', 'rebuild']);
    expect(ways(missed({}), { ...v, preset: 'reconstruct' }, 1).map((w) => w.id)).toEqual(['closest']);
    expect(ways(missed({ dpi: null, quality: null }), { ...v, preset: 'lossless' }, 1).map((w) => w.id)).toEqual([
      'closest',
      'allow-loss',
      'rebuild',
    ]);
    expect(ways({ code: 'cancelled' }, v, 3)).toEqual([]);
  });

  it('recognises text only in pages that were rebuilt', () => {
    const v = { ...start(tool().fields), preset: 'reconstruct', approve: true, recognise: true, languages: ['deu'] };
    expect(tool().build(v, []).steps).toEqual([
      expect.objectContaining({ op: 'compress-pdf', preset: 'reconstruct' }),
      { op: 'ocr', languages: ['deu'], mode: 'missing' },
    ]);
    expect(tool().build({ ...v, preset: 'screen' }, []).steps).toHaveLength(1);
  });
});

describe('what makes a file large', () => {
  const item: SizeItem = {
    kind: 'scan',
    name: '',
    bytes: 1,
    pages: [0, 2],
    shared: 2,
    width: 2480,
    height: 3508,
    dpi: 300,
    reason: 'shrinks',
    after: null,
  };
  it('names parts, their place and that shared ones count once', () => {
    expect(describeItem(item)).toBe('Scanned text, 2480 × 3508 at 300 DPI');
    expect(where(item, 3)).toBe('Shared by pages 1 and 3, counted once');
    expect(where({ ...item, shared: 90 }, 90)).toBe('Shared by 90 pages, counted once');
    expect(where(item, 1)).toBe('');
  });
  it('counts what rebuilding would lose', () => {
    const none: Losses = {
      textPages: 0,
      links: 0,
      fields: 0,
      bookmarks: 0,
      comments: 0,
      attachments: 0,
      layers: 0,
      tagged: false,
      signed: false,
    };
    expect(lost(none)).toEqual([]);
    expect(lost({ ...none, textPages: 1, links: 2, signed: true })).toEqual([
      '1 page with text to search and copy',
      '2 links',
      'The signature',
    ]);
  });
  it('asks about the settings that are used', () => {
    const v = start(tool().fields);
    expect(asked(v)).toEqual({ preset: 'screen', limited: false, dpi: null, quality: null });
    expect(asked({ ...v, preset: 'extreme', limit: 5 })).toEqual({ preset: 'smallest', limited: true, dpi: 60, quality: 32 });
  });
});
