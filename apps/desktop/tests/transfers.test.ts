import { describe, expect, it, vi } from 'vitest';
import type { TransferStatus } from '@/bindings/TransferStatus';
import { call } from '@/lib/bridge';
import { moving, outcome, progress, refreshTransfers, stateName, transfers } from '@/lib/transfers';

vi.mock('@/lib/bridge', async (real) => ({ ...(await real<object>()), call: vi.fn() }));

const t = (more: Partial<TransferStatus>): TransferStatus => ({
  id: 'a',
  from: 'card',
  to: 'disk',
  remove: false,
  state: 'running',
  why: null,
  files: 10,
  bytes: 10_000_000,
  done: 4,
  failed: 0,
  skipped: 0,
  copiedBytes: 4_000_000,
  leftOut: 0,
  current: null,
  speed: null,
  left: null,
  ...more,
});
describe('transfers', () => {
  it('show speed and time only when they are known', () => {
    expect(progress(t({}))).toBe('4 of 10 files · 4 MB of 10 MB');
    expect(progress(t({ speed: 2_000_000, left: 40 }))).toBe(
      '4 of 10 files · 4 MB of 10 MB · 2 MB a second · about 40 seconds left',
    );
  });
  it('say what became of every file', () => {
    expect(outcome(t({ state: 'cancelled', failed: 1, skipped: 1, leftOut: 2 }))).toBe(
      '2 files compared and complete, 1 failed, 1 skipped, 6 not copied, 2 left out.',
    );
    expect(outcome(t({ state: 'halted', why: { code: 'diskFull' } }))).toMatch(/^The disk is full\. .*Go on/);
  });
  it('that wait for a drive keep nobody from closing the window', () => {
    expect((['waiting', 'running', 'paused', 'stopping'] as const).every(moving)).toBe(true);
    expect(moving('halted') || moving('completed')).toBe(false);
    expect(stateName(t({ remove: true }))).toBe('Moving');
  });
  it('that end while the list is fetched stay ended', async () => {
    transfers.clear();
    transfers.set('old', t({ id: 'old' }));
    vi.mocked(call).mockImplementation(async (what: string) => {
      if (what !== 'transfers') return [];
      const list = [t({}), t({ id: 'old', done: 5 })];
      transfers.set('a', t({ state: 'completed', done: 10 }));
      return list;
    });
    await refreshTransfers();
    expect(transfers.get('a')?.state).toBe('completed');
    expect(transfers.get('old')?.done).toBe(5);
  });
});
