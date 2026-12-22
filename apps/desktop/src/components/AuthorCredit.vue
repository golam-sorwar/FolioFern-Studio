<script setup lang="ts">
/** The author's name in the sidebar. The browser opens only when a person activates it. */
import { ref } from 'vue';
import { call } from '@/lib/bridge';
import { copyText } from '@/lib/clipboard';
import { notify } from '@/lib/store';
defineProps<{ compact: boolean }>();
const site = 'https://golamsorwar.com/';
const busy = ref(false);
async function visit() {
  // Holding Enter repeats the click; one activation opens one page.
  if (busy.value) return;
  busy.value = true;
  try {
    await call('openWebsite');
  } catch {
    notify('The browser didn’t open', site, 'error', {
      label: 'Copy link',
      run: () => void copyText(site).then((ok) => ok && notify('Link copied', site)),
    });
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <a
    class="credit"
    :class="{ compact }"
    :href="site"
    rel="noreferrer noopener"
    draggable="false"
    :title="compact ? '© Golam Sorwar' : undefined"
    :aria-label="compact ? '© Golam Sorwar' : undefined"
    @click.prevent="visit"
    @auxclick.prevent
    @contextmenu.prevent
    >{{ compact ? '©' : '© Golam Sorwar' }}</a
  >
</template>
<style scoped>
.credit {
  display: flex;
  align-items: center;
  height: 28px;
  padding: 0 10px;
  border-radius: var(--r);
  color: var(--muted);
  font-size: 12.5px;
  text-decoration: underline;
  text-decoration-color: transparent;
  text-underline-offset: 3px;
  white-space: nowrap;
  cursor: pointer;
  transition:
    color var(--fast),
    text-decoration-color var(--fast);
}
.credit:hover {
  color: var(--ink);
  text-decoration-color: currentColor;
}
.compact {
  justify-content: center;
  padding: 0;
  font-size: 15px;
}
</style>
