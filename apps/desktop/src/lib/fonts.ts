/** Fonts that text can be set in, asked for once. */
import { computed, ref } from 'vue';
import { call } from './bridge';
import { report } from './store';

export const bundled = ['Liberation Sans', 'Liberation Serif', 'Liberation Mono'];
const listed = ref<string[]>([]);
let asked = false;
export const installed = computed(() => listed.value.filter((n) => !bundled.includes(n)));
export function loadFonts(again = false): void {
  if (asked && !again) return;
  asked = true;
  call('fonts').then(
    (l) => {
      listed.value = l;
    },
    (e) => {
      asked = false;
      report(e);
    },
  );
}
/** Lets the person choose a font file; gives the name of the font, or nothing. */
export async function addFont(): Promise<string | null> {
  const names = await call('addFont').catch((e: unknown) => {
    report(e);
    return null;
  });
  if (names) loadFonts(true);
  return names?.[0] ?? null;
}
/** A document font name without subset marks and joined words. */
export const nice = (n: string): string =>
  n
    .replace(/^[A-Z]{6}\+/, '')
    .replace(/(PS)?MT$/, '')
    .replace(/([a-z])([A-Z])/g, '$1 $2')
    .replace(/[-,_]+/g, ' ')
    .trim() || n;
