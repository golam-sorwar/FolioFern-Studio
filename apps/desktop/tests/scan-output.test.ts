import { describe, expect, it } from 'vitest';
import {
  alternates,
  capabilitySummary,
  clampSheet,
  convertPlan,
  createWords,
  deviceModel,
  deviceTransport,
  maxSheet,
  nameSummary,
  outputById,
  outputPlan,
  outputs,
  parseProfiles,
  profileList,
  profileName,
  PROFILE_LIMIT,
  quadValid,
  same,
  scanPaper,
  scannerTrouble,
  sourceType,
  splitAt,
  splitPercent,
  steps,
  suspects,
  suspectOf,
  untouched,
  type ScanProfile,
} from '@/lib/scan';

const reading = { languages: ['eng'], profile: 'any' as const };

describe('scan outputs', () => {
  it('offers only formats the worker can make', () => {
    expect(outputs.map((o) => o.id)).toEqual([
      'pdf',
      'searchable-pdf',
      'pdfa',
      'jpeg',
      'png',
      'webp',
      'txt',
      'docx',
      'csv',
      'xlsx',
    ]);
    expect(outputById('pdfa').label).toContain('PDF/A');
  });

  it('makes one PDF for the pages and recognises text only when asked', () => {
    const pdf = outputPlan({
      format: 'pdf',
      pages: 3,
      inputs: ['Scanned page 001.png', 'Scanned page 002.png', 'Scanned page 003.png'],
    });
    expect(pdf.combine).toBe(true);
    expect(pdf.pattern).toBe('Scan.pdf');
    expect(pdf.files).toEqual(['Scan.pdf']);
    expect(pdf.steps[0]).toMatchObject({ op: 'assemble' });
    expect(pdf.steps.some((s) => s.op === 'ocr')).toBe(false);
    const search = outputPlan({ format: 'searchable-pdf', pages: 3, reading });
    expect(search.steps.map((s) => s.op)).toEqual(['assemble', 'ocr']);
    expect(search.files).toEqual(['Scan-searchable.pdf']);
    expect(search.reads).toBe(true);
  });

  it('archives and validates as PDF/A', () => {
    const p = outputPlan({ format: 'pdfa', pages: 1, reading });
    expect(p.steps.map((s) => s.op)).toEqual(['assemble', 'archive-pdf']);
    expect(p.archived).toBe(true);
    expect(p.files).toEqual(['Scan-archive.pdf']);
  });

  it('saves one picture for each page or each receipt', () => {
    const pages = outputPlan({
      format: 'jpeg',
      pages: 2,
      inputs: ['Scanned page 001.png', 'Scanned page 002.png'],
      reading,
    });
    expect(pages.combine).toBe(false);
    expect(pages.files).toEqual(['Scanned page 001.jpg', 'Scanned page 002.jpg']);
    expect(pages.steps).toEqual([{ op: 'encode', format: 'jpeg', quality: 92 }]);
    const receipts = outputPlan({
      format: 'png',
      pages: 2,
      apart: true,
      names: ['Bakery 4.20', 'Shop 12'],
      inputs: ['Scanned page 001.png', 'Scanned page 002.png'],
    });
    expect(receipts.combine).toBe(false);
    expect(receipts.pattern).toBe('{stem}.{ext}');
    expect(receipts.files).toEqual(['Bakery 4.20.png', 'Shop 12.png']);
    expect(receipts.names).toEqual(['Bakery 4.20', 'Shop 12']);
  });

  it('puts both sides of a card on one sheet, then makes the chosen output', () => {
    const pdf = outputPlan({ format: 'pdf', pages: 2, card: true, cardPaper: 'letter' });
    expect(pdf.combine).toBe(true);
    expect(pdf.pattern).toBe('ID card.pdf');
    expect(pdf.steps.map((s) => s.op)).toEqual(['assemble', 'print-sheets']);
    const jpg = outputPlan({ format: 'jpeg', pages: 2, card: true });
    expect(jpg.steps.map((s) => s.op)).toEqual(['assemble', 'print-sheets', 'render-pages']);
    expect(jpg.files).toEqual(['ID card-page-001.jpg']);
  });

  it('reads text and tables with the worker operations that exist', () => {
    const txt = outputPlan({ format: 'txt', pages: 1, reading });
    expect(txt.steps.map((s) => s.op)).toEqual(['assemble', 'ocr', 'pdf-to-text']);
    expect(txt.files).toEqual(['Scan.txt']);
    const docx = outputPlan({ format: 'docx', pages: 2, reading });
    expect(docx.steps.map((s) => s.op)).toEqual(['assemble', 'ocr', 'pdf-to-docx']);
    expect(docx.files).toEqual(['Scan.docx']);
    const csv = outputPlan({ format: 'csv', pages: 2, reading });
    expect(csv.steps.map((s) => s.op)).toEqual(['assemble', 'ocr', 'pdf-to-csv']);
    expect(csv.several).toBe(true);
    const xlsx = outputPlan({ format: 'xlsx', pages: 2, reading });
    expect(xlsx.steps.map((s) => s.op)).toEqual(['assemble', 'ocr', 'pdf-to-xlsx']);
    expect(xlsx.files).toEqual(['Scan.xlsx']);
  });

  it('makes a separate document for each receipt in every document format', () => {
    const p = outputPlan({ format: 'docx', pages: 2, apart: true, names: ['One', 'Two'], reading });
    expect(p.combine).toBe(false);
    expect(p.steps[0]).toEqual({ op: 'assemble', items: [{ input: 0, pages: 'all', rotate: 0 }] });
    expect(p.pattern).toBe('{stem}.{ext}');
    expect(p.files).toEqual(['One.docx', 'Two.docx']);
    expect(p.names).toEqual(['One', 'Two']);
  });

  it('turns a result into another format from the existing operations', () => {
    expect(sourceType('Scan.pdf')).toBe('pdf');
    expect(sourceType('Scanned page 001.jpg')).toBe('image');
    expect(sourceType('Scan.txt')).toBeNull();
    expect(alternates('pdf', 'pdf').map((o) => o.id)).not.toContain('pdf');
    expect(alternates('pdf', 'searchable-pdf').map((o) => o.id)).not.toContain('searchable-pdf');
    expect(alternates('image', 'jpeg').map((o) => o.id)).toContain('pdf');
    const docx = convertPlan({ source: 'pdf', format: 'docx', pages: 1, inputs: ['Scan.pdf'], reading });
    expect(docx.steps.map((s) => s.op)).toEqual(['ocr', 'pdf-to-docx']);
    expect(docx.files).toEqual(['Scan.docx']);
    const pdf = convertPlan({ source: 'image', format: 'pdf', pages: 2, inputs: ['a.jpg', 'b.jpg'] });
    expect(pdf.combine).toBe(true);
    expect(pdf.files).toEqual(['Scan.pdf']);
    const png = convertPlan({ source: 'image', format: 'png', pages: 2, inputs: ['a.jpg', 'b.jpg'] });
    expect(png.combine).toBe(false);
    expect(png.files).toEqual(['a.png', 'b.png']);
    expect(png.steps).toEqual([{ op: 'encode', format: 'png' }]);
  });

  it('words the create button and names plainly', () => {
    expect(createWords(false, 'pdf', 1)).toBe('Create PDF');
    expect(createWords(true, 'pdf', 2)).toBe('Create 2 PDFs');
    expect(createWords(false, 'jpeg', 3)).toBe('Save 3 JPG pictures');
    expect(createWords(false, 'searchable-pdf', 1)).toBe('Create searchable PDF');
    expect(nameSummary(['a.pdf', 'b.pdf', 'c.pdf', 'd.pdf'])).toBe('a.pdf, b.pdf, c.pdf and 1 more');
    expect(nameSummary(['a.pdf'])).toBe('a.pdf');
  });
});

describe('manual split and suspect pages', () => {
  it('turns, adjusts and straightens only what was chosen', () => {
    const corners = [
      { x: 0.05, y: 0.04 },
      { x: 0.96, y: 0.02 },
      { x: 0.98, y: 0.97 },
      { x: 0.02, y: 0.95 },
    ];
    expect(quadValid(corners)).toBe(true);
    expect(quadValid([corners[0]!, corners[2]!, corners[1]!, corners[3]!])).toBe(false);
    expect(
      quadValid([
        { x: 0, y: 0 },
        { x: 1, y: 0 },
        { x: 1, y: 1 },
      ]),
    ).toBe(false);
    const list = steps({ ...untouched(), corners, brightness: 150, contrast: -25 });
    expect(list.map((s) => s.op)).toEqual(['straighten-page', 'adjust', 'encode']);
    expect(list[1]).toEqual({ op: 'adjust', settings: { brightness: 100, contrast: -25 } });
    expect(
      steps({
        ...untouched(),
        corners: [
          { x: 0, y: 0 },
          { x: 1, y: 0 },
        ],
      }),
    ).toEqual([]);
    expect(steps({ ...untouched(), brightness: 0, contrast: 0 })).toEqual([]);
  });

  it('cuts at the chosen line and keeps the line inside the page', () => {
    expect(splitPercent(0.5)).toBe(50);
    expect([splitPercent(-1), splitPercent(2), splitPercent(Number.NaN)]).toEqual([5, 95, 50]);
    const [left, right] = splitAt(0.35);
    expect(left![1]!.x).toBeCloseTo(0.35);
    expect(right![0]!.x).toBeCloseTo(0.35);
    expect(splitAt(0.35, true)[0]).toEqual(right);
    const [top, bottom] = splitAt(0.25, false, true);
    expect(top![2]!.y).toBeCloseTo(0.25);
    expect(bottom![0]!.y).toBeCloseTo(0.25);
  });

  it('flags a missing side, a marked page and an empty page', () => {
    const file = { handle: 'h', revision: 'r', name: 'a.png', bytes: 1, info: null, error: null };
    expect(suspectOf({ file: null, blank: false })).toBe('missing');
    expect(suspectOf({ file, blank: false, flagged: true })).toBe('flagged');
    expect(suspectOf({ file, blank: true })).toBe('empty');
    expect(suspectOf({ file, blank: false })).toBeNull();
    expect(
      suspects([
        { file, blank: true },
        { file, blank: false },
      ]),
    ).toHaveLength(1);
  });
});

describe('saved scan profiles', () => {
  const good = {
    name: 'Invoices',
    base: 'document',
    source: 'ADF Duplex',
    mode: 'Gray',
    resolution: 300,
    paper: 'a4',
    format: 'searchable-pdf',
    cardPaper: 'letter',
    customWidth: 210,
    customHeight: 297,
    book: { seconds: 5, split: true, rightFirst: true, gutter: 42 },
    clean: { upright: true, level: false, edges: true, holes: true, look: 'grey', brightness: 0, contrast: 12 },
  } satisfies ScanProfile;

  it('keeps good profiles and ignores anything malformed', () => {
    expect(parseProfiles(null)).toEqual([]);
    expect(parseProfiles('{not json')).toEqual([]);
    expect(parseProfiles('{"name":"x"}')).toEqual([]);
    const list = parseProfiles(
      JSON.stringify([
        good,
        { ...good, name: 'invoices' },
        { name: 'Plain', base: 'document', format: 'pdf' },
        { ...good, name: 'Bad base', base: 'other' },
        { ...good, name: 'Bad format', format: 'heic' },
        { ...good, name: '<>:', source: 42 },
        'not a profile',
        null,
      ]),
    );
    expect(list).toHaveLength(2);
    expect(list[0]).toMatchObject({ name: 'Invoices', format: 'searchable-pdf', paper: 'a4' });
    expect(list[1]!.name).toBe('Plain');
    expect(list[1]!.base).toBe('document');
    expect(list[1]!.resolution).toBe(0);
  });

  it('fills quiet defaults and clamps numbers in saved settings', () => {
    const [p] = parseProfiles(
      JSON.stringify([
        {
          name: '  A/B:C  ',
          base: 'book',
          format: 'pdf',
          resolution: 99999,
          paper: 'huge',
          cardPaper: 'other',
          book: { seconds: 999, gutter: 1 },
          clean: { holes: 'yes', look: 'sepia' },
        },
      ]),
    );
    expect(p).toBeDefined();
    expect(p!.name).toBe('A B C');
    expect(p!.resolution).toBe(2400);
    expect(p!.paper).toBe('a4');
    expect(p!.cardPaper).toBe('a4');
    expect(p!.book).toEqual({ seconds: 120, split: true, rightFirst: false, gutter: 5 });
    expect(p!.clean).toEqual({
      upright: true,
      level: true,
      edges: true,
      holes: false,
      look: 'keep',
      brightness: 0,
      contrast: 0,
    });
    expect([p!.customWidth, p!.customHeight]).toEqual([210, 297]);
  });

  it('caps saved profiles and cleans names', () => {
    const many = Array.from({ length: PROFILE_LIMIT + 5 }, (_, i) => ({ ...good, name: `Profile ${i}` }));
    expect(parseProfiles(JSON.stringify(many))).toHaveLength(PROFILE_LIMIT);
    expect(JSON.parse(profileList(many))).toHaveLength(PROFILE_LIMIT);
    expect([profileName(' a/b '), profileName('.'), profileName('x'.repeat(80))]).toEqual(['a b', '', 'x'.repeat(60)]);
  });
});

describe('scan areas and devices', () => {
  const can = {
    sources: ['Flatbed', 'ADF Duplex'],
    modes: ['Gray', 'Color'],
    resolutions: [75, 150, 300, 600],
    width: 612,
    height: 792,
  };

  it('offers A3 and a custom area that fits the scanner', () => {
    expect(scanPaper('', { width: 100, height: 100 })).toBeUndefined();
    expect(scanPaper('a3', { width: 100, height: 100 })).toEqual([841.89, 1190.55]);
    const custom = scanPaper('custom', { width: 200, height: 270 }, can) ?? [0, 0];
    expect(custom[0]).toBeCloseTo((200 * 72) / 25.4, 1);
    expect(custom[1]).toBeCloseTo((270 * 72) / 25.4, 1);
    expect(scanPaper('custom', { width: 200, height: 300 }, can)![1]).toBeCloseTo(792, 1);
    expect(maxSheet(can)!.width).toBeCloseTo(215.9, 1);
    expect(clampSheet({ width: 999, height: 999 }, can)).toEqual(maxSheet(can));
    expect(clampSheet({ width: 0, height: Number.NaN })).toEqual({ width: 210, height: 297 });
  });

  it('shows the connection, model and abilities in plain words', () => {
    const usb = { id: 'epson2:libusb:001:004', name: 'Perfection V39' };
    expect(deviceModel(usb)).toBe('Epson Perfection V39');
    expect(deviceModel({ id: 'test:0', name: 'Test scanner' })).toBe('Test scanner');
    expect(deviceModel({ id: 'scanner:0', name: 'Flat 100' })).toBe('Flat 100');
    expect([deviceTransport(usb.id), deviceTransport('test:0'), deviceTransport('hpaio:/net/x'), deviceTransport('x')]).toEqual([
      'USB',
      'Test device',
      'Network',
      'Scanner',
    ]);
    const summary = capabilitySummary(can);
    expect(summary).toContain('Sources: Glass, Feeder, both sides');
    expect(summary).toContain('Colour: Greyscale, Colour');
    expect(summary).toContain('75–600 DPI (4 choices)');
    expect(summary).toContain('216 × 279 mm');
    expect(capabilitySummary(null)).toBe('');
  });

  it('explains scanner faults and keeps the same scanner by name after reconnecting', () => {
    expect(scannerTrouble({ code: 'invalidRequest', detail: 'the scanner is busy or was disconnected' })?.title).toBe(
      'The scanner is busy',
    );
    expect(scannerTrouble({ code: 'invalidRequest', detail: 'there is no paper in the feeder' })?.title).toBe(
      'There is no paper in the feeder',
    );
    expect(scannerTrouble({ code: 'invalidRequest', detail: 'paper is jammed in the scanner' })?.title).toBe(
      'The paper is jammed',
    );
    expect(scannerTrouble({ code: 'damaged', detail: 'x' })).toBeNull();
    const old = { id: 'usb:001:004', name: 'Flat 100' };
    expect(same([{ id: 'usb:001:009', name: 'Flat 100' }], old)).toEqual({ id: 'usb:001:009', name: 'Flat 100' });
  });
});
