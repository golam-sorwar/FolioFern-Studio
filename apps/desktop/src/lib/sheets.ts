/** The scanned pages of one tab. Scans stay as they are; every change is made on a copy, so it can be taken back. */
import { computed, onUnmounted, ref } from 'vue';
import type { FfError } from '@/bindings/FfError';
import type { Operation } from '@/bindings/Operation';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Point } from '@/bindings/Point';
import { call } from './bridge';
import { note } from './format';
import { cutting, shown, steps, untouched, type Edit, type Sheet } from './scan';
import { dropJob, finished, settings, track } from './store';

interface Made {
  file: OpenedFile | null;
  notes: string[];
  error: FfError | null;
}
/** Runs the steps of each file and opens the results as files of their own. */
async function make(list: { file: OpenedFile; steps: Operation[] }[]): Promise<Made[]> {
  const first = list[0];
  if (!first) return [];
  const id = await call('start', {
    request: {
      schema: 1,
      inputs: list.map((l) => ({ handle: l.file.handle, revision: l.file.revision })),
      steps: first.steps,
      exceptions: list.map((l, input) => ({ input, steps: l.steps })),
      pattern: '{stem}.png',
      resource: settings.resource,
    },
  });
  try {
    await track(id);
    const items = (await finished(id)).items;
    return await Promise.all(
      items.map(async (i) => {
        const o = i.outputs[0];
        return {
          file: o ? await call('useOutput', { handle: o.handle, keep: true }) : null,
          notes: o?.facts.warnings.map(note) ?? [],
          error: i.error,
        };
      }),
    );
  } finally {
    void dropJob(id);
  }
}

let count = 0;
export function useSheets() {
  const sheets = ref<Sheet[]>([]),
    /** Pages that were taken out, with the place they had. */
    gone = ref<{ sheet: Sheet; at: number }[]>([]),
    working = ref(0),
    mine = new Set<string>();
  let left = false;
  const forget = (handles: string[]) => {
    if (handles.length) void call('forget', { handles }).catch(() => undefined);
  };
  const keep = (f: OpenedFile) => {
    // The tab was closed while the page was on its way.
    if (left) forget([f.handle]);
    else mine.add(f.handle);
    return f;
  };
  const sheet = (file: OpenedFile | null, blank = false, whole: Sheet | null = null): Sheet => {
    if (file) keep(file);
    return { id: ++count, file, blank, edit: untouched(), clean: null, notes: [], earlier: null, whole };
  };
  const fail = (made: Made[]) => {
    const bad = made.find((m) => m.error)?.error;
    if (bad) throw bad;
  };
  async function busy<T>(n: number, f: () => Promise<T>): Promise<T> {
    working.value += n;
    try {
      return await f();
    } finally {
      working.value -= n;
    }
  }

  /** Changes how pages are put in order. A page whose change fails keeps its look. */
  const tidy = (list: Sheet[], change: Partial<Edit> | ((e: Edit) => Partial<Edit>)) =>
    busy(list.length, async () => {
      const work: { s: Sheet; edit: Edit; steps: Operation[] }[] = [];
      for (const s of list) {
        const edit = { ...s.edit, ...(typeof change === 'function' ? change(s.edit) : change) };
        if (!s.file) continue;
        if (steps(edit).length) work.push({ s, edit, steps: steps(edit) });
        else Object.assign(s, { edit, clean: null, notes: [] });
      }
      const made = await make(work.map((w) => ({ file: w.s.file!, steps: w.steps })));
      made.forEach((m, i) => {
        const w = work[i];
        if (m.file && w) Object.assign(w.s, { edit: w.edit, clean: keep(m.file), notes: m.notes });
      });
      fail(made);
    });

  /** Takes parts out of a page. They replace it, and the whole scan can be brought back. */
  const cut = (s: Sheet, parts: Point[][]) =>
    busy(1, async () => {
      const from = shown(s);
      if (!from || !parts.length) return [];
      const made = await make(parts.map((p) => ({ file: from, steps: cutting(p) })));
      if (made.some((m) => !m.file)) {
        forget(made.flatMap((m) => (m.file ? [m.file.handle] : [])));
        fail(made);
        return [];
      }
      const own = made.map((m) => sheet(m.file, false, s)),
        at = sheets.value.findIndex((x) => x.id === s.id);
      if (at < 0) return [];
      sheets.value.splice(at, 1, ...own);
      return sheets.value.slice(at, at + own.length);
    });
  /** Puts the whole scan back where its first part is. */
  function join(s: Sheet): void {
    const whole = s.whole;
    if (!whole) return;
    const at = sheets.value.findIndex((x) => x.whole?.id === whole.id),
      rest = sheets.value.filter((x) => x.whole?.id !== whole.id);
    rest.splice(at, 0, whole);
    sheets.value = rest;
  }
  function remove(list: Sheet[]): void {
    const ids = new Set(list.map((s) => s.id));
    sheets.value.forEach((s, at) => {
      if (ids.has(s.id) && s.file) gone.value.push({ sheet: s, at });
    });
    sheets.value = sheets.value.filter((s) => !ids.has(s.id));
  }
  function bringBack(): void {
    // From the first place to the last, so that each finds the neighbours it had.
    for (const g of [...gone.value].sort((a, b) => a.at - b.at)) sheets.value.splice(g.at, 0, g.sheet);
    gone.value = [];
  }
  onUnmounted(() => {
    left = true;
    forget([...mine]);
  });
  return {
    sheets,
    gone,
    working,
    sheet,
    tidy,
    cut,
    join,
    remove,
    bringBack,
    forget: (f: OpenedFile) => {
      mine.delete(f.handle);
      forget([f.handle]);
    },
    files: computed(() => sheets.value.flatMap((s) => shown(s) ?? [])),
    empty: computed(() => sheets.value.filter((s) => s.blank)),
    missing: computed(() => sheets.value.filter((s) => !s.file)),
  };
}
