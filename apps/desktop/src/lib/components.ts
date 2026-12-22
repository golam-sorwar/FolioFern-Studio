/** Optional local models for translation and pictures, and which of them are on this computer. */
import type { Component } from '@/bindings/Component';
import type { Components } from '@/bindings/Components';
import { computed, ref, shallowRef } from 'vue';
import { call } from './bridge';

export const components = shallowRef<Components | null>(null);
export async function refreshComponents(): Promise<void> {
  components.value = await call('components');
}
/** The part of the settings that something else asked to see. */
export const settingsAt = ref('');

const byId = computed(() => new Map((components.value?.known ?? []).map((c) => [c.id, c])));
export const component = (id: string): Component | undefined => byId.value.get(id);
export const stateOf = (id: string): 'ready' | 'problem' | 'missing' => {
  const i = components.value?.installed.find((x) => x.id === id);
  return !i ? 'missing' : i.problem ? 'problem' : 'ready';
};
export const size = (c: Component): number => c.files.reduce((n, f) => n + f.bytes, 0);

const directions = computed(() => (components.value?.known ?? []).filter((c) => c.kind === 'translate'));
/** Languages that can be translated from or to, by their English names. */
export const tongues = computed(() => {
  const m = new Map<string, string>();
  for (const c of directions.value) {
    const [from = '', to = ''] = c.id.split('-'),
      [first = '', second = ''] = c.name.split(' to ');
    m.set(from, first).set(to, second);
  }
  return [...m].map(([code, name]) => ({ code, name })).sort((a, z) => a.name.localeCompare(z.name));
});
/** The models that lead from one language to another: one, or two by way of English. */
export function route(from: string, to: string): string[] | null {
  if (from === to) return null;
  const direct = `${from}-${to}`;
  if (byId.value.has(direct)) return [direct];
  const two = [`${from}-en`, `en-${to}`];
  return two.every((i) => byId.value.has(i)) ? two : null;
}
/** The first direction that could be used right now. */
export const usable = (): [string, string] | null => {
  const c = directions.value.find((d) => stateOf(d.id) === 'ready');
  const [from, to] = c?.id.split('-') ?? [];
  return from && to ? [from, to] : null;
};
