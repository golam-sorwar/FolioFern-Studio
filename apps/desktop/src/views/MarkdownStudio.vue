<script setup lang="ts">
/** One tab of Markdown Studio: a place to start, or an open document. */
import { computed, onMounted, onUnmounted, ref, shallowRef } from 'vue';
import type { MarkdownOpened } from '@/bindings/MarkdownOpened';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AppIcon from '@/components/AppIcon.vue';
import { call } from '@/lib/bridge';
import { Desk, ask } from '@/lib/markdown/desk';
import { templates } from '@/lib/markdown/templates';
import { history, openTool, refreshHistory, report, tabs, written } from '@/lib/store';
import FolderList from '@/markdown/FolderList.vue';
import MarkdownWorkspace from '@/markdown/MarkdownWorkspace.vue';
const props = defineProps<{ id: string; files: OpenedFile[] }>();
const desk = shallowRef<Desk | null>(null),
  busy = ref(false);
let gone = false;
function take(o: MarkdownOpened) {
  if (gone) {
    void ask({ act: 'close', session: o.session }).catch(() => undefined);
    return;
  }
  desk.value = new Desk(o);
  const t = tabs.find((x) => x.id === props.id);
  if (t) t.title = o.name;
}
async function open(f: OpenedFile) {
  busy.value = true;
  try {
    take(await ask<MarkdownOpened>({ act: 'open', handle: f.handle }));
    void refreshHistory();
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}
async function pick() {
  try {
    const [first, ...rest] = await call('pickFiles', { many: true, kinds: ['document'] });
    for (const f of rest) openTool('markdown-studio', [f]);
    if (first) await open(first);
  } catch (e) {
    report(e);
  }
}
async function begin(name: string, text: string) {
  try {
    take(await ask<MarkdownOpened>({ act: 'new', name, text }));
  } catch (e) {
    report(e);
  }
}
const recent = computed(() => history.value.filter((h) => h.file && /\.(md|markdown|mdown|mkd)$/i.test(h.name)).slice(0, 8));
onMounted(() => {
  const o = written.get(props.id);
  written.delete(props.id);
  if (o) take(o);
  else if (props.files[0]) void open(props.files[0]);
  else void refreshHistory();
});
onUnmounted(() => {
  gone = true;
  desk.value?.close();
});
</script>
<template>
  <MarkdownWorkspace v-if="desk" :id="id" :desk="desk" />
  <div v-else class="start scroll">
    <div class="in">
      <h1>Markdown Studio</h1>
      <p class="muted">
        Documents stay plain text files on this computer. Nothing in them is ever run or loaded from the internet.
      </p>
      <div class="row wrap">
        <button type="button" class="btn primary big" :disabled="busy" @click="begin('Untitled.md', '')">
          <AppIcon name="plus-page" />New document</button
        ><button type="button" class="btn big" :disabled="busy" @click="pick"><AppIcon name="open" />Open…</button>
      </div>
      <div class="columns">
        <section aria-labelledby="md-templates">
          <h2 id="md-templates">Start from a template</h2>
          <ul>
            <li v-for="t in templates" :key="t.name">
              <button type="button" class="entry" @click="begin(`${t.name}.md`, t.text())">
                <AppIcon name="doc" /><span class="grow"
                  ><strong>{{ t.name }}</strong
                  ><span class="muted clip">{{ t.what }}</span></span
                >
              </button>
            </li>
          </ul>
        </section>
        <section aria-labelledby="md-recent">
          <h2 id="md-recent">Recent</h2>
          <p v-if="!recent.length" class="hint">Documents you open or save appear here.</p>
          <ul>
            <li v-for="h in recent" :key="h.id">
              <button type="button" class="entry" @click="open(h.file!)">
                <AppIcon name="page" /><span class="grow clip">{{ h.name }}</span>
              </button>
            </li>
          </ul>
        </section>
        <section aria-labelledby="md-folder">
          <h2 id="md-folder">Folder</h2>
          <FolderList @open="open" />
        </section>
      </div>
    </div>
  </div>
</template>
<style scoped>
.start {
  height: 100%;
}
.in {
  max-width: 980px;
  margin: 0 auto;
  padding: 34px 28px;
  display: grid;
  gap: 16px;
}
.wrap {
  flex-wrap: wrap;
}
.columns {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(250px, 1fr));
  gap: 26px;
  margin-top: 12px;
}
section {
  display: grid;
  gap: 8px;
  align-content: start;
  min-width: 0;
}
.entry {
  display: flex;
  align-items: center;
  gap: 11px;
  width: 100%;
  min-height: 38px;
  padding: 6px 10px;
  border-radius: var(--r);
  text-align: left;
}
.entry:hover {
  background: var(--sunken);
}
.entry svg {
  flex: none;
  color: var(--action);
}
.entry .grow {
  display: grid;
}
.entry .grow .muted {
  font-size: 13px;
}
</style>
