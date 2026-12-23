<script setup lang="ts">
/** Files that the chosen documents refer to, such as pictures. Nothing else is opened. */
import type { Kind } from '@/bindings/Kind';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import { report } from '@/lib/store';
const props = defineProps<{ about: { label: string; hint: string; kinds: Kind[] } }>();
const files = defineModel<OpenedFile[]>({ required: true });
async function pick() {
  try {
    const more = await call('pickFiles', { many: true, kinds: props.about.kinds });
    const list = [...files.value];
    for (const f of more) if (f.handle && !list.some((o) => o.name === f.name)) list.push(f);
    files.value = list;
  } catch (e) {
    report(e);
  }
}
</script>
<template>
  <div class="field">
    <span class="label">{{ about.label }}</span><button type="button" class="btn wide" @click="pick">
      <AppIcon name="plus" :size="18" />Choose files…
    </button>
    <ul v-if="files.length">
      <li v-for="f in files" :key="f.handle">
        <span class="clip">{{ f.name }}</span><button
          type="button"
          class="icon-btn"
          :aria-label="`Remove ${f.name}`"
          @click="files = files.filter((o) => o.handle !== f.handle)"
        >
          <AppIcon name="close" :size="16" />
        </button>
      </li>
    </ul>
    <span class="hint">{{ about.hint }}</span>
  </div>
</template>
<style scoped>
li {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
</style>
