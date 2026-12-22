/** Long lists are put on the page in portions, as far as somebody scrolls. */
import { computed, onBeforeUnmount, ref, useTemplateRef, watch, type Ref } from 'vue';

const PORTION = 150;
/** `end` names the element that stands after the last row. */
export function useSome<T>(all: Ref<T[]>, end: string): Ref<T[]> {
  const count = ref(PORTION),
    mark = useTemplateRef<HTMLElement>(end);
  let seen: IntersectionObserver | null = null;
  const stop = () => {
    seen?.disconnect();
    seen = null;
  };
  watch(
    [mark, count, () => all.value.length],
    ([el]) => {
      stop();
      if (!el || count.value >= all.value.length || typeof IntersectionObserver === 'undefined') return;
      seen = new IntersectionObserver((e) => {
        if (e.some((x) => x.isIntersecting)) count.value += PORTION;
      });
      seen.observe(el);
    },
    { flush: 'post' },
  );
  watch(
    () => all.value.length,
    (n, old) => {
      if (n < old && n <= PORTION) count.value = PORTION;
    },
  );
  onBeforeUnmount(stop);
  return computed(() => (all.value.length > count.value ? all.value.slice(0, count.value) : all.value));
}
