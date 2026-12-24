<script setup lang="ts">
/** The frame of a tool with a page of its own: work on the left, settings and results on the right. */
defineProps<{ title: string; summary: string }>();
</script>
<template>
  <div class="tool">
    <div class="work">
      <header>
        <h1>{{ title }}</h1>
        <p class="muted">{{ summary }}</p>
      </header>
      <slot />
    </div>
    <aside class="inspector scroll" aria-label="Settings"><slot name="side" /></aside>
  </div>
</template>
<style scoped>
.tool {
  height: 100%;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(240px, 320px);
  overflow: hidden;
}
.work {
  display: flex;
  flex-direction: column;
  gap: 18px;
  min-height: 0;
  min-width: 0;
  overflow: hidden;
  padding: 28px 32px 32px;
}
header {
  display: grid;
  gap: 4px;
  flex: none;
}
.inspector {
  min-height: 0;
  min-width: 0;
  padding: 28px 20px;
  background: var(--panel);
  border-left: 1px solid var(--line);
  overflow-y: auto;
  overflow-x: hidden;
}
@media (max-width: 1100px) {
  .tool {
    grid-template-columns: minmax(0, 1fr) minmax(220px, 288px);
  }
  .work {
    padding: 20px;
    gap: 14px;
  }
  .inspector {
    padding: 20px 16px;
  }
}
</style>
