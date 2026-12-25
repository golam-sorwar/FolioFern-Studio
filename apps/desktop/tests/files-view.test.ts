import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
const bridge = vi.hoisted(() => ({ call: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: bridge.call }));
import { underway } from '@/lib/updates';
import { notices, tellRestoredNames } from '@/lib/store';
import FilesView from '@/views/FilesView.vue';

type Answer = (args: Record<string, unknown>) => unknown;
let answers: Record<string, Answer>;
let picked = 0;
beforeEach(() => {
  picked = 0;
  answers = { pickFolder: () => ({ grant: `g${++picked}`, name: `folder ${picked}` }) };
  bridge.call.mockReset();
  bridge.call.mockImplementation(async (what: string, args: Record<string, unknown>) => answers[what]?.(args));
});

const button = (page: ReturnType<typeof mount>, name: string) => page.findAll('button').find((b) => b.text() === name)!;
const enabled = (page: ReturnType<typeof mount>, name: string) => button(page, name).attributes('disabled') === undefined;
async function press(page: ReturnType<typeof mount>, name: string) {
  await button(page, name).trigger('click');
  await flushPromises();
}
const plan = (counts: Record<string, number>) => ({
  planId: 'p',
  items: [],
  copyCount: 0,
  keepBothCount: 0,
  deleteCount: 0,
  pendingDeleteCount: 0,
  conflictCount: 0,
  ...counts,
});
async function syncPage() {
  const page = mount(FilesView, { props: { section: 'sync' } });
  await press(page, 'From');
  await press(page, 'To');
  return page;
}

it('forgets a sync preview when a folder or any choice changes', async () => {
  answers.planSync = () => plan({ copyCount: 1 });
  const page = await syncPage();
  const tick = (label: string) =>
    page
      .findAll('label')
      .find((l) => l.text() === label)!
      .get('input');
  const changes = [
    () => press(page, 'From'),
    () => press(page, 'To'),
    () => page.get('select[aria-label="Sync direction"]').setValue('twoWayReviewed'),
    () => page.get('select[aria-label="Conflict choice"]').setValue('keepBoth'),
    () => tick('Include deletions in the preview').setValue(true),
    () => tick('I confirm those deletions').setValue(true),
  ];
  for (const change of changes) {
    await press(page, 'Preview');
    expect(enabled(page, 'Sync')).toBe(true);
    await change();
    expect(enabled(page, 'Sync')).toBe(false);
    expect(page.text()).not.toContain('to copy');
  }
});

it('drops a preview that arrives after a choice was changed', async () => {
  let done!: (p: unknown) => void;
  answers.planSync = () => new Promise((resolve) => (done = resolve));
  const page = await syncPage();
  await button(page, 'Preview').trigger('click');
  await page.get('select[aria-label="Conflict choice"]').setValue('preferRight');
  done(plan({ copyCount: 1 }));
  await flushPromises();
  expect(enabled(page, 'Sync')).toBe(false);
});

it.each([
  ['keeps both versions', { keepBothCount: 1 }, false, true],
  ['only deletes, once confirmed', { deleteCount: 1 }, true, true],
  ['has only deletions that are not confirmed', { pendingDeleteCount: 1, deleteConfirmationRequired: 1 }, false, false],
  ['deletes, without the confirmation', { deleteCount: 1 }, false, false],
  ['has nothing to do', {}, false, false],
])('runs a plan that %s', async (_, counts, confirm, can) => {
  answers.planSync = () => plan(counts);
  answers.applySync = () => ({ keptBothCount: 1, deletedCount: 1 });
  const page = await syncPage();
  if (confirm) {
    const boxes = page.findAll('input[type="checkbox"]');
    await boxes[0]!.setValue(true);
    await boxes[1]!.setValue(true);
  }
  await press(page, 'Preview');
  expect(enabled(page, 'Sync')).toBe(can);
  if (!can) return;
  await press(page, 'Sync');
  expect(bridge.call).toHaveBeenCalledWith('applySync', { planId: 'p' });
});

it('shows what a transfer did not copy', async () => {
  answers.buildTransferManifest = () => ({ sessionId: 's', totalFiles: 3, totalBytes: 3, entries: [] });
  answers.reviewTransfer = () => ({ conflictFiles: 1, items: [{ state: 'failed' }] });
  answers.receiveTransfer = () => ({ copiedFiles: 0, conflictFiles: 2, skippedFiles: 1, failedFiles: 3 });
  const page = mount(FilesView, { props: { section: 'transfer-manifest' } });
  await press(page, 'Source folder');
  await press(page, 'Destination folder');
  await press(page, 'Build manifest');
  await press(page, 'Review');
  expect(page.text()).toContain('1 already at the destination, 1 can’t be copied');
  await press(page, 'Copy verified files');
  expect(page.text()).toContain('2 in conflict (1 skipped), 3 failed');
  expect(notices.at(-1)?.title).toBe('Some files were not copied');
});

it('holds back an update restart while a sync runs', async () => {
  let done!: () => void;
  answers.planSync = () => new Promise((resolve) => (done = () => resolve(plan({}))));
  const page = await syncPage();
  await button(page, 'Preview').trigger('click');
  expect(underway.value).toBe(1);
  page.unmount();
  done();
  await flushPromises();
  expect(underway.value).toBe(0);
});

const item = (action: string, n: number, more = {}) => ({ relativePath: `${action}-${n}.txt`, action, ...more });
const many = (action: string, count: number) => Array.from({ length: count }, (_, n) => item(action, n));
const lines = (page: ReturnType<typeof mount>) => page.findAll('ul.names li').length;

it('lists every deletion and conflict of a long sync plan before it can be applied', async () => {
  const items = [
    ...many('copy-left-to-right', 450),
    ...many('delete-right', 60),
    item('conflict', 0),
    item('skip', 0, { requiresDeleteConfirmation: true }),
  ];
  answers.planSync = () => ({ ...plan({ copyCount: 450, deleteCount: 60 }), items });
  const page = await syncPage();
  await press(page, 'Preview');
  expect(lines(page)).toBe(262);
  for (const name of ['delete-right-0.txt', 'delete-right-59.txt', 'conflict-0.txt']) expect(page.text()).toContain(name);
  expect(page.text()).toContain('deletion not confirmed');
  expect(page.text()).toContain('Showing 262 of 512');
  await press(page, 'Show more');
  await press(page, 'Show more');
  expect(lines(page)).toBe(512);
  expect(page.text()).toContain('copy-left-to-right-449.txt');
});

it('lets the whole of a long folder comparison be read', async () => {
  const entries = Array.from({ length: 450 }, (_, n) => ({ relativePath: `file-${n}.txt`, status: 'changed' }));
  answers.compareFolders = () => ({ summary: { changed: 450 }, entries, inaccessible: [] });
  const page = mount(FilesView, { props: { section: 'compare-folders' } });
  await press(page, 'Left folder');
  await press(page, 'Right folder');
  await press(page, 'Compare');
  expect(lines(page)).toBe(200);
  await press(page, 'Show more');
  await press(page, 'Show more');
  expect(lines(page)).toBe(450);
  expect(page.text()).toContain('file-449.txt');
});

it('opens a saved transfer list and copies from it', async () => {
  const list = { sessionId: 's', totalFiles: 2, totalBytes: 9, entries: [] };
  answers.pickFiles = () => [{ handle: 'h', name: 'list.json' }];
  answers.openTransferManifest = () => list;
  answers.receiveTransfer = () => ({ copiedFiles: 2 });
  const page = mount(FilesView, { props: { section: 'transfer-manifest' } });
  await press(page, 'Source folder');
  await press(page, 'Destination folder');
  expect(enabled(page, 'Copy verified files')).toBe(false);
  await press(page, 'Open a saved list');
  expect(bridge.call).toHaveBeenCalledWith('openTransferManifest', { handle: 'h' });
  expect(page.text()).toContain('2 files, 9 bytes, listed in list.json');
  await press(page, 'Copy verified files');
  expect(bridge.call).toHaveBeenCalledWith('receiveTransfer', expect.objectContaining({ manifest: list }));
});

it('tells the person about a rename that was put back at the start, until they dismiss it', async () => {
  vi.useFakeTimers();
  notices.length = 0;
  answers.restoredNames = () => ({ restored: 2, left: ['c.txt is taken, so your file is now c (2).txt'] });
  await tellRestoredNames();
  vi.advanceTimersByTime(60_000);
  expect(notices).toHaveLength(1);
  expect(notices[0]!.title).toBe('An interrupted rename needs a look');
  expect(notices[0]!.text).toBe('2 files have their old names again. c.txt is taken, so your file is now c (2).txt.');
  notices.length = 0;
  answers.restoredNames = () => ({ restored: 0, left: [] });
  await tellRestoredNames();
  expect(notices).toHaveLength(0);
  vi.useRealTimers();
});

it('lets rename and pack choose any kind of file', async () => {
  const asked: unknown[] = [];
  answers.pickFiles = (args) => (asked.push(args.any), []);
  await press(mount(FilesView, { props: { section: 'rename' } }), 'Choose files');
  await press(mount(FilesView, { props: { section: 'archives' } }), 'Files to pack');
  expect(asked).toEqual([true, true]);
});

it('counts the deletions that still wait for a yes', async () => {
  answers.planSync = () => plan({ pendingDeleteCount: 2 });
  const page = await syncPage();
  await press(page, 'Preview');
  expect(page.text()).toContain('0 deletions, 2 deletions not confirmed.');
});

it('requires a source folder after opening a manifest and forgets review counts when the destination changes', async () => {
  answers.pickFiles = () => [{ handle: 'h', name: 'list.json' }];
  answers.openTransferManifest = () => ({ sessionId: 's', totalFiles: 2, totalBytes: 9, entries: [] });
  answers.reviewTransfer = () => ({ alreadyVerifiedFiles: 2 });
  const page = mount(FilesView, { props: { section: 'transfer-manifest' } });
  await press(page, 'Open a saved list');
  await press(page, 'Destination folder');
  expect(enabled(page, 'Review')).toBe(false);
  expect(enabled(page, 'Copy verified files')).toBe(false);
  await press(page, 'Source folder');
  await press(page, 'Review');
  expect(page.text()).toContain('2 already verified');
  await press(page, 'Destination folder');
  expect(page.text()).not.toContain('2 already verified');
  expect(enabled(page, 'Review')).toBe(true);
});

it('clears folder comparisons on input changes, including in-flight results', async () => {
  const result = { summary: { changed: 1 }, entries: [{ relativePath: 'stale.txt', status: 'changed' }], inaccessible: [] };
  answers.compareFolders = () => result;
  const page = mount(FilesView, { props: { section: 'compare-folders' } });
  await press(page, 'Left folder');
  await press(page, 'Right folder');
  await press(page, 'Compare');
  expect(page.text()).toContain('stale.txt');
  await press(page, 'Left folder');
  expect(page.text()).not.toContain('stale.txt');
  let done!: (value: unknown) => void;
  answers.compareFolders = () => new Promise((resolve) => (done = resolve));
  await button(page, 'Compare').trigger('click');
  await page.get('input[type="checkbox"]').setValue(false);
  done(result);
  await flushPromises();
  expect(page.text()).not.toContain('stale.txt');
});

it('requires a current review and explicit consent for every replacement', async () => {
  answers.buildTransferManifest = () => ({
    sessionId: 's',
    totalFiles: 1,
    totalBytes: 3,
    entries: [{ relativePath: 'x.txt', bytes: 3 }],
  });
  const result = {
    pendingFiles: 1,
    replacements: { 'x.txt': 'proof' },
    items: [{ state: 'pending', relativePath: 'x.txt', detail: 'will be replaced' }],
  };
  answers.reviewTransfer = () => result;
  answers.receiveTransfer = () => ({ copiedFiles: 1 });
  const page = mount(FilesView, { props: { section: 'transfer-manifest' } });
  for (const action of ['Source folder', 'Destination folder', 'Build manifest']) await press(page, action);
  const policy = page.get('select[aria-label="Destination conflict"]');
  await policy.setValue('replace');
  expect(enabled(page, 'Copy verified files')).toBe(false);
  for (const change of ['Source folder', 'Destination folder', 'Build manifest']) {
    await press(page, 'Review');
    expect(page.text()).toContain('x.txt');
    expect(enabled(page, 'Copy verified files')).toBe(false);
    await page.get('input[type="checkbox"]').setValue(true);
    expect(enabled(page, 'Copy verified files')).toBe(true);
    await press(page, change);
    expect(enabled(page, 'Copy verified files')).toBe(false);
  }
  let resolve!: (p: unknown) => void;
  answers.reviewTransfer = () => new Promise((done) => (resolve = done));
  await button(page, 'Review').trigger('click');
  await policy.setValue('skip');
  await policy.setValue('replace');
  resolve(result);
  await flushPromises();
  expect(page.text()).not.toContain('x.txt');
  expect(enabled(page, 'Copy verified files')).toBe(false);
  answers.reviewTransfer = () => result;
  await press(page, 'Review');
  await page.get('input[type="checkbox"]').setValue(true);
  await press(page, 'Copy verified files');
  expect(bridge.call).toHaveBeenCalledWith('receiveTransfer', expect.objectContaining({ replacements: result.replacements }));
  expect(enabled(page, 'Copy verified files')).toBe(false);
});

it('stops after the current group, preserving the manifest for recovery', async () => {
  const entries = Array.from({ length: 18 }, (_, i) => ({ relativePath: String(i), bytes: 2 }));
  answers.buildTransferManifest = () => ({ sessionId: 'same', totalFiles: 18, totalBytes: 36, entries });
  let finish!: (r: unknown) => void;
  answers.receiveTransfer = () => new Promise((resolve) => (finish = resolve));
  const page = mount(FilesView, { props: { section: 'transfer-manifest' } });
  for (const name of ['Source folder', 'Destination folder', 'Build manifest', 'Copy verified files', 'Stop after this group'])
    await press(page, name);
  finish({ copiedFiles: 16 });
  await flushPromises();
  expect(page.text()).toContain('16 of 18 checked');
  expect(page.text()).toContain('Stopped');
  const sent = () => bridge.call.mock.calls.filter(([name]) => name === 'receiveTransfer').map(([, args]) => args.manifest);
  expect(sent()).toEqual([{ sessionId: 'same', totalFiles: 16, totalBytes: 32, entries: entries.slice(0, 16) }]);
  answers.receiveTransfer = ({ manifest }) =>
    (manifest as { totalFiles: number }).totalFiles === 16 ? { alreadyVerifiedFiles: 16 } : { copiedFiles: 2 };
  await press(page, 'Copy verified files');
  expect(page.text()).toContain('2 copied, 16 already verified');
  expect(sent().at(-1)).toEqual({ sessionId: 'same', totalFiles: 2, totalBytes: 4, entries: entries.slice(16) });
});

it('explains archive extraction scope, including empty selections, and clears old checks', async () => {
  const page = mount(FilesView, { props: { section: 'archives', routeSerial: 1 } });
  answers.pickFiles = () => [{ handle: 'z', name: 'files.zip' }];
  answers.listArchive = () => ({ entries: [{ path: 'a/', isDir: true }, { path: 'a/one' }, { path: 'b' }] });
  answers.extractArchive = () => ({ extractedFiles: 1 });
  await press(page, 'Batch Rename');
  await page.setProps({ routeSerial: 2 });
  await press(page, 'Choose an archive');
  expect(enabled(page, 'Extract all')).toBe(false);
  answers.pickFolder = () => null;
  await press(page, 'Extract into');
  expect(enabled(page, 'Extract all')).toBe(false);
  answers.pickFolder = () => ({ grant: 'g1', name: 'folder 1' });
  await press(page, 'Extract into');
  await press(page, 'List');
  expect(page.text()).toContain('folder 1');
  expect(page.text()).toContain('includes its contents');
  const [parent, child] = page.findAll('input[type="checkbox"]');
  for (const [box, selected] of [
    [child!, 'a/one'],
    [parent!, 'a/'],
  ] as const) {
    await box.setValue(true);
    await press(page, 'Extract selected (1)');
    expect(bridge.call).toHaveBeenLastCalledWith('extractArchive', { handle: 'z', destination: 'g1', selected: [selected] });
    await box.setValue(false);
    expect(enabled(page, 'Extract all')).toBe(true);
  }
  await press(page, 'Extract all');
  expect(bridge.call).toHaveBeenLastCalledWith('extractArchive', { handle: 'z', destination: 'g1', selected: [] });
  await child!.setValue(true);
  answers.pickFiles = () => [{ handle: 'b', name: 'new.zip' }];
  await press(page, 'Choose an archive');
  expect(page.findAll('input[type="checkbox"]')).toHaveLength(0);
  expect(enabled(page, 'Extract all')).toBe(true);
});

it('retains a paged, safe sync outcome and compares the same pair again', async () => {
  answers.compareFolders = () => ({ summary: { changed: 1 }, entries: [{ relativePath: 'old.txt', status: 'changed' }] });
  answers.planSync = () => plan({ copyCount: 1 });
  answers.applySync = () => ({
    copiedCount: 1,
    resumedFromCheckpoint: 3,
    keptBothCount: 0,
    deletedCount: 0,
    conflictCount: 1,
    skippedCount: 199,
    failedCount: 1,
    remainingCount: 2,
    items: [
      { status: 'copied', relativePath: 'done.txt' },
      { status: 'conflict', relativePath: 'sub/file', detail: 'private', savedPaths: ['private'] },
      { status: 'failed', relativePath: '/private/error' },
      ...many('skip', 199).map((i) => ({ ...i, status: 'skipped' })),
    ],
  });
  const page = await syncPage();
  await press(page, 'Compare Folders');
  await press(page, 'Compare');
  expect(page.text()).toContain('old.txt');
  await press(page, 'Sync Folders');
  await press(page, 'Preview');
  await press(page, 'Sync');
  expect(enabled(page, 'Sync')).toBe(false);
  expect(page.text()).toContain('3 already done');
  expect(page.text()).toContain('2 remaining');
  expect(page.text()).toContain('sub/file');
  expect(page.text()).not.toContain('private');
  expect(page.text()).not.toContain('done.txt');
  expect(lines(page)).toBe(200);
  await press(page, 'Show more');
  expect(lines(page)).toBe(201);
  await press(page, 'Preview');
  expect(page.text().indexOf('1 to copy')).toBeLessThan(page.text().indexOf('Last sync'));
  answers.planSync = () => {
    throw new Error('failed preview');
  };
  await press(page, 'Preview');
  expect(enabled(page, 'Sync')).toBe(false);
  await press(page, 'Compare Folders');
  expect(page.text()).not.toContain('old.txt');
  await press(page, 'Sync Folders');
  await press(page, 'Compare again');
  expect(picked).toBe(2);
  expect(page.text()).toContain('old.txt');
  await press(page, 'Sync Folders');
  await press(page, 'To');
  expect(page.text()).not.toContain('2 remaining');
});

it('consumes approval even on failure and ignores a late result for another pair', async () => {
  answers.planSync = () => plan({ deleteCount: 1 });
  answers.applySync = () => {
    throw new Error('private');
  };
  const page = await syncPage();
  const boxes = page.findAll('input[type="checkbox"]');
  await boxes[0]!.setValue(true);
  await boxes[1]!.setValue(true);
  await press(page, 'Preview');
  await press(page, 'Sync');
  expect(enabled(page, 'Sync')).toBe(false);
  expect(boxes[1]!.element).toHaveProperty('checked', false);
  expect(page.text()).toContain('Preview again');
  expect(page.text()).not.toContain('private');
  let done!: (value: unknown) => void;
  answers.applySync = () => new Promise((resolve) => (done = resolve));
  await boxes[1]!.setValue(true);
  await press(page, 'Preview');
  await button(page, 'Sync').trigger('click');
  await press(page, 'From');
  done({
    copiedCount: 0,
    resumedFromCheckpoint: 0,
    keptBothCount: 0,
    deletedCount: 1,
    conflictCount: 0,
    skippedCount: 0,
    failedCount: 0,
    remainingCount: 1,
  });
  await flushPromises();
  expect(page.text()).not.toContain('1 remaining');
  expect(boxes[1]!.element).toHaveProperty('checked', false);
});
