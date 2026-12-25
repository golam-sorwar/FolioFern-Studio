<script lang="ts">
const dialogs: HTMLElement[] = [];
</script>
<script setup lang="ts">
import { onMounted, onUnmounted, useId, useTemplateRef } from 'vue';
import { modals } from '@/lib/shortcuts';
defineProps<{ title: string; /** As large as the window allows, for things to look at. */ wide?: boolean }>();
const emit = defineEmits<{ close: [] }>();
const box = useTemplateRef<HTMLElement>('box'),
  id = useId();
const before = document.activeElement as HTMLElement | null;
let dialog: HTMLElement;
function available(el: HTMLElement): boolean {
  if (el.matches(':disabled, input[type="hidden"]') || el.closest('[hidden], [inert]')) return false;
  for (let p: HTMLElement | null = el; p; p = p.parentElement) {
    const style = getComputedStyle(p);
    if (style.display === 'none' || style.visibility === 'hidden') return false;
    if (p instanceof HTMLDetailsElement && !p.open && !p.querySelector(':scope > summary')?.contains(el)) return false;
  }
  return true;
}
function stops() {
  return [
    ...dialog.querySelectorAll<HTMLElement>('button,input,select,textarea,a[href],summary,[tabindex],[contenteditable="true"]'),
  ]
    .filter((el) => el.tabIndex >= 0 && available(el))
    .sort((a, b) => (a.tabIndex || Infinity) - (b.tabIndex || Infinity));
}
function close() {
  if (dialogs.at(-1) === dialog) emit('close');
}
function tab(e: KeyboardEvent) {
  if (dialogs.at(-1) !== dialog || e.defaultPrevented) return;
  const s = stops();
  const active = document.activeElement as HTMLElement;
  if (!s.includes(active) || active === (e.shiftKey ? s[0] : s.at(-1))) {
    e.preventDefault();
    (e.shiftKey ? (s.at(-1) ?? dialog) : (s[0] ?? dialog)).focus();
  }
}
onMounted(() => {
  dialog = box.value!;
  dialogs.push(dialog);
  modals.open++;
  const s = stops();
  (s.find((el) => el.hasAttribute('autofocus')) ?? s[0] ?? dialog).focus();
});
onUnmounted(() => {
  modals.open--;
  const top = dialogs.at(-1) === dialog;
  dialogs.splice(dialogs.indexOf(dialog), 1);
  if (!top || (document.activeElement !== document.body && !dialog.contains(document.activeElement))) return;
  const previous = dialogs.at(-1);
  if (before?.isConnected && before !== document.body && (!previous || previous.contains(before)) && available(before))
    before.focus();
  else (previous ?? document.getElementById('main'))?.focus();
});
</script>
<template>
  <div class="veil" @pointerdown.self.prevent="close" @keydown.esc.stop="close">
    <div
      ref="box"
      class="dialog"
      :class="{ wide }"
      tabindex="-1"
      role="dialog"
      aria-modal="true"
      :aria-labelledby="id"
      @keydown.tab.stop="tab"
    >
      <h2 :id="id">{{ title }}</h2>
      <slot />
    </div>
  </div>
</template>
