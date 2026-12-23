/** Copies between folders that go on whichever view is open, and work that an unexpected end has interrupted. */
import type { FileState } from '@/bindings/FileState';
import type { Interrupted } from '@/bindings/Interrupted';
import type { LeftOutWhy } from '@/bindings/LeftOutWhy';
import type { TransferState } from '@/bindings/TransferState';
import type { TransferStatus } from '@/bindings/TransferStatus';
import type { Unfinished } from '@/bindings/Unfinished';
import { ref, shallowReactive } from 'vue';
import { call } from './bridge';
import { bytes, explain, plural, timeLeft } from './format';

export const transfers = shallowReactive(new Map<string, TransferStatus>());
export const interrupted = ref<Interrupted[]>([]);
export const unfinished = ref<Unfinished[]>([]);

export const over = (s: TransferState) => s === 'completed' || s === 'failed' || s === 'cancelled';
/** Whether it still does something, or will without being asked. */
export const moving = (s: TransferState) => !over(s) && s !== 'halted';

export async function refreshTransfers(): Promise<void> {
  const before = new Map(transfers);
  const [now, left, batches] = await Promise.all([call('transfers'), call('interruptedTransfers'), call('unfinished')]);
  // What was heard while the answer was on its way is newer. A quick transfer may have ended in that time.
  for (const t of now) if (transfers.get(t.id) === before.get(t.id)) transfers.set(t.id, t);
  interrupted.value = left;
  unfinished.value = batches;
}

const states: Record<TransferState, string> = {
  waiting: 'Waiting for another transfer',
  running: 'Copying',
  paused: 'Paused',
  stopping: 'Stopping',
  halted: 'Interrupted',
  completed: 'Finished',
  failed: 'Finished with problems',
  cancelled: 'Stopped',
};
export const stateName = (t: TransferStatus) => (t.state === 'running' && t.remove ? 'Moving' : states[t.state]);
/** Counts, speed and time, as far as each is known. */
export function progress(t: TransferStatus): string {
  const p = [`${t.done.toLocaleString()} of ${plural(t.files, 'file')}`, `${bytes(t.copiedBytes)} of ${bytes(t.bytes)}`];
  if (t.speed) p.push(`${bytes(t.speed)} a second`);
  if (t.left !== null) p.push(timeLeft(t.left));
  return p.join(' · ');
}
/** What the end of a transfer means for the files. */
export function outcome(t: TransferStatus): string {
  if (t.state === 'halted') {
    const x = t.why ? explain(t.why) : undefined;
    return `${x ? `${x.title}. ` : ''}The files that were copied are safe. Choose Go on when the folder is ready again.`;
  }
  const good = t.done - t.failed - t.skipped,
    all = [`${plural(good, 'file')} compared and complete`];
  if (t.failed) all.push(`${t.failed.toLocaleString()} failed`);
  if (t.skipped) all.push(`${t.skipped.toLocaleString()} skipped`);
  if (t.files > t.done) all.push(`${(t.files - t.done).toLocaleString()} not copied`);
  if (t.leftOut) all.push(`${t.leftOut.toLocaleString()} left out`);
  return `${all.join(', ')}.`;
}
export const fileState: Record<FileState, string> = {
  waiting: 'Waiting',
  copying: 'Copying',
  checking: 'Reading back',
  copied: 'Copied and compared',
  moved: 'Moved',
  kept: 'Copied, original kept',
  present: 'Already there',
  skipped: 'Skipped',
  failed: 'Failed',
};
export const leftOutWhy: Record<LeftOutWhy, string> = {
  link: 'Link to another place',
  special: 'Not an ordinary file',
  unreadable: 'Can’t be read',
  'too-deep': 'Too many folders inside each other',
  hidden: 'Hidden',
};
