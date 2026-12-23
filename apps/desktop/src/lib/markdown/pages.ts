/** How an open document is printed and saved in other formats, for as long as it is open. */
import { reactive } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Warning } from '@/bindings/Warning';
import type { Source } from '../candidate';
import { problems, start, type Values } from '../tools';
import type { Desk } from './desk';
import { fields, plan } from './publish';

export interface Pages {
  values: Values;
  style: OpenedFile | null;
}
const all = new WeakMap<Desk, Pages>();
/** Sheets of the size that is usual where the person lives. */
const usual = () => (/^(en-(US|CA)|es-(MX|CO|CL|VE)|fr-CA)$/i.test(navigator.language) ? 'letter' : 'a4');
export function pagesOf(d: Desk): Pages {
  const had = all.get(d);
  if (had) return had;
  const p = reactive<Pages>({ values: { ...start(fields), paper: usual() }, style: null });
  all.set(d, p);
  return p;
}
export const wrongIn = (p: Pages): Record<string, string> => problems(fields, { ...p.values, to: 'pdf' });
/** Makes one format of the present text. `begun` hears when the text is settled and about to be taken. */
export function sourceOf(d: Desk, p: Pages, to: string, begun?: () => void, part?: [number, number]): Source {
  return {
    start: async () => {
      await d.flush();
      begun?.();
      const own = p.style ? [{ handle: p.style.handle, revision: p.style.revision }] : [];
      return d.stage(plan({ ...p.values, to }, 0, part).steps, own);
    },
    save: (job, grant) => d.saveStage(job, grant),
  };
}
/** What reaches over a margin, with its page and, when that is known, its line. Both are counted from 1. */
export interface Place {
  what: string;
  page: number;
  line: number | null;
}
export function spilled(all: Warning[]): Place[] {
  return all
    .filter((w) => w.code === 'md-overflow')
    .flatMap((w) => [...w.detail.matchAll(/page (\d+): ([^;(]+?)(?: \(line (\d+)\))?(?=;|$)/g)])
    .map((m) => ({ page: Number(m[1]), what: m[2]!.charAt(0).toUpperCase() + m[2]!.slice(1), line: m[3] ? Number(m[3]) : null }));
}
