import { findAnything, searchTools } from '@/lib/search';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string) => Promise.resolve(name === 'history' ? [] : null),
  windowDo: () => Promise.resolve(),
  windowStays: () => Promise.resolve(true),
  listen: () => Promise.resolve(),
}));

import CommandPalette from '@/components/CommandPalette.vue';
import * as store from '@/lib/store';
import { findTools } from '@/lib/tools';
import HomeView from '@/views/HomeView.vue';
import ToolsView from '@/views/ToolsView.vue';

beforeEach(() => {
  store.tabs.splice(1);
  store.activeId.value = 'home';
});

const palette = () => mount(CommandPalette, { global: { stubs: { ModalDialog: { template: '<div><slot /></div>' } } } });

async function searched(query: string) {
  const home = mount(HomeView),
    all = mount(ToolsView),
    quick = palette();
  await home.get('input[type="search"]').setValue(query);
  await all.get('input[type="search"]').setValue(query);
  await quick.get('input').setValue(query);
  await flushPromises();
  return [home.get('#home-results'), all, quick];
}

describe('asking for a tool by what it does to a PDF', () => {
  for (const [query, name] of [
    ['sign pdf', 'Sign with a certificate'],
    ['rotate pdf', 'Rotate pages'],
  ] as const)
    it(`finds “${name}” for “${query}” in every search box`, async () => {
      for (const where of await searched(query)) {
        expect(where.text()).toContain(name);
        expect(where.text()).not.toContain('isn’t something this box understands');
      }
    });

  it('keeps the plain word “sign” for certificate signing', () => {
    expect(findTools('sign')[0]?.id).toBe('sign');
    expect(findTools('sign pdf')[0]?.id).toBe('sign');
    expect(findTools('rotate pdf')[0]?.id).toBe('rotate-pdf');
  });

  it('matches the kind of file for other verbs too', () => {
    for (const [query, id] of [
      ['unlock pdf', 'unlock'],
      ['crop pdfs', 'crop-pdf'],
    ] as const)
      expect(findTools(query).map((t) => t.id)).toContain(id);
  });
});

describe('asking with other everyday words', () => {
  for (const [query, id] of [
    ['add text to pdf', 'add-content'],
    ['convert image', 'convert'],
    ['sql', 'developer-tools'],
    ['timestamp', 'developer-tools'],
    ['color picker', 'capture'],
  ] as const)
    it(`finds something for “${query}”`, () => expect(searchTools(query)[0]?.id).toBe(id));
});

describe('formats in search suggestions', () => {
  it('keeps every full tool name first', () => {
    for (const t of findTools('')) expect(searchTools(t.name)[0]?.id, t.name).toBe(t.id);
  });

  it.each([
    ['csv to pdf', 'sheets-to-pdf'],
    ['PDF to CSV', 'pdf-to-csv'],
    ['turn a JPG into WebP', 'convert'],
    ['convert from PDF to Word', 'pdf-to-word'],
    ['convert from DOCX to PDF', 'office-to-pdf'],
    ['convert from ODS to PDF', 'sheets-to-pdf'],
    ['create a spreadsheet from a PDF', 'pdf-to-excel'],
    ['make a PDF from an Excel workbook', 'sheets-to-pdf'],
    ['from markdown into PDF', 'markdown-to-pdf'],
    ['export slides.pptx as a PDF', 'slides-to-pdf'],
    ['save budget.pdf as CSV', 'pdf-to-csv'],
    ['make HTML from a PDF', 'pdf-to-html'],
    ['convert from plain text to PDF', 'text-to-pdf'],
    ['save chart.png as WebP', 'convert'],
    ['turn posters.pdf into WebP pictures', 'pdf-to-webp'],
    ['make a PDF from TIFF images', 'images-to-pdf'],
    ['get an MP3 from lecture.mov', 'convert-audio'],
    ['convert a video from mp4 to webm', 'convert-video'],
    ['convert an image from png to webp', 'convert'],
    ['convert a PDF to an Excel spreadsheet', 'pdf-to-excel'],
  ])('respects the source and destination in “%s”', (query, id) => {
    expect(searchTools(query)[0]?.id).toBe(id);
  });

  it.each([
    ['shrink studio.photo.PNG', 'compress-image'],
    ['reduce the size of logo.webp', 'compress-image'],
    ['make video.jpg smaller', 'compress-image'],
    ['compress photo.pdf', 'compress-pdf'],
    ['compress live.mp4', 'convert-video'],
    ['resize tile.tif', 'resize-image'],
    ['crop sketch.jpeg', 'crop-image'],
  ])('recognises the file extension in “%s”', (query, id) => {
    const result = findAnything(query);
    expect(result.rows[0]).toMatchObject({ tool: { id } });
    expect(result.rows.some((row) => 'command' in row)).toBe(false);
  });

  it('keeps editing separate from conversion', () => {
    expect(searchTools('remove text from a scanned PDF')[0]?.id).toBe('redact');
    expect(searchTools('add text to report.pdf')[0]?.id).toBe('add-content');
    expect(searchTools('remove background from snapshot.png')[0]?.id).toBe('remove-background');
    expect(searchTools('extract pictures from report.pdf')[0]?.id).toBe('extract-images');
  });

  it('does not suggest a different conversion for an unsupported pair', () => {
    expect(searchTools('PDF to Excel to PDF')).toEqual([]);
    expect(searchTools('PDF to ODS')).toEqual([]);
    expect(searchTools('convert from PDF to mp3')).toEqual([]);
    expect(searchTools('convert from WAV to PDF')).toEqual([]);
    expect(searchTools('convert from PDF to ODS')).toEqual([]);
    expect(searchTools('convert from PNG to HEIC')).toEqual([]);
  });

  it('shows the original command when the user gives a size limit', () => {
    expect(findAnything('convert photos to jpg under 200 KB').rows[0]).toMatchObject({ command: { kind: 'image' } });
  });
});
