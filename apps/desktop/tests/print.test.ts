import { describe, expect, it } from 'vitest';
import type { PrinterPaper } from '@/bindings/PrinterPaper';
import {
  anchorMargins,
  anchorOperations,
  areaCrop,
  borderOperations,
  boundingArea,
  byHand,
  calibrationPages,
  clippingNote,
  collateOption,
  defaultProfile,
  handAfterAttempt,
  handPlan,
  imagePlan,
  loadProfile,
  loadQueueDraft,
  mediaMatch,
  orientedPaper,
  pageList,
  pagesText,
  paperFor,
  photoPrints,
  printOptions,
  printPlan,
  printerIdentity,
  proofJob,
  queueDone,
  queueDraft,
  queueMove,
  queueNext,
  queuePatch,
  queueRemove,
  queueRetry,
  queueTotals,
  readProfile,
  readQueueDraft,
  recoveryFor,
  saveProfile,
  saveQueueDraft,
  sheetSizes,
  sizeKey,
  standing,
  submissionNote,
  tileSpans,
  usualPrints,
  whiteEdge,
  type PrintJob,
} from '@/lib/print';

const paper = (id: string, width: number, height: number, borderless = false, margins?: PrinterPaper['margins']) => ({
  id,
  name: '',
  width,
  height,
  borderless,
  margins,
});
const job = (id: string, patch: Partial<PrintJob> = {}): PrintJob => ({
  id,
  name: `${id}.pdf`,
  pages: 'all',
  count: 4,
  copies: 1,
  status: 'pending',
  ...patch,
});
const memoryStore = () => {
  const map = new Map<string, string>();
  return {
    map,
    getItem: (k: string) => map.get(k) ?? null,
    setItem: (k: string, v: string) => void map.set(k, v),
  };
};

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
  it('offers photo layouts on photo paper', () => {
    const all = photoPrints(8);
    expect(all.map((p) => p.name)).toEqual(['Two photos on a sheet', 'Four photos on a sheet', 'Six photos on a sheet']);
    expect(all.map((p) => [p.setup.columns, p.setup.rows])).toEqual([
      [2, 1],
      [2, 2],
      [3, 2],
    ]);
    expect(all.every((p) => p.setup.paper === sheetSizes.photo && p.setup.gap === 8)).toBe(true);
  });

  it('reads page shortcuts for current, selected, odd and even', () => {
    expect(pageList('all', 5)).toEqual([0, 1, 2, 3, 4]);
    expect(pageList('odd', 5)).toEqual([0, 2, 4]);
    expect(pageList('even', 5)).toEqual([1, 3]);
    expect(pageList('current', 5, { current: 3 })).toEqual([3]);
    expect(pageList('selected', 5, { selected: new Set([3, 1]) })).toEqual([1, 3]);
    expect(pageList('1-2, odd, last', 5)).toEqual([0, 1, 2, 4, 4].filter((v, i, a) => a.indexOf(v) === i));
    expect(pageList('current', 5, { current: 9 })).toBeNull();
    expect(pageList('selected', 5, { selected: [] })).toBeNull();
    expect(pageList('selected', 2, { selected: [7] })).toBeNull();
    expect(pageList('5-3', 5)).toBeNull();
    expect(pagesText([2, 0, 1, 4])).toBe('3, 1-2, 5');
    expect(pagesText(pageList('odd', 5)!)).toBe('1, 3, 5');
  });
  it('turns paper explicitly or lets it follow the pages', () => {
    expect(orientedPaper([595, 842], 'auto')).toEqual({ paper: [595, 842], turn: true });
    expect(orientedPaper([595, 842], 'portrait')).toEqual({ paper: [595, 842], turn: false });
    expect(orientedPaper([595, 842], 'landscape')).toEqual({ paper: [842, 595], turn: false });
    expect(orientedPaper([842, 595], 'portrait')).toEqual({ paper: [595, 842], turn: false });
    expect(orientedPaper(undefined, 'auto')).toEqual({ paper: undefined, turn: true });
    expect(orientedPaper(undefined, 'landscape')).toEqual({ paper: undefined, turn: false });
  });
  it('sends collation only when there are several copies', () => {
    expect(collateOption(1, true)).toBeUndefined();
    expect(collateOption(2, true)).toBe(true);
    expect(collateOption(3, false)).toBe(false);
    expect(printOptions({ paper: 'A4', copies: 1, collate: true })).not.toHaveProperty('collate');
    expect(printOptions({ paper: 'A4', copies: 2, collate: true })).toMatchObject({ collate: true, paper: 'A4' });
    expect(printOptions({ copies: 3, collate: false, grey: true }).collate).toBe(false);
    expect(printOptions({ cancel: true })).toMatchObject({ cancel: true });
    expect(printOptions({ cancel: false })).not.toHaveProperty('cancel');
  });
  it('keeps calibration and settings separate for each printer identity', () => {
    const details = { papers: [paper('A4', 595, 842)], trays: [{ id: 'Tray1', name: 'Tray 1' }] };
    const a = printerIdentity('Front_Desk', details),
      b = printerIdentity('Front_Desk', { ...details, trays: [] }),
      c = printerIdentity('Front_Desk');
    expect(a).not.toBe(b);
    expect(c).toBe('Front_Desk');
    const store = memoryStore();
    const profile = { ...defaultProfile, out: 'up' as const, prints: 'under' as const, calibrated: true, tray: 'Tray1' };
    saveProfile(store, a, profile);
    expect(loadProfile(store, a)).toEqual(profile);
    expect(loadProfile(store, b)).toBeNull();
    expect(readProfile('not json')).toBeNull();
    expect(readProfile('[]')).toBeNull();
    expect(readProfile('{"out":"sideways","prints":"top","quality":"ultra","tray":"x\\ny","calibrated":true}')).toEqual({
      prints: 'top',
      calibrated: true,
    });
    expect(loadProfile(null, a)).toBeNull();
  });
  it('plans manual duplex passes and a two-sheet calibration', () => {
    expect(handPlan(0)).toEqual({ fronts: 0, backs: 0, blankBack: false });
    expect(handPlan(3)).toEqual({ fronts: 2, backs: 2, blankBack: true });
    expect(handPlan(4)).toEqual({ fronts: 2, backs: 2, blankBack: false });
    expect(calibrationPages([0, 1, 2, 3, 4, 5], 1)).toEqual([0, 1, 2, 3]);
    expect(calibrationPages([0, 1, 2, 3, 4, 5, 6, 7], 2)).toEqual([0, 1, 2, 3, 4, 5, 6, 7]);
    expect(calibrationPages([0, 1, 2], 1, 1)).toEqual([0, 1]);
    const initial = { front: 'idle' as const, back: 'idle' as const };
    expect(handAfterAttempt('front', initial, true)).toEqual({ front: 'sent', back: 'idle' });
    // A failed second pass stays visible until the person checks the printer, not retried silently.
    expect(handAfterAttempt('back', { front: 'sent', back: 'sending' }, false)).toEqual({
      front: 'sent',
      back: 'uncertain',
    });
  });
  it('matches media and offers close substitutes', () => {
    const all = [paper('A4', 595, 842), paper('A5', 420, 595), paper('Letter', 612, 792)];
    expect(mediaMatch(all, sheetSizes.a4, false).exact?.id).toBe('A4');
    expect(mediaMatch(all, sheetSizes.a4, false).substitutes.map((p) => p.id)).not.toContain('A4');
    const missing = mediaMatch(all, sheetSizes.a3, false);
    expect(missing.exact).toBeUndefined();
    expect(missing.substitutes.length).toBe(3);
  });
  it('works out sheets, sides, odd backs and clipping before printing', () => {
    const a4 = { width: 595, height: 842 };
    const plan = printPlan({
      pages: [0, 1, 2],
      sizes: [a4, a4, a4],
      layout: 'sheets',
      paper: sheetSizes.a4,
      scale: 'shrink',
      margin: 18,
      columns: 1,
      rows: 1,
      gap: 0,
      side: 'both',
      duplex: true,
      turn: false,
    });
    expect(plan).toMatchObject({
      pages: 3,
      sides: 3,
      outputSides: 3,
      sheets: 2,
      clipped: [],
      blankBack: false,
      cells: 1,
    });
    const twoUp = printPlan({
      pages: [0, 1, 2],
      sizes: [a4, a4, a4],
      layout: 'sheets',
      paper: sheetSizes.a4,
      scale: 'fit',
      columns: 2,
      rows: 1,
      turn: false,
    });
    expect(twoUp.sides).toBe(2);
    expect(twoUp.outputSizes).toEqual([sheetSizes.a4, sheetSizes.a4]);
    const fronts = printPlan({
      pages: [0, 1, 2],
      sizes: [a4, a4, a4],
      layout: 'sheets',
      paper: sheetSizes.a4,
      scale: 'fit',
      side: 'front',
    });
    expect(fronts).toMatchObject({ sides: 3, outputSides: 2, sheets: 2, blankBack: true });
    expect(fronts.outputSizes).toHaveLength(2);
    const backs = printPlan({
      pages: [0, 1, 2],
      sizes: [a4, a4, a4],
      layout: 'sheets',
      paper: sheetSizes.a4,
      scale: 'fit',
      side: 'back',
      reverse: true,
    });
    expect(backs).toMatchObject({ sides: 3, outputSides: 2, blankBack: true });
    const cut = printPlan({
      pages: [0],
      sizes: [a4],
      layout: 'sheets',
      paper: sheetSizes.a5,
      scale: 'actual',
    });
    expect(cut.clipped).toEqual([1]);
    expect(clippingNote(cut)).toBe('Page 1 is cut off on the paper.');
    const fill = printPlan({
      pages: [0],
      sizes: [a4],
      layout: 'sheets',
      paper: [595, 595],
      scale: 'fill',
      turn: false,
    });
    expect(fill.clipped).toEqual([1]);
    const booklet = printPlan({
      pages: [0, 1, 2, 3, 4, 5],
      sizes: [a4, a4, a4, a4, a4, a4],
      layout: 'booklet',
      paper: sheetSizes.a4,
      scale: 'fit',
    });
    expect(booklet.sides).toBe(4);
    expect(booklet.sheets).toBe(2);
    const poster = printPlan({
      pages: [0],
      sizes: [a4],
      layout: 'poster',
      paper: sheetSizes.a4,
      scale: 'fit',
      columns: 2,
      rows: 2,
      gap: 10,
    });
    expect(poster.sides).toBe(4);
    expect(poster.outputSizes).toHaveLength(4);
    expect(printPlan({ pages: [], sizes: [a4], layout: 'sheets', scale: 'fit' }).sides).toBe(0);
  });
  it('crops to a chosen area and draws page borders', () => {
    expect(
      boundingArea([
        { x: 10, y: 20, w: 30, h: 40 },
        { x: 50, y: 10, w: 20, h: 60 },
      ]),
    ).toEqual({
      x: 10,
      y: 10,
      w: 60,
      h: 60,
    });
    expect(boundingArea([])).toBeNull();
    expect(areaCrop({ x: 50, y: 100, w: 300, h: 400 }, 595, 842)).toEqual({
      left: 50,
      top: 100,
      right: 245,
      bottom: 342,
    });
    expect(areaCrop({ x: 0, y: 0, w: 2, h: 2 }, 595, 842)).toBeNull();
    expect(areaCrop({ x: -50, y: -10, w: 100, h: 100 }, 595, 842)).toEqual({
      left: 0,
      top: 0,
      right: 545,
      bottom: 752,
    });
    const borders = borderOperations(
      [
        [595, 842],
        [842, 595],
      ],
      { inset: 10 },
    );
    expect(borders).toHaveLength(2);
    expect(borders[0]).toMatchObject({
      op: 'add-shape',
      page: 0,
      kind: 'rectangle',
      points: [
        { x: 10, y: 10 },
        { x: 585, y: 832 },
      ],
      stroke: '#222222',
      width: 0.5,
    });
  });
  it('plans tiled page pictures for the system dialog', () => {
    const plan = imagePlan({ width: 595, height: 842 });
    expect(plan.scale).toBeCloseTo(200 / 72);
    expect(plan.tiles).toBe(2);
    expect(plan.spans[0]).toEqual({ x: 0, y: 0, w: plan.width, h: 2048 });
    expect(plan.spans[1]).toEqual({ x: 0, y: 2048, w: plan.width, h: plan.height - 2048 });
    const big = tileSpans(2000, 1200, 1000);
    expect(big).toHaveLength(4);
    expect(big[0]).toEqual({ x: 0, y: 0, w: 1000, h: 1000 });
    expect(big.at(-1)).toEqual({ x: 1000, y: 1000, w: 1000, h: 200 });
    expect(big.reduce((n, s) => n + s.w * s.h, 0)).toBe(2000 * 1200);
    const tall = imagePlan({ width: 595, height: 842 }, 2000);
    expect(tall.tiles).toBe(2);
  });
  it('keeps a batch queue in order with totals, proof copies and safe retries', () => {
    let jobs = [job('a', { pages: '1-2', copies: 2 }), job('b', { pages: '1,3', count: 3 })];
    expect(queueTotals(jobs, 2)).toEqual({ files: 2, pages: 4, copies: 3, sides: 3 });
    jobs = queueMove(jobs, 'b', -1);
    expect(jobs.map((j) => j.id)).toEqual(['b', 'a']);
    jobs = queuePatch(jobs, 'b', { copies: 3 });
    expect(jobs[0]?.copies).toBe(3);
    jobs = queueRemove(jobs, 'a');
    expect(jobs.map((j) => j.id)).toEqual(['b']);
    const proof = proofJob(job('b', { pages: '2-4', copies: 5 }));
    expect(proof).toMatchObject({ pages: '2', copies: 1, proof: true });
    expect(proofJob(job('b', { pages: '9' }))).toBeNull();
    let queue = [job('a'), job('b'), job('c', { status: 'failed', error: 'jam' })];
    expect(queueNext(queue)?.id).toBe('a');
    queue = queueDone(queue, 'a', true);
    expect(queue[0]?.status).toBe('sent');
    expect(queueNext(queue)?.id).toBe('b');
    expect(queueNext(queue, true)?.id).toBe('b');
    queue = queueDone(queue, 'b', false, 'paper out');
    expect(queue[1]).toMatchObject({ status: 'failed', error: 'paper out' });
    // Already sent files are never picked up again, even when retrying failed ones.
    queue = queueRetry(queue);
    expect(queue.map((j) => j.status)).toEqual(['sent', 'pending', 'pending']);
    expect(queueNext(queue, true)?.id).toBe('b');
    expect(queueNext([queue[0]!])).toBeUndefined();
  });
  it('says what the printing system accepted', () => {
    expect(submissionNote(null)).toBe('');
    expect(submissionNote({ job: 'Front-4', accepted: true, state: 'queued' })).toBe('Last sent: Front-4, waiting in the queue');
    expect(submissionNote({ job: 'Front-4', accepted: true, accepting: false, state: 'printing' })).toBe(
      'Last sent: Front-4, printing · printer takes no new documents',
    );
    expect(submissionNote({ job: 'Front-4', accepted: true, state: 'cancelled' })).toBe('Last sent: Front-4, cancelled');
    expect(submissionNote({ job: '', accepted: false })).toBe('Last sent · not accepted');
  });
  it('finds what needs a check after a submission', () => {
    const ready = { state: 'ready' as const, accepts: true, notes: [] as string[] };
    expect(recoveryFor({ job: 'P-1', accepted: true, state: 'queued' }, ready)).toBeNull();
    expect(recoveryFor({ job: 'P-1', accepted: true, state: 'completed' }, ready)).toBeNull();
    expect(recoveryFor(null, { ...ready, state: 'stopped', accepts: false })?.kind).toBe('stopped');
    expect(recoveryFor(null, { ...ready, notes: ['The printer is offline'] })?.kind).toBe('offline');
    expect(recoveryFor(null, { ...ready, notes: ['Paper jam'] })?.kind).toBe('paper');
    expect(recoveryFor(null, { ...ready, notes: ['media-low-warning'] })).toBeNull();
    expect(recoveryFor({ job: 'P-1', accepted: true, state: 'cancelled' }, ready)?.kind).toBe('cancelled');
    expect(recoveryFor({ job: 'P-1', accepted: false }, ready)?.kind).toBe('failed');
    expect(recoveryFor({ job: 'P-1', accepted: true, state: 'held' }, ready)?.kind).toBe('held');
    expect(recoveryFor({ job: 'P-1', accepted: true, state: 'unknown' }, ready)?.kind).toBe('uncertain');
    expect(recoveryFor({ job: '', accepted: true, state: 'unknown' }, ready)).toBeNull();
  });
  it('places an actual-size page with asymmetric margins', () => {
    const page = { width: 300, height: 400 },
      cell = [500, 600] as const;
    expect(anchorMargins(page, cell, 'centre')).toBeNull();
    expect(anchorMargins(page, cell, 'top-left')).toEqual({ left: 0, top: 0, right: 200, bottom: 200 });
    expect(anchorMargins(page, cell, 'top-right')).toEqual({ left: 200, top: 0, right: 0, bottom: 200 });
    expect(anchorMargins(page, cell, 'bottom-left')).toEqual({ left: 0, top: 200, right: 200, bottom: 0 });
    expect(anchorMargins(page, cell, 'bottom-right')).toEqual({ left: 200, top: 200, right: 0, bottom: 0 });
    expect(anchorMargins(page, cell, 'top')).toEqual({ left: 0, top: 0, right: 0, bottom: 200 });
    expect(anchorMargins(page, cell, 'left')).toEqual({ left: 0, top: 0, right: 200, bottom: 0 });
    // A doubled page would be clipped, so no margins are invented.
    expect(anchorMargins(page, [500, 600], 'top-left', 2)).toBeNull();
    const ops = anchorOperations([1], [page, { width: 100, height: 100 }, page], cell, 'bottom-right');
    expect(ops).toHaveLength(1);
    expect(ops[0]).toMatchObject({ op: 'add-margins', pages: '2', left: 400, top: 500, keepPaper: false });
    expect(anchorOperations([0], [page], [300, 400], 'top-left')).toEqual([]);
    const plan = printPlan({
      pages: [0],
      sizes: [page],
      layout: 'sheets',
      paper: [595, 842],
      scale: 'actual',
      margin: 20,
      columns: 1,
      rows: 1,
      turn: false,
    });
    expect(plan.cell).toEqual([555, 802]);
  });
  it('keeps batch drafts safe in storage and separates uncertain states', () => {
    const jobs = [
      job('a', { pages: '1-2', copies: 2, paper: 'a4', tray: 'Tray1', substitute: 'A5', status: 'sending' }),
      job('b', { status: 'uncertain', error: 'Check the printer', proofSent: true }),
      job('c', { status: 'sent' }),
    ];
    expect(queueDone([job('a')], 'a', false, 'paper out', true)[0]).toMatchObject({
      status: 'uncertain',
      error: 'paper out',
    });
    expect(queueRetry([job('a', { status: 'uncertain' })])[0]?.status).toBe('pending');
    expect(queueNext([job('a', { status: 'uncertain' })], true)?.id).toBe('a');
    const draft = queueDraft(jobs);
    expect(draft).toHaveLength(3);
    expect(draft[0]).toMatchObject({ status: 'uncertain', tray: 'Tray1', substitute: 'A5' });
    expect(draft[0]).not.toHaveProperty('handle');
    expect(readQueueDraft(JSON.stringify(draft))).toEqual(draft);
    expect(readQueueDraft('nope')).toBeNull();
    expect(readQueueDraft('{}')).toBeNull();
    expect(readQueueDraft(JSON.stringify([{ name: '', pages: 'all', count: 2, copies: 1, status: 'pending' }]))).toEqual([]);
    expect(
      readQueueDraft(
        JSON.stringify([
          { name: 'ok.pdf', pages: 'all', count: 2, copies: 1, status: 'sending' },
          { name: 'bad.pdf', pages: '99', count: 2, copies: 1, status: 'pending' },
          { name: 'bad2.pdf', pages: 'all', count: 2, copies: 0, status: 'pending' },
          { name: 'bad3.pdf', pages: 'all', count: 2, copies: 1, status: 'weird' },
        ]),
      ),
    ).toEqual([{ name: 'ok.pdf', pages: 'all', count: 2, copies: 1, status: 'uncertain' }]);
    const store = memoryStore();
    saveQueueDraft(store, jobs);
    expect(loadQueueDraft(store)).toEqual(draft);
    expect(loadQueueDraft(null)).toBeNull();
  });
});
