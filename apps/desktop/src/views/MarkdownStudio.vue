<script setup lang="ts">
/** One tab of Markdown Studio: a place to start, or an open document. */
import { computed, onMounted, onUnmounted, ref, shallowRef } from 'vue';
import type { HistoryItem } from '@/bindings/HistoryItem';
import type { MarkdownOpened } from '@/bindings/MarkdownOpened';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AppIcon from '@/components/AppIcon.vue';
import MarkdownArt from '@/components/MarkdownArt.vue';
import { call } from '@/lib/bridge';
import { Desk, ask } from '@/lib/markdown/desk';
import { templates } from '@/lib/markdown/templates';
import { history, openTool, refreshHistory, report, tabs, written } from '@/lib/store';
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
const recent = computed(() => history.value.filter((h) => h.file && /\.(md|markdown|mdown|mkd)$/i.test(h.name)).slice(0, 5));
async function forgetRecent(h: HistoryItem) {
  await call('forgetHistory', { id: h.id }).catch(report);
  await refreshHistory();
}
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
      <section class="intro">
        <div class="intro-copy">
          <div>
            <h1>Markdown Studio</h1>
            <p class="muted">
              Documents stay plain text files on this computer. Nothing in them is ever run or loaded from the internet.
            </p>
          </div>
          <div class="row wrap">
            <button type="button" class="btn primary big" :disabled="busy" @click="begin('Untitled.md', '')">
              <AppIcon name="plus-page" />New document</button
            ><button type="button" class="btn big" :disabled="busy" @click="pick"><AppIcon name="open" />Open…</button>
          </div>
          <ul class="promises">
            <li><AppIcon name="code" :size="15" />Plain text</li>
            <li><AppIcon name="shield" :size="15" />Works offline</li>
            <li><AppIcon name="book" :size="15" />Live preview</li>
          </ul>
        </div>
        <div class="studio-art"><MarkdownArt /></div>
      </section>
      <div class="columns">
        <section class="panel" aria-labelledby="md-templates">
          <header class="panel-head">
            <div>
              <span class="panel-ic"><AppIcon name="doc" :size="18" /></span>
              <h2 id="md-templates">Start from a template</h2>
            </div>
            <span class="badge num">{{ templates.length }}</span>
          </header>
          <ul class="templates">
            <li v-for="t in templates" :key="t.name">
              <button type="button" class="entry template" @click="begin(`${t.name}.md`, t.text())">
                <span class="entry-ic"><AppIcon name="doc" :size="19" /></span
                ><span class="grow"
                  ><strong>{{ t.name }}</strong
                  ><span class="muted">{{ t.what }}</span></span
                ><AppIcon name="chevron" :size="16" class="arrow" />
              </button>
            </li>
          </ul>
        </section>
        <section class="panel" aria-labelledby="md-recent">
          <header class="panel-head">
            <div>
              <span class="panel-ic"><AppIcon name="history" :size="18" /></span>
              <h2 id="md-recent">Recent documents</h2>
            </div>
            <span v-if="recent.length" class="badge num">{{ recent.length }}</span>
          </header>
          <p v-if="!recent.length" class="hint">Markdown documents you open or save appear here.</p>
          <ul v-else class="recent-list">
            <li v-for="h in recent" :key="h.id">
              <button type="button" class="recent-open" @click="open(h.file!)">
                <span class="recent-ic"><AppIcon name="markdown" :size="17" /></span>
                <span class="grow"
                  ><strong class="clip">{{ h.name }}</strong
                  ><span class="muted clip">{{ h.folder || 'This computer' }}</span></span
                >
              </button>
              <button
                type="button"
                class="icon-btn"
                title="Remove from recent documents"
                :aria-label="`Remove ${h.name} from recent documents`"
                @click="forgetRecent(h)"
              >
                <AppIcon name="close" :size="15" />
              </button>
            </li>
          </ul>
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
  max-width: 1440px;
  margin: 0 auto;
  padding: 28px clamp(16px, 3vw, 40px) 40px;
  display: grid;
  gap: 22px;
}
.intro {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  gap: clamp(18px, 4vw, 44px);
  padding: clamp(20px, 3vw, 30px);
  border: 1px solid var(--line);
  border-radius: 20px;
  background: radial-gradient(circle at 100% 0%, color-mix(in srgb, var(--tint) 85%, transparent), transparent 55%), var(--panel);
  box-shadow: var(--shadow-1);
}
.intro-copy {
  display: grid;
  gap: 16px;
  min-width: 0;
}
.studio-art {
  display: grid;
  place-items: center;
  width: clamp(190px, 24vw, 270px);
  flex: none;
}
.studio-art svg {
  width: 100%;
  height: auto;
  filter: drop-shadow(0 14px 26px rgb(24 40 34 / 0.12));
}
.intro h1 {
  font-size: 28px;
}
.intro p {
  margin-top: 3px;
  max-width: 64ch;
  font-size: 13px;
  line-height: 1.5;
}
.wrap {
  flex-wrap: wrap;
}
.intro .btn {
  flex: none;
}
.promises {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.promises li {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 5px 10px;
  border: 1px solid var(--line);
  border-radius: 99px;
  background: color-mix(in srgb, var(--canvas) 35%, var(--panel));
  color: var(--muted);
  font-size: 12.5px;
}
.promises svg {
  color: var(--action);
}
.columns {
  display: grid;
  grid-template-columns: minmax(0, 1.55fr) minmax(300px, 1fr);
  gap: 18px;
  align-items: start;
}
.panel {
  display: grid;
  gap: 12px;
  align-content: start;
  min-width: 0;
  padding: 18px;
  border: 1px solid var(--line);
  border-radius: 18px;
  background: var(--panel);
  box-shadow: var(--shadow-1);
}
.panel-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}
.panel-head > div {
  display: flex;
  align-items: center;
  gap: 10px;
}
.panel-ic {
  display: grid;
  place-items: center;
  width: 34px;
  height: 34px;
  flex: none;
  border-radius: 10px;
  background: var(--tint);
  color: var(--action);
}
.panel h2 {
  font-size: 15px;
}
.templates {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}
.entry {
  display: flex;
  align-items: center;
  gap: 11px;
  width: 100%;
  min-height: 50px;
  padding: 9px 10px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: color-mix(in srgb, var(--canvas) 38%, var(--panel));
  text-align: left;
  transition:
    border-color var(--fast),
    box-shadow var(--fast),
    translate var(--fast);
}
.entry:hover {
  border-color: color-mix(in srgb, var(--action) 32%, var(--line));
  box-shadow: var(--shadow-1);
  translate: 0 -1px;
}
.entry-ic {
  display: grid;
  place-items: center;
  width: 34px;
  height: 34px;
  flex: none;
  border-radius: 10px;
  background: var(--tint);
  color: var(--action);
}
.entry .grow {
  display: grid;
  gap: 1px;
  min-width: 0;
}
.entry strong {
  font-size: 13.5px;
  font-weight: 600;
}
.entry .grow .muted {
  font-size: 12.5px;
  line-height: 1.35;
}
.entry .arrow {
  flex: none;
  color: var(--faint);
}
.recent-list {
  display: grid;
  gap: 4px;
}
.recent-list li {
  display: flex;
  align-items: center;
  gap: 2px;
  padding-right: 4px;
  border: 1px solid transparent;
  border-radius: 11px;
  transition:
    background var(--fast),
    border-color var(--fast);
}
.recent-list li:hover {
  border-color: var(--line);
  background: color-mix(in srgb, var(--canvas) 38%, var(--panel));
}
.recent-open {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 7px 8px;
  border-radius: 10px;
  text-align: left;
}
.recent-ic {
  display: grid;
  place-items: center;
  width: 32px;
  height: 32px;
  flex: none;
  border-radius: 9px;
  background: var(--tint);
  color: var(--action);
}
.recent-open .grow {
  display: grid;
  gap: 1px;
  min-width: 0;
}
.recent-open strong {
  font-size: 13px;
  font-weight: 600;
}
.recent-open .muted {
  font-size: 12px;
}
.recent-list .icon-btn {
  width: 28px;
  height: 28px;
  flex: none;
}
@media (max-width: 1000px) {
  .in {
    padding: 22px 18px 32px;
  }
  .columns {
    grid-template-columns: 1fr;
  }
}
@media (max-width: 860px) {
  .intro {
    grid-template-columns: 1fr;
  }
  .studio-art {
    display: none;
  }
}
@media (max-width: 700px) {
  .intro h1 {
    font-size: 24px;
  }
}
@media (max-width: 560px) {
  .templates {
    grid-template-columns: 1fr;
  }
}
</style>
