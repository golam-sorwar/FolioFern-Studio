<script setup lang="ts">
import { onMounted, ref } from 'vue';
import { call } from '@/lib/bridge';
import { addFont, loadFonts } from '@/lib/fonts';
import { report } from '@/lib/store';
const files = ref<string[]>([]);
const load = () =>
  call('addedFonts').then((l) => {
    files.value = l;
  }, report);
async function add() {
  if (await addFont()) await load();
}
async function remove(name: string) {
  try {
    await call('removeFont', { name });
    loadFonts(true);
  } catch (e) {
    report(e);
  }
  await load();
}
onMounted(load);
</script>
<template>
  <section class="fonts" aria-label="Your fonts">
    <div class="head">
      <div>
        <h3>Your fonts</h3>
        <p>Font files you add are kept with this app and offered when you edit or add text.</p>
      </div>
      <button type="button" class="btn" @click="add">Add a font file…</button>
    </div>
    <ul v-if="files.length">
      <li v-for="f in files" :key="f">
        <span>{{ f }}</span><button type="button" class="link" :aria-label="`Remove ${f}`" @click="remove(f)">Remove</button>
      </li>
    </ul>
  </section>
</template>
<style scoped>
.fonts {
  display: grid;
  gap: 10px;
}
.head,
li {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 24px;
}
.head p {
  color: var(--muted);
  font-size: 13px;
  max-width: 46ch;
}
.head .btn {
  flex: none;
}
ul {
  list-style: none;
  margin: 0;
  padding: 0;
}
li {
  min-height: 34px;
  border-top: 1px solid var(--line);
  font-size: 13px;
}
li span {
  overflow-wrap: anywhere;
}
</style>
