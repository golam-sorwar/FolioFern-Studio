/** Pages on their way from one open document to another. */
import { shallowReactive, shallowRef } from 'vue';
import { ranges, type Editor } from './editor';
import { plural } from './format';
import { notify } from './store';

/** Editors of all open PDFs, by tab. */
export const editors = shallowReactive(new Map<string, Editor>());
export const carried = shallowRef<{ from: Editor; pages: Set<number> } | null>(null);

/** Copies pages into another document, and takes them out of the first one when they should move. */
export async function send(from: Editor, to: Editor, pages: Set<number>, after?: number, move = false): Promise<boolean> {
  if (!pages.size || from === to) return false;
  if (!(await from.settle()) || !(await to.settle())) return false;
  // Copied pages would take the marked content with them.
  if (from.marks.value.length) {
    notify('Remove the marked content first', `Areas marked for redaction in ${from.tab.title} can still be read.`, 'error');
    return false;
  }
  const list = ranges(pages),
    at = after ?? to.info.value.pages.length;
  if (!(await to.edit({ op: 'insert-from', input: 1, pages: list, after: at }, [from.id]))) {
    if (to.failure.value) notify('The pages were not copied', `Look at ${to.tab.title} for the reason.`, 'error');
    return false;
  }
  if (move && pages.size < from.info.value.pages.length) await from.edit({ op: 'delete-pages', pages: list });
  from.chosen.value = new Set();
  notify(`${plural(pages.size, 'page')} ${move ? 'moved' : 'copied'}`, to.tab.title);
  return true;
}
