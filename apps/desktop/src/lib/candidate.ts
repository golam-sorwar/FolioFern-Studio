/** A result produced quietly in the background while settings change, saved byte for byte on request. */
import { computed, onUnmounted, ref } from 'vue';
import type { FfError } from '@/bindings/FfError';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import type { OutputFile } from '@/bindings/OutputFile';
import type { Saved } from '@/bindings/Saved';
import { asError, call } from './bridge';
import { explain } from './format';
import { dropJob, finished, notify, report, settings, track } from './store';

export interface Wish {
  file: OpenedFile;
  steps: Operation[];
  pattern: string;
  extras?: OpenedFile[];
}
/** Another way to make and save a result, for documents that are open for writing. */
export interface Source {
  start(): Promise<string>;
  /** Saves the results of a job. Nothing when they are out of date. */
  save(job: string, grant: string): Promise<Saved[] | null>;
}
export function useCandidate(wish: () => Wish | Source | null, delay = 350) {
  const outputs = ref<OutputFile[]>([]),
    output = computed({
      get: () => outputs.value[0] ?? null,
      set: (o: OutputFile | null) => {
        outputs.value = o ? [o] : [];
      },
    }),
    error = ref<FfError | null>(null),
    working = ref(false),
    saving = ref(false);
  let timer = 0,
    round = 0,
    live = '',
    kept = '',
    source: Source | null = null;
  const drop = (j: string) => {
    if (j) void dropJob(j);
  };

  const started = (w: Wish) =>
    call('start', {
      request: {
        schema: 1,
        inputs: [{ handle: w.file.handle, revision: w.file.revision }],
        extras: w.extras?.map((f) => ({ handle: f.handle, revision: f.revision })),
        steps: w.steps,
        pattern: w.pattern,
        resource: settings.resource,
      },
    });

  async function make(): Promise<void> {
    const w = wish(),
      mine = ++round;
    clearTimeout(timer);
    drop(live);
    live = '';
    if (!w) {
      working.value = false;
      outputs.value = [];
      return;
    }
    working.value = true;
    error.value = null;
    try {
      const id = 'start' in w ? await w.start() : await started(w);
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
      outputs.value = s.items.flatMap((i) => i.outputs);
      source = 'start' in w ? w : null;
      // The previous result stays available until its replacement exists.
      drop(kept);
      kept = id;
      live = '';
    } catch (e) {
      if (mine === round) {
        error.value = asError(e);
        outputs.value = [];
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
      const many = source ? outputs.value.length : 1;
      const g = many > 1 ? await call('pickFolder') : await call('pickSave', { name: o.name });
      if (!g) return null;
      const all = source
        ? await source.save(kept, g.grant)
        : await call('saveDrafts', { handles: [o.handle], grant: g.grant, conflict: 'number' });
      if (!all) {
        notify('Not saved', 'Something changed since this was made. Look at the new version and save again', 'error');
        void make();
        return null;
      }
      const r = all.find((x) => x.error) ?? all[0];
      if (r?.error) {
        const x = explain(r.error);
        notify(x.title, x.next, 'error');
        return null;
      }
      const f = r?.file;
      if (!f) return null;
      notify(many > 1 ? `${many} files saved` : 'Saved', many > 1 ? g.name : f.name, 'info', {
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
    outputs,
    job: () => kept,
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

/** Runs steps once and saves the single result where the person chooses. Returns true only when saved. */
export async function exportOnce(handle: string, steps: Operation[], name: string, extras: string[] = []): Promise<boolean> {
  try {
    const g = await call('pickSave', { name });
    if (!g) return false;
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
      return false;
    }
    const r = (await call('saveDrafts', { handles: [o.handle], grant: g.grant, conflict: 'number' }))[0];
    let saved = false;
    if (r?.error) {
      const x = explain(r.error);
      notify(x.title, x.next, 'error');
    } else if (r?.file) {
      notify('Saved', r.file.name);
      saved = true;
    }
    void dropJob(id);
    return saved;
  } catch (e) {
    report(e);
    return false;
  }
}
