import { describe, expect, it } from 'vitest';
import type { PrinterPaper } from '@/bindings/PrinterPaper';
import { byHand, paperFor, sheetSizes, sizeKey, standing, usualPrints, whiteEdge } from '@/lib/print';

const paper = (id: string, width: number, height: number, borderless = false, margins?: PrinterPaper['margins']) => ({
  id,
  name: '',
  width,
  height,
  borderless,
  margins,
});
describe('printing', () => {
  it('prints backs by hand on the sheets they belong to', () => {
    // A small model: sheets 1, 3 and 5 are printed, land in the output, go back into the tray and are drawn again.
    for (const out of ['down', 'up'] as const)
      for (const prints of ['top', 'under'] as const) {
        const { flip, reverse } = byHand(out, prints);
        // From top to bottom, with the side that lies up.
        let pile = [5, 3, 1].map((sheet) => ({ sheet, up: out === 'down' ? 'blank' : 'printed' }));
        if (flip) pile = pile.reverse().map((s) => ({ ...s, up: s.up === 'blank' ? 'printed' : 'blank' }));
        const backs = reverse ? [6, 4, 2] : [2, 4, 6];
        pile.forEach((s, i) => {
          expect(backs[i], `${out} ${prints}`).toBe(s.sheet + 1);
          expect(s.up === 'blank', 'the empty side is printed').toBe(prints === 'top');
        });
      }
  });
  it('finds the paper of a printer, either way round', () => {
    const all = [paper('A4', 595, 842), paper('A4.Borderless', 595, 842, true), paper('Letter', 612, 792)];
    expect(paperFor(all, sheetSizes.a4, false)?.id).toBe('A4');
    expect(paperFor(all, [841.89, 595.28], true)?.id).toBe('A4.Borderless');
    expect(paperFor(all, sheetSizes.a3, false)).toBeUndefined();
    expect(paperFor(all, undefined, false)).toBeUndefined();
    expect(sizeKey([612, 792])).toBe('letter');
    expect(sizeKey([100, 100])).toBeUndefined();
  });
  it('tells what a printer leaves white and how it is', () => {
    expect(whiteEdge(paper('A4', 595, 842, false, [12, 14, 15, 12]))).toBe(15);
    expect(whiteEdge(paper('A4', 595, 842))).toBe(0);
    const d = { state: 'stopped', accepts: false, notes: ['Paper jam'], papers: [], trays: [], paper: '', tray: '' } as const;
    expect(standing({ ...d, notes: [...d.notes], papers: [], trays: [] })).toBe('Stopped, takes no new documents · Paper jam');
  });
  it('offers each usual way of printing once', () => {
    const all = usualPrints('letter', 10);
    expect(new Set(all.map((p) => p.name)).size).toBe(6);
    expect(all.filter((p) => p.setup.paper?.[0] === 612)).toHaveLength(5);
    expect(all.map((p) => p.setup.layout ?? 'sheets')).toEqual(['sheets', 'sheets', 'booklet', 'sheets', 'poster', 'sheets']);
  });
});
