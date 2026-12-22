import { describe, expect, it } from 'vitest';
import type { HiddenItem } from '@/bindings/HiddenItem';
import { note } from '@/lib/format';
import { always, parts, suggested, whereabouts } from '@/lib/sharing';
import { findTools, toolById } from '@/lib/tools';

const item = (part: HiddenItem['part'], more: Partial<HiddenItem> = {}): HiddenItem => ({
  part,
  count: 1,
  examples: [],
  pages: [],
  removable: true,
  ...more,
});
describe('cleaning before sharing', () => {
  it('leaves what people use until they ask, and never offers what it cannot do', () => {
    const found = [
      item('comments'),
      item('forms'),
      item('links'),
      item('hidden-text'),
      item('hidden-layers'),
      item('covered', { removable: false }),
    ];
    expect(suggested(found)).toEqual(['comments', 'hidden-layers']);
    expect(always.every((p) => p in parts)).toBe(true);
  });
  it('says where things are', () => {
    expect(whereabouts(item('comments', { count: 3, pages: [0, 1, 4], examples: ['Note'] }))).toBe(
      '3 found · pages 1-2, 5 · Note',
    );
    expect(whereabouts(item('details'))).toBe('');
  });
  it('names what a finished copy still holds', () => {
    expect(note({ code: 'still-inside', detail: 'forms, hidden-text' })).toBe('Still inside: form fields, invisible text');
  });
  it('is found by its old name', () => {
    expect(findTools('remove hidden data')[0]?.id).toBe('sanitise');
    expect(toolById('find-redact')?.view).toBe('page');
  });
});
