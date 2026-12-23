/** The recognition models the application knows, and which of them are on this computer. */
import type { InstalledModel } from '@/bindings/InstalledModel';
import type { LanguageModel } from '@/bindings/LanguageModel';
import type { Languages } from '@/bindings/Languages';
import type { OcrChoice } from '@/bindings/OcrChoice';
import type { OcrProfile } from '@/bindings/OcrProfile';
import type { Tier } from '@/bindings/Tier';
import { computed, shallowRef } from 'vue';
import { call } from './bridge';

export const languages = shallowRef<Languages | null>(null);
export async function refreshLanguages(): Promise<void> {
  languages.value = await call('languages');
}

const byId = computed(() => new Map((languages.value?.models ?? []).map((m) => [m.id, m])));
export const model = (id: string): LanguageModel | undefined => byId.value.get(id);
export const languageName = (id: string): string => model(id)?.name ?? id;

const copies = computed(() => {
  const m = new Map<string, InstalledModel[]>();
  for (const i of languages.value?.installed ?? []) m.set(i.id, [...(m.get(i.id) ?? []), i]);
  return m;
});
export const copiesOf = (id: string): InstalledModel[] => copies.value.get(id) ?? [];
/** Models offered as reading languages: listed ones, and files added on this computer. */
export const offered = (m: LanguageModel): boolean =>
  m.kind !== 'helper' && (m.files.length > 0 || copiesOf(m.id).some((i) => i.ours));
export const offeredModel = (id: string): boolean => {
  const m = model(id);
  return !!m && offered(m);
};
/** Whether recognition can use a language with the chosen kind of file. */
export const isReady = (id: string, profile: OcrProfile = 'any'): boolean =>
  copiesOf(id).some((i) => !i.problem && (profile === 'any' || i.tier === profile));

export const tierName: Record<Tier, string> = {
  fast: 'Fast',
  accurate: 'Accurate',
  standard: 'Standard',
  own: 'Own file',
};
export const profiles: [OcrProfile, string][] = [
  ['any', 'Whatever is installed'],
  ['fast', 'Fast'],
  ['accurate', 'Accurate'],
  ['own', 'My own files'],
];

/** Every word must be part of a name, a tag, the script or the identifier. */
export function search(list: LanguageModel[], text: string): LanguageModel[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return list;
  const rank = (m: LanguageModel) => {
    const own = [m.id, m.name, m.native, ...m.tags].map((x) => x.toLowerCase());
    if (!words.every((w) => own.some((x) => x.includes(w)) || m.script.toLowerCase().includes(w))) return 0;
    const all = words.join(' ');
    return own.includes(all) ? 3 : own.some((x) => x.startsWith(all)) ? 2 : 1;
  };
  return list
    .map((m): [LanguageModel, number] => [m, rank(m)])
    .filter((x) => x[1])
    .sort((a, z) => z[1] - a[1])
    .map((x) => x[0]);
}

export type Shelf = 'ready' | 'problem' | 'missing';
export function shelf(m: LanguageModel): Shelf {
  const c = copiesOf(m.id);
  return !c.length ? 'missing' : c.some((i) => !i.problem) ? 'ready' : 'problem';
}

/** The latest choices first, without repeating any. */
export const remembered = (now: string[], before: string[], most = 8): string[] =>
  [...new Set([...now, ...before])].slice(0, most);

/** Settings for some pages, kept as text so a form can hold them: `pages|languages|turn`. */
export const writeChoice = (c: { pages: string; languages: string[]; turn: string }): string =>
  [c.pages.replaceAll('|', ''), c.languages.join('+'), c.turn].join('|');
export function readChoice(t: string): { pages: string; languages: string[]; turn: string } {
  const [pages = '', languages = '', turn = ''] = t.split('|');
  return { pages, languages: languages.split('+').filter(Boolean), turn };
}
export const choices = (list: string[]): OcrChoice[] =>
  list
    .map(readChoice)
    .filter((c) => c.pages.trim() && (c.languages.length || c.turn))
    .map((c) => ({ pages: c.pages.trim(), languages: c.languages, ...(c.turn ? { turn: Number(c.turn) } : {}) }));
