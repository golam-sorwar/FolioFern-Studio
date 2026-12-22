import { beforeEach, describe, expect, it } from 'vitest';
import type { Component } from '@/bindings/Component';
import { components, route, stateOf, tongues, usable } from '@/lib/components';
import { explain, note } from '@/lib/format';
import { problems, start as first, toolById } from '@/lib/tools';

const made = (id: string, name: string): Component => ({
  id,
  kind: 'translate',
  name,
  licence: 'MPL-2.0',
  source: '',
  memory: 90,
  files: [{ name: 'model.bin', bytes: 5, sha256: '' }],
});
beforeEach(() => {
  components.value = {
    known: [made('en-de', 'English to German'), made('bn-en', 'Bengali to English'), made('de-en', 'German to English')],
    installed: [
      { id: 'en-de', ours: true, problem: 'changed' },
      { id: 'bn-en', ours: true, problem: '' },
    ],
  };
});
const steps = (id: string, change: object) => {
  const t = toolById(id);
  if (t?.view !== 'form') throw new Error(id);
  return t.build({ ...first(t.fields), ...change }, []);
};

describe('local models', () => {
  it('leads from one language to another, by way of English where needed', () => {
    expect(tongues.value.map((t) => t.name)).toEqual(['Bengali', 'English', 'German']);
    expect(route('en', 'de')).toEqual(['en-de']);
    expect(route('bn', 'de')).toEqual(['bn-en', 'en-de']);
    expect(route('de', 'bn')).toBeNull();
    expect(route('en', 'en')).toBeNull();
  });
  it('never offers a model that was found damaged', () => {
    expect([stateOf('en-de'), stateOf('bn-en'), stateOf('de-en')]).toEqual(['problem', 'ready', 'missing']);
    expect(usable()).toEqual(['bn', 'en']);
  });
  it('builds the operations', () => {
    expect(steps('translate', { pair: ['bn', 'de'], format: 'markdown' })).toEqual({
      steps: [{ op: 'translate', from: 'bn', to: 'de', format: 'markdown' }],
      pattern: '{stem}-de.{ext}',
    });
    expect(steps('ask-pdf', { question: 'Why?' }).steps).toEqual([{ op: 'find-passages', question: 'Why?', count: 5 }]);
    expect(steps('restore', { scale: '4' }).steps[0]).toEqual({ op: 'restore', scale: 4, gentle: false });
    expect(steps('key-sentences', { parts: true }).steps[0]).toMatchObject({ byPart: true });
  });
  it('asks for two different languages', () => {
    const t = toolById('translate');
    if (t?.view !== 'form') throw new Error('no form');
    expect(problems(t.fields, { ...first(t.fields), pair: ['de', 'de'] })).toHaveProperty('pair');
  });
  it('says what is missing and what needs a look', () => {
    expect(explain({ code: 'packMissing', pack: 'translate-en-de' }).title).toContain('translation model en to de');
    expect(note({ code: 'numbers-differ', detail: '2 sentences on page 1' })).toBe('Numbers differ in 2 sentences on page 1');
  });
});
