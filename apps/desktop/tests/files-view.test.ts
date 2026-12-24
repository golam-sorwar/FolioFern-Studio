import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
const bridge = vi.hoisted(() => ({ call: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: bridge.call }));
import { underway } from '@/lib/updates';
import { notices } from '@/lib/store';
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
