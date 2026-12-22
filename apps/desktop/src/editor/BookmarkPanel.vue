<script setup lang="ts">
/** Bookmarks as a tree that can be searched, renamed, moved and pointed elsewhere. */
import { computed, inject, nextTick, ref, useTemplateRef } from 'vue';
import type { OutlineItem } from '@/bindings/OutlineItem';
import AppIcon from '@/components/AppIcon.vue';
import { editorKey } from '@/lib/editor';
import { flatten, indent, outdent, remove, shift, type Row } from '@/lib/outline';
const ed = inject(editorKey)!,
  box = useTemplateRef<HTMLElement>('box'),
  naming = ref(''),
  query = ref(''),
  chosen = ref(-1),
  title = ref('');
const rows = computed(() => flatten(ed.info.value.outline));
const shown = computed(() => {
  const q = query.value.trim().toLowerCase();
  return q ? rows.value.filter((r) => r.item.title.toLowerCase().includes(q)) : rows.value;
});
const now = computed(() => rows.value[chosen.value]);
function choose(r: Row) {
  chosen.value = r.at;
  title.value = r.item.title;
  if (r.item.page !== null) ed.goTo(r.item.page, r.item.top ?? 0);
}
/** Writes a changed tree and keeps the same bookmark chosen. */
async function write(next: { items: OutlineItem[]; at: number } | null) {
  if (!next || !(await ed.edit({ op: 'set-outline', items: next.items }))) return;
  chosen.value = next.at;
  await nextTick();
  box.value?.querySelector<HTMLElement>('.mark.on .go')?.focus();
}
function change(patch: Partial<OutlineItem>) {
  const items = JSON.parse(JSON.stringify(ed.info.value.outline)) as OutlineItem[],
    r = flatten(items)[chosen.value];
  if (!r) return;
  Object.assign(r.item, patch);
  void write({ items, at: chosen.value });
}
async function add() {
  const t = naming.value.trim();
  if (!t) return;
  const items = [...ed.info.value.outline, { title: t, page: ed.current.value, children: [] }];
  if (await ed.edit({ op: 'set-outline', items })) naming.value = '';
}
</script>
<template>
  <div ref="box" class="outline scroll">
    <input v-if="rows.length > 5" v-model="query" class="input" aria-label="Find a bookmark" placeholder="Find a bookmark" />
    <p v-if="!rows.length" class="muted">No bookmarks yet.</p>
    <p v-else-if="!shown.length" class="muted">No match.</p>
    <div
      v-for="r in shown"
      :key="r.at"
      class="mark"
      :class="{ on: r.at === chosen }"
      :style="{ paddingLeft: query ? 0 : `${Math.min(r.depth, 6) * 12}px` }"
    >
      <button
        type="button"
        class="grow clip go"
        :title="r.item.url ?? r.item.title"
        :aria-current="r.at === chosen || undefined"
        @click="choose(r)"
        @keydown.up.alt.prevent="chosen === r.at && write(shift(ed.info.value.outline, r.at, -1))"
        @keydown.down.alt.prevent="chosen === r.at && write(shift(ed.info.value.outline, r.at, 1))"
        @keydown.right.alt.prevent="chosen === r.at && write(indent(ed.info.value.outline, r.at))"
        @keydown.left.alt.prevent="chosen === r.at && write(outdent(ed.info.value.outline, r.at))"
        @keydown.delete.stop="chosen === r.at && write({ items: remove(ed.info.value.outline, r.at), at: -1 })"
      >
        {{ r.item.title || 'No name' }}
      </button>
    </div>
    <form v-if="now" class="stack" @submit.prevent="change({ title: title.trim() })">
      <input v-model="title" class="input" aria-label="Bookmark name" />
      <button type="submit" class="btn" :disabled="ed.busy.value || !title.trim() || title.trim() === now.item.title">
        Rename
      </button>
      <div class="tools" role="group" aria-label="Move bookmark">
        <button
          v-for="[label, icon, run] in [
            ['Move up', 'up', () => shift(ed.info.value.outline, chosen, -1)],
            ['Move down', 'down', () => shift(ed.info.value.outline, chosen, 1)],
            ['One level up', 'left', () => outdent(ed.info.value.outline, chosen)],
            ['One level down', 'chevron', () => indent(ed.info.value.outline, chosen)],
          ] as const"
          :key="label"
          type="button"
          class="icon-btn"
          :aria-label="label"
          :title="label"
          :disabled="ed.busy.value || !run()"
          @click="write(run())"
        >
          <AppIcon :name="icon" :size="16" /></button
        ><button
          type="button"
          class="icon-btn"
          :aria-label="`Remove bookmark ${now.item.title}`"
          title="Remove"
          :disabled="ed.busy.value"
          @click="write({ items: remove(ed.info.value.outline, chosen), at: -1 })"
        >
          <AppIcon name="trash" :size="16" />
        </button>
      </div>
      <button
        type="button"
        class="btn"
        :disabled="ed.busy.value || (now.item.page === ed.current.value && !now.item.top)"
        @click="change({ page: ed.current.value, top: undefined, url: undefined })"
      >
        Point to page {{ ed.current.value + 1 }}
      </button>
    </form>
    <form class="stack" @submit.prevent="add">
      <input
        v-model="naming"
        class="input"
        :placeholder="`Name for page ${ed.current.value + 1}`"
        aria-label="New bookmark name"
      /><button type="submit" class="btn" :disabled="!naming.trim() || ed.busy.value">Add bookmark</button>
    </form>
  </div>
</template>
<style scoped>
.outline {
  flex: 1;
  padding: 6px 10px 14px;
  font-size: 13px;
}
.stack {
  margin-top: 12px;
  gap: 8px;
}
.stack + .stack {
  padding-top: 12px;
  border-top: 1px solid var(--line);
}
.mark {
  border-radius: 8px;
}
.mark:hover {
  background: var(--sunken);
}
.mark.on {
  background: var(--tint);
  color: var(--tint-ink);
}
.go {
  width: 100%;
  text-align: left;
  min-height: 32px;
  padding: 0 6px;
}
.tools {
  display: flex;
  justify-content: space-between;
}
.tools .icon-btn {
  width: 28px;
  height: 28px;
}
</style>
