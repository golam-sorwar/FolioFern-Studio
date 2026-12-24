import inventory from './fixtures/tool-inventory.json';
import { carriedFile, decideOpen, directAction, familyOf, FRESH_HOME, keepDraft, KEPT_HOME, signAllowed } from '@/lib/navigate';
import { previewMatches } from '@/lib/local_ops';
import { findTools, groups, homeTools, tools } from '@/lib/tools';
import { describe, expect, it } from 'vitest';

const pdf = { id: 'doc-1', handle: 'h1', type: 'pdf' };
const other = { id: 'doc-2', handle: 'h2', type: 'pdf' };
const image = { id: 'img-1', handle: 'h3', type: 'image' };

describe('tool inventory', () => {
  it('keeps every tool, group, name and mode from the baseline', () => {
    expect(groups).toEqual(inventory.groups);
    expect(tools.map((t) => t.id).sort()).toEqual(inventory.tools.map((t) => t.id).sort());
    const byId = new Map(tools.map((t) => [t.id, t]));
    for (const old of inventory.tools) {
      const now = byId.get(old.id);
      expect(now?.name, old.id).toBe(old.name);
      expect(now?.group, old.id).toBe(old.group);
      expect(now?.view, old.id).toBe(old.view);
      expect(now?.aliases.includes(old.aliases), old.id).toBe(true);
      const mode = now?.view === 'document' ? now.mode : now?.view === 'image' ? now.panel : '';
      expect(mode, old.id).toBe(old.mode);
      expect(findTools(old.name)[0]?.id, old.id).toBe(old.id);
    }
  });
});

describe('where a tool opens', () => {
  const edit = { view: 'document', mode: 'edit', kinds: ['pdf'] };
  const base = {
    active: { kind: 'home', id: 'home' },
    origin: null,
    offerCurrent: false,
    documents: [pdf, other],
    files: [] as { handle: string }[],
    held: false,
  };

  it('switches the active PDF instead of asking for a file', () => {
    expect(decideOpen(edit, { ...base, active: { kind: 'document', id: pdf.id, handle: pdf.handle, type: 'pdf' } })).toEqual({
      do: 'switch',
      tabId: pdf.id,
      mode: 'edit',
    });
  });

  it('uses the named document on Home, and the chosen handle when two files share nothing else', () => {
    expect(decideOpen(edit, { ...base, origin: pdf, offerCurrent: true })).toEqual({ do: 'switch', tabId: pdf.id, mode: 'edit' });
    expect(decideOpen(edit, { ...base, files: [{ handle: other.handle }] })).toEqual({
      do: 'switch',
      tabId: other.id,
      mode: 'edit',
    });
    expect(decideOpen(edit, { ...base, files: [{ handle: 'missing' }] })).toEqual({ do: 'open-files', mode: 'edit' });
  });

  it('asks once when nothing is open, and stays put while a question is up', () => {
    expect(decideOpen(edit, { ...base, documents: [] })).toEqual({ do: 'pick' });
    expect(
      decideOpen(edit, { ...base, held: true, active: { kind: 'document', id: pdf.id, handle: pdf.handle, type: 'pdf' } }),
    ).toEqual({ do: 'stay' });
  });

  it('offers the current PDF to a form and does not treat an image as that PDF', () => {
    expect(decideOpen({ view: 'form', kinds: ['pdf'] }, { ...base, origin: pdf, offerCurrent: true })).toEqual({
      do: 'tool',
      filesFrom: pdf.id,
    });
    expect(
      decideOpen(edit, { ...base, active: { kind: 'document', id: image.id, handle: image.handle, type: 'image' } }),
    ).toEqual({
      do: 'pick',
    });
    expect(
      decideOpen(
        { view: 'image', panel: 'crop', kinds: ['image'] },
        { ...base, active: { kind: 'document', id: image.id, handle: image.handle, type: 'image' } },
      ),
    ).toEqual({ do: 'switch', tabId: image.id, mode: 'crop' });
  });

  it('sends compare folders and a QR search to the workspace panel', () => {
    expect(directAction('compare folders')).toEqual({ tool: 'files', values: { section: 'compare-folders' } });
    expect(directAction('Compare documents')).toBeNull();
    expect(directAction('qr code')?.values.utility).toBe('codes');
    expect(findTools('Fill & Sign')[0]?.id).toBe('fill-form');
    expect(findTools('sign')[0]?.id).toBe('sign');
  });

  it('keeps the old Home order unless the profile is new, without repeating a favourite', () => {
    expect(KEPT_HOME[0]).toBe('edit-pdf');
    expect(homeTools(['edit-pdf'], 'kept').popular.map((t) => t.id)).not.toContain('edit-pdf');
    expect(homeTools([], 'fresh').popular.map((t) => t.id)).toEqual([...FRESH_HOME]);
    expect(homeTools([], 'kept').popular.map((t) => t.id)).toEqual([...KEPT_HOME]);
  });

  it('adds a display family without taking a tool out of its group', () => {
    expect(familyOf('files', 'Automate')).toBe('Files');
    expect(familyOf('edit-pdf', 'Edit PDF')).toBe('PDF');
    expect(tools.find((t) => t.id === 'files')?.group).toBe('Automate');
  });

  it('carries the open session and refuses a signature after the document changes', () => {
    expect(carriedFile({ handle: 'live', name: 'a.pdf', bytes: 24, info: null })).toMatchObject({
      handle: 'live',
      revision: '',
      bytes: 24,
    });
    expect(signAllowed({ confirmed: false, accepted: null, current: 1, closed: false })).toMatch(/confirm/i);
    expect(signAllowed({ confirmed: true, accepted: 1, current: 2, closed: false })).toMatch(/changed/i);
    expect(signAllowed({ confirmed: true, accepted: 1, current: null, closed: true })).toMatch(/closed/i);
    expect(signAllowed({ confirmed: true, accepted: 2, current: 2, closed: false })).toBe('');
    expect(keepDraft(['draft'], ['other'])).toEqual(['draft']);
    expect(keepDraft([], ['other'])).toEqual(['other']);
    const rule = { kind: 'prefix' as const, text: 'a' };
    expect(previewMatches(JSON.stringify(rule), rule)).toBe(true);
    expect(previewMatches(JSON.stringify(rule), { kind: 'prefix', text: 'b' })).toBe(false);
    expect(previewMatches('', rule)).toBe(false);
  });
});
