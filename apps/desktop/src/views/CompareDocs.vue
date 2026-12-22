<script setup lang="ts">
/** Two PDFs side by side with linked scrolling, changed areas and changed words. */
import { computed, onUnmounted, ref, shallowRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { PageDifference } from '@/bindings/PageDifference';
import type { PdfInfo } from '@/bindings/PdfInfo';
import type { Session } from '@/bindings/Session';
import AppIcon from '@/components/AppIcon.vue';
import FileList from '@/components/FileList.vue';
import TileSurface from '@/components/TileSurface.vue';
import { call } from '@/lib/bridge';
import { plural } from '@/lib/format';
import { report } from '@/lib/store';
import { forget } from '@/lib/tiles';
const props = defineProps<{ files: OpenedFile[] }>();
const files = ref<OpenedFile[]>(props.files.slice(0, 2)),
  busy = ref(false),
  left = shallowRef<Session | null>(null),
  right = shallowRef<Session | null>(null),
  rows = shallowRef<PageDifference[] | null>(null),
  only = ref(true);
const at = ref(0),
  pane = ref<HTMLElement | null>(null);
const differs = (d: PageDifference) =>
  d.left === null || d.right === null || d.regions.length > 0 || d.added.length > 0 || d.removed.length > 0;
const changed = computed(() => rows.value?.filter(differs) ?? []),
  shown = computed(() => (only.value ? changed.value : (rows.value ?? []))),
  now = computed(() => shown.value[at.value]);
const pages = (s: Session | null) => (s?.info as PdfInfo | undefined)?.pages ?? [];
const room = ref(900),
  zoom = computed(() => {
    const p = pages(left.value)[0] ?? pages(right.value)[0];
    return p ? Math.min(1.5, Math.max(0.35, (room.value - 62) / 2 / p.width)) : 1;
  });
const sizes = new ResizeObserver((e) => {
  const w = e[0]?.contentRect.width;
  if (w) room.value = w + 40;
});
watch(pane, (p) => {
  sizes.disconnect();
  if (p) sizes.observe(p);
});
let gone = false;
async function run() {
  const [a, b] = files.value;
  if (!a || !b) return;
  busy.value = true;
  try {
    left.value = await call('open', { handle: a.handle });
    if (gone) return close();
    right.value = await call('open', { handle: b.handle });
    if (gone) return close();
    rows.value = await call('compare', { left: a.handle, right: b.handle });
    at.value = 0;
    only.value = changed.value.length > 0;
  } catch (e) {
    report(e);
    close();
  } finally {
    busy.value = false;
  }
}
function close() {
  for (const s of [left.value, right.value])
    if (s) {
      forget(s.session);
      void call('close', { session: s.session }).catch(() => undefined);
    }
  left.value = right.value = rows.value = null;
}
onUnmounted(() => {
  gone = true;
  sizes.disconnect();
  close();
});
</script>
<template>
  <div v-if="!rows" class="pick">
    <header>
      <h1>Compare documents</h1>
      <p class="muted">Add the earlier version first, then the later one.</p>
    </header>
    <FileList v-model="files" :kinds="['pdf']" many ordered title="Add two PDFs" /><button
      type="button"
      class="btn primary big"
      :disabled="busy || files.filter((f) => !f.error).length !== 2"
      @click="run"
    >
      {{ busy ? 'Comparing…' : files.length > 2 ? 'Keep just two files' : 'Compare' }}
    </button>
  </div>
  <div v-else class="compare">
    <aside class="list scroll">
      <div class="stack">
        <h2>{{ changed.length ? `${plural(changed.length, 'page')} changed` : 'No differences found' }}</h2>
        <p v-if="!changed.length" class="muted">Text and appearance match on every page.</p>
        <label v-if="changed.length" class="row"
          ><input v-model="only" type="checkbox" @change="at = 0" />Changed pages only</label
        >
      </div>
      <button v-for="(d, i) in shown" :key="i" type="button" :class="{ on: at === i }" @click="at = i">
        <strong>{{ d.left !== null ? `Page ${d.left + 1}` : `New page ${d.right! + 1}` }}</strong><span class="muted">{{
          d.left === null
            ? 'Added'
            : d.right === null
              ? 'Removed'
              : !differs(d)
                ? 'Same'
                : d.added.length || d.removed.length
                  ? 'Text changed'
                  : 'Appearance changed'
        }}</span>
      </button>
      <button type="button" class="link" @click="close">Compare other files</button>
    </aside>
    <div ref="pane" class="pane scroll">
      <template v-if="now"
        ><figure
          v-for="[s, p, name] in [
            [left, now.left, files[0]?.name],
            [right, now.right, files[1]?.name],
          ] as [Session | null, number | null, string][]"
          :key="name"
        >
          <figcaption class="clip">{{ name }}</figcaption>
          <TileSurface
            v-if="s && p !== null"
            :session="s.session"
            :version="s.version"
            :page="p"
            :width="pages(s)[p]!.width"
            :height="pages(s)[p]!.height"
            :zoom="zoom"
            :root="pane"
            :label="`${name}, page ${p + 1}`"
            ><i
              v-for="(r, k) in now.regions"
              :key="k"
              class="region"
              :style="{
                left: `${r.x * zoom - 3}px`,
                top: `${r.y * zoom - 3}px`,
                width: `${r.w * zoom + 6}px`,
                height: `${r.h * zoom + 6}px`,
              }"
          /></TileSurface>
          <div v-else class="none">This page isn’t in this version</div>
        </figure></template
      >
    </div>
    <aside class="words scroll stack">
      <template v-if="now && (now.removed.length || now.added.length)"
        ><template v-if="now.removed.length"
          ><h3><AppIcon name="minus" :size="16" />Removed text</h3>
          <p class="removed selectable">{{ now.removed.join(' ') }}</p></template
        ><template v-if="now.added.length"
          ><h3><AppIcon name="plus" :size="16" />Added text</h3>
          <p class="added selectable">{{ now.added.join(' ') }}</p></template
        ></template
      >
      <p v-else class="muted">No words changed on this page.</p>
      <p class="hint">Outlined areas look different. Always read important documents yourself.</p>
    </aside>
  </div>
</template>
<style scoped>
.pick {
  height: 100%;
  display: flex;
  flex-direction: column;
  gap: 18px;
  padding: 28px 32px;
}
.pick > .btn {
  align-self: flex-end;
}
.compare {
  height: 100%;
  display: grid;
  grid-template-columns: 190px minmax(0, 1fr) 250px;
}
aside {
  padding: 20px 14px;
  background: var(--panel);
}
.list {
  border-right: 1px solid var(--line);
  display: grid;
  gap: 3px;
  align-content: start;
}
.words {
  border-left: 1px solid var(--line);
  padding: 20px;
}
.list > button:not(.link) {
  display: grid;
  text-align: left;
  padding: 8px 10px;
  border-radius: var(--r);
  font-size: 13px;
}
.list > button:not(.link):hover {
  background: var(--sunken);
}
.list .on {
  background: var(--tint) !important;
  color: var(--tint-ink);
}
.list .link {
  margin-top: 14px;
  justify-self: start;
  padding: 0 10px;
}
.list .stack {
  padding: 0 10px 10px;
  gap: 8px;
}
.pane {
  display: flex;
  gap: 20px;
  padding: 20px;
  background: var(--stage);
  justify-content: safe center;
  align-items: flex-start;
}
figure {
  display: grid;
  gap: 8px;
  flex: none;
}
figcaption {
  font-size: 13px;
  font-weight: 550;
  max-width: 420px;
}
.region {
  position: absolute;
  border: 2px solid #d9730d;
  background: rgb(255 160 40 / 0.18);
  border-radius: 3px;
}
.none {
  display: grid;
  place-items: center;
  width: 420px;
  height: 560px;
  border: 1.5px dashed var(--line-strong);
  color: var(--muted);
  border-radius: var(--r);
}
h3 {
  display: flex;
  align-items: center;
  gap: 6px;
}
.removed,
.added {
  padding: 10px;
  border-radius: var(--r);
  font-size: 13px;
  overflow-wrap: anywhere;
}
.removed {
  background: var(--danger-tint);
}
.added {
  background: var(--tint);
}
</style>
