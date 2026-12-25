/** One job of a tool page: started from its settings, shown in place, and dropped when the page goes. */
import { computed, onUnmounted, ref } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import { call } from './bridge';
import {
  dropJob,
  ended,
  finished,
  jobs,
  notify,
  report,
  running,
  settings,
  sourceProblem,
  track,
  underWay,
  unsaved,
} from './store';

export function sourceReady(file: OpenedFile): boolean {
  const issue = sourceProblem(file);
  if (!issue) return true;
  notify('Review the document again', issue, 'error');
  return false;
}

export function useJob(tab: string) {
  const job = ref(''),
    starting = ref(false);
  const outputs = computed(() => {
    const s = job.value ? jobs.get(job.value) : undefined;
    return s && ended(s.state) ? s.items.flatMap((i) => i.outputs) : [];
  });
  unsaved.set(tab, () => outputs.value.some((o) => !o.saved));
  running.set(tab, () => starting.value || underWay(job.value));
  const again = () => {
    if (job.value) void dropJob(job.value);
    job.value = '';
  };
  async function run(files: OpenedFile[], steps: Operation[], pattern: string): Promise<void> {
    if (!files.every(sourceReady)) return;
    starting.value = true;
    try {
      const id = await call('start', {
        request: {
          schema: 1,
          inputs: files.map((f) => ({ handle: f.handle, revision: f.revision })),
          steps,
          pattern,
          combine: files.length > 1,
          resource: settings.resource,
        },
      });
      await track(id);
      job.value = id;
      void finished(id).catch(report);
    } catch (e) {
      report(e);
    } finally {
      starting.value = false;
    }
  }
  onUnmounted(again);
  return { job, starting, outputs, run, again };
}
