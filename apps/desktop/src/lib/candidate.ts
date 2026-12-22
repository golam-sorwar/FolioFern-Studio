/** A result produced quietly in the background while settings change, saved byte for byte on request. */
import { computed, onUnmounted, ref } from 'vue';
import type { FfError } from '@/bindings/FfError';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import type { OutputFile } from '@/bindings/OutputFile';
import { asError, call } from './bridge';
import { explain } from './format';
import { dropJob, finished, notify, report, settings, track } from './store';

export interface Wish {
  file: OpenedFile;
  steps: Operation[];
  pattern: string;
  extras?: OpenedFile[];
}
export function useCandidate(wish: () => Wish | null, delay = 350) {
  const output = ref<OutputFile | null>(null),
    error = ref<FfError | null>(null),
    working = ref(false),
    saving = ref(false);
  let timer = 0,
    round = 0,
    live = '',
    kept = '';
  const drop = (j: string) => {
    if (j) void dropJob(j);
  };

  async function make(): Promise<void> {
    const w = wish(),
      mine = ++round;
    clearTimeout(timer);
    drop(live);
    live = '';
    if (!w) {
      working.value = false;
      output.value = null;
      return;
    }
    working.value = true;
    error.value = null;
    try {
      const id = await call('start', {
        request: {
          schema: 1,
          inputs: [{ handle: w.file.handle, revision: w.file.revision }],
          extras: w.extras?.map((f) => ({ handle: f.handle, revision: f.revision })),
          steps: w.steps,
          pattern: w.pattern,
          resource: settings.resource,
        },
      });
      if (mine !== round) {
        drop(id);
        return;
      }
      live = id;
      await track(id);
      const s = await finished(id);
      if (mine !== round) return;
      const item = s.items[0];
      error.value = item?.error ?? null;
      output.value = item?.outputs[0] ?? null;
      // The previous result stays available until its replacement exists.
      drop(kept);
      kept = id;
      live = '';
    } catch (e) {
      if (mine === round) {
        error.value = asError(e);
        output.value = null;
      }
    } finally {
      if (mine === round) working.value = false;
    }
  }
  /** Settings changed: the shown result is out of date until the next one arrives. */
  function touch(): void {
    round++;
    clearTimeout(timer);
    drop(live);
    live = '';
    working.value = true;
    timer = window.setTimeout(() => void make(), delay);
  }
  async function save(): Promise<OutputFile | null> {
    if (timer && working.value) await make();
    const o = output.value;
    if (!o) return null;
    saving.value = true;
    try {
      const g = await call('pickSave', { name: o.name });
      if (!g) return null;
      const r = (await call('saveDrafts', { handles: [o.handle], grant: g.grant, conflict: 'number' }))[0];
      if (r?.error) {
        const x = explain(r.error);
        notify(x.title, x.next, 'error');
        return null;
      }
      const f = r?.file;
      if (!f) return null;
      notify('Saved', f.name, 'info', {
        label: 'Show in folder',
        run: () => void call('revealOutput', { handle: f.handle }).catch(report),
      });
      return f;
    } catch (e) {
      report(e);
      return null;
    } finally {
      saving.value = false;
    }
  }
  onUnmounted(() => {
    round++;
    clearTimeout(timer);
    drop(live);
    drop(kept);
  });
  return {
    output,
    error,
    working,
    saving,
    touch,
    make,
    save,
    ready: computed(() => !!output.value && !working.value && !saving.value),
    stop: () => {
      round++;
      clearTimeout(timer);
      drop(live);
      live = '';
      working.value = false;
    },
  };
}

/** Runs steps once and saves the single result where the person chooses. */
export async function exportOnce(handle: string, steps: Operation[], name: string, extras: string[] = []): Promise<void> {
  try {
    const g = await call('pickSave', { name });
    if (!g) return;
    const id = await call('start', {
      request: {
        schema: 1,
        inputs: [{ handle, revision: '' }],
        extras: extras.map((h) => ({ handle: h, revision: '' })),
        steps,
        pattern: name.replace(/[{}]/g, ''),
      },
    });
    await track(id);
    const i = (await finished(id)).items[0],
      o = i?.outputs[0];
    if (!o) {
      if (i?.error) {
        const x = explain(i.error);
        notify(x.title, x.next, 'error');
      }
      return;
    }
    const r = (await call('saveDrafts', { handles: [o.handle], grant: g.grant, conflict: 'number' }))[0];
    if (r?.error) {
      const x = explain(r.error);
      notify(x.title, x.next, 'error');
    } else if (r?.file) notify('Saved', r.file.name);
    void dropJob(id);
  } catch (e) {
    report(e);
  }
}
