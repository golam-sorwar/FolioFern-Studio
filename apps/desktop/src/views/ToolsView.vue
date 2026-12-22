<script setup lang="ts">
import { computed, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { openTool } from '@/lib/store';
import { findTools, groups } from '@/lib/tools';
const query = ref('');
const found = computed(() => findTools(query.value));
const sections = computed(() =>
  query.value.trim()
    ? [{ name: found.value.length ? 'Best matches' : 'Nothing found', list: found.value }]
    : groups.map((name) => ({ name, list: found.value.filter((t) => t.group === name) })),
);
</script>
<template>
  <div class="tools scroll">
    <header>
      <h1>All tools</h1>
      <label class="search"
        ><AppIcon name="search" :size="19" /><input
          v-model="query"
          class="input"
          type="search"
          placeholder="Search by what you want to do"
          aria-label="Search tools"
          @keydown.enter="found[0] && openTool(found[0].id)"
      /></label>
    </header>
    <section v-for="s in sections" :key="s.name">
      <h2>{{ s.name }}</h2>
      <p v-if="!s.list.length" class="muted">Try a simpler word, such as “shrink”, “join” or “scan”.</p>
      <ul>
        <li v-for="t in s.list" :key="t.id">
          <button type="button" @click="openTool(t.id)">
            <AppIcon :name="t.icon" :size="21" /><span class="grow"
              ><strong>{{ t.name }}</strong
              ><span>{{ t.summary }}</span></span
            >
          </button>
        </li>
      </ul>
    </section>
  </div>
</template>
<style scoped>
.tools {
  height: 100%;
  padding: 28px clamp(20px, 3.5vw, 48px) 40px;
  display: grid;
  gap: 28px;
  align-content: start;
}
.tools > * {
  max-width: 1120px;
  width: 100%;
  margin: 0 auto;
}
header {
  display: flex;
  align-items: center;
  gap: 20px;
  justify-content: space-between;
  flex-wrap: wrap;
}
.search {
  position: relative;
  width: min(380px, 100%);
}
.search svg {
  position: absolute;
  left: 11px;
  top: 10px;
  color: var(--faint);
}
.search .input {
  min-height: 40px;
  padding-left: 38px;
  border-radius: 12px;
}
section {
  display: grid;
  gap: 10px;
}
h2 {
  font-size: 15px;
  color: var(--muted);
}
ul {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(255px, 1fr));
  gap: 4px 12px;
  margin: 0 -10px;
}
li button {
  display: flex;
  align-items: flex-start;
  gap: 12px;
  width: 100%;
  padding: 10px;
  border-radius: 11px;
  text-align: left;
  transition: background var(--fast);
}
li button:hover {
  background: var(--panel);
  box-shadow: var(--shadow-1);
}
li svg {
  color: var(--action);
  flex: none;
  margin-top: 1px;
}
li .grow {
  display: grid;
}
li strong {
  font-weight: 550;
}
li span span {
  color: var(--muted);
  font-size: 13px;
  line-height: 1.35;
}
</style>
