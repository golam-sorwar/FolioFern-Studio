/** Facts about an open document that are read when a panel needs them and again after every change. */
import { onUnmounted, shallowRef, watch } from 'vue';
import type { DetailKind } from '@/bindings/DetailKind';
import type { PdfDetails } from '@/bindings/PdfDetails';
import { call } from './bridge';
import type { Editor } from './editor';
import { report } from './store';

export function useDetails(ed: Editor, what: DetailKind, wanted: () => boolean = () => true) {
  const list = shallowRef<PdfDetails | null>(null);
  let round = 0,
    read = -1;
  async function load() {
    const version = ed.tab.session.version;
    if (!wanted() || read === version) return;
    const mine = ++round;
    read = version;
    try {
      const d = await call('details', { session: ed.id, what });
      if (mine === round) list.value = d;
    } catch (e) {
      if (mine !== round) return;
      read = -1;
      report(e);
    }
  }
  watch([() => ed.tab.session.version, wanted], () => void load(), { immediate: true });
  onUnmounted(() => {
    round++;
  });
  return list;
}
