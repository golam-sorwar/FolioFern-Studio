/** The folder whose documents are listed, shared by all tabs until the program ends. */
import { ref, shallowRef } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import { report } from '@/lib/store';
import { ask } from './desk';

export const folder = ref(''),
  folderName = ref(''),
  looking = ref(false),
  folderFiles = shallowRef<OpenedFile[]>([]);
export async function chooseFolder(): Promise<void> {
  try {
    const g = await call('pickFolder');
    if (!g) return;
    looking.value = true;
    const list = await ask<OpenedFile[]>({ act: 'folder', grant: g.grant });
    const old = folderFiles.value.map((f) => f.handle);
    [folder.value, folderName.value, folderFiles.value] = [g.grant, g.name, list];
    if (old.length) void call('forget', { handles: old }).catch(() => undefined);
  } catch (e) {
    report(e);
  } finally {
    looking.value = false;
  }
}
