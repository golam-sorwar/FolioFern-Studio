<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, useTemplateRef, watch } from 'vue';
import { batchPane, openTool, showRunning, working as busy } from '@/lib/store';
import AmbientBackdrop from '@/components/AmbientBackdrop.vue';
import AppIcon from '@/components/AppIcon.vue';
import AuthorCredit from '@/components/AuthorCredit.vue';
import BrandMark from '@/components/BrandMark.vue';
import CommandPalette from '@/components/CommandPalette.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import PasswordDialog from '@/components/PasswordDialog.vue';
import type { IconName } from '@/lib/icons';
import { updates, openUpdates } from '@/lib/updates';
import { native, onCaptureAction, windowDo } from '@/lib/bridge';
import { dispatchCaptureAction } from '@/lib/capture';
import { carried, editors, send } from '@/lib/carry';
import { hint, modals, useShortcuts } from '@/lib/shortcuts';
import {
  active,
  activeId,
  closeTab,
  modeSetters,
  closing,
  dismiss,
  hasUnsaved,
  isRunning,
  leaving,
  locked,
  opening,
  notices,
  palette,
  pickAndOpen,
  savers,
  saveSettings,
  settings,
  show,
  tabs,
  type Tab,
} from '@/lib/store';
import { toolById } from '@/lib/tools';
import HistoryView from '@/views/HistoryView.vue';
import HomeView from '@/views/HomeView.vue';
import TabHost from '@/views/TabHost.vue';
import SettingsView from '@/views/SettingsView.vue';
import ToolsView from '@/views/ToolsView.vue';

const nav: { id: 'home' | 'tools' | 'batch' | 'history' | 'settings'; label: string; icon: IconName }[] = [
  { id: 'home', label: 'Home', icon: 'home' },
  { id: 'tools', label: 'All tools', icon: 'apps' },
  { id: 'batch', label: 'Batch', icon: 'batch' },
  { id: 'history', label: 'History', icon: 'history' },
];
const pins = computed(() =>
  settings.pins.flatMap((id) => {
    const tool = toolById(id);
    return tool ? [tool] : [];
  }),
);
const narrow = ref(false),
  collapsed = computed(() => settings.sidebarCollapsed || narrow.value);
const query = matchMedia('(max-width: 1100px)'),
  measure = () => {
    narrow.value = query.matches;
  };
const files = computed(() => tabs.filter((t) => t.kind === 'document' || t.kind === 'tool'));
const ordinals = computed(() => {
  const groups = new Map<string, string[]>();
  for (const t of files.value) {
    const ids = groups.get(t.title);
    if (ids) ids.push(t.id);
    else groups.set(t.title, [t.id]);
  }
  const labels = new Map<string, string>();
  for (const ids of groups.values())
    if (ids.length > 1) ids.forEach((id, i) => labels.set(id, ', ' + (i + 1) + ' of ' + ids.length));
  return labels;
});
const icon = (t: Tab): IconName =>
  t.kind === 'tool'
    ? (toolById(t.tool)?.icon ?? 'apps')
    : t.kind === 'document'
      ? t.session.info.type === 'pdf'
        ? 'page'
        : 'image'
      : 'home';
const kept = computed(() => tabs.filter((t) => t.kind === 'document' || t.kind === 'tool' || t.kind === 'batch'));
// Other files dropped on the window would otherwise replace the page.
const block = (e: DragEvent) => {
  e.preventDefault();
};
onMounted(() => {
  measure();
  query.addEventListener('change', measure);
  window.addEventListener('dragover', block);
  window.addEventListener('drop', block);
});
onUnmounted(() => {
  query.removeEventListener('change', measure);
  window.removeEventListener('dragover', block);
  window.removeEventListener('drop', block);
});
// A tab that was just opened may lie past the edge of the row.
const row = useTemplateRef<HTMLElement>('row');
const main = useTemplateRef<HTMLElement>('main');
let switched = '';
function switchWork(id: string) {
  if (id === activeId.value) return;
  switched = id;
  activeId.value = id;
}
watch(activeId, async (id) => {
  const stay = switched === id || target.value === id;
  switched = '';
  const before = document.activeElement;
  await nextTick();
  if (id !== activeId.value) return;
  row.value?.querySelector('.tab.on')?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  if (stay || modals.open || !main.value) return;
  const now = document.activeElement;
  if (now === document.body || now === before) main.value.focus({ preventScroll: true });
});
function closeWork(id: string, confirmed = false) {
  const index = files.value.findIndex((t) => t.id === id);
  closeTab(id, confirmed);
  if (index < 0 || files.value.some((t) => t.id === id)) return;
  const activeAfter = activeId.value;
  void nextTick(() => {
    if (modals.open || activeId.value !== activeAfter) return;
    const buttons = row.value?.querySelectorAll<HTMLButtonElement>('.tab > button:first-child');
    (buttons?.[index] ?? buttons?.[index - 1] ?? main.value)?.focus();
  });
}
const reading = computed(() => {
  const [first, ...rest] = [...opening.values()];
  return first === undefined ? '' : rest.length ? `${first} and ${rest.length} more` : first;
});
// Pages dragged from one PDF onto the tab of another: dropping copies them, waiting opens that tab.
const target = ref('');
let wait = 0;
function hover(e: DragEvent, t: Tab) {
  const to = editors.get(t.id);
  if (!carried.value || !to || to.id === carried.value.from.id) return;
  if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy';
  if (target.value === t.id) return;
  away();
  target.value = t.id;
  wait = window.setTimeout(() => {
    activeId.value = t.id;
    const set = modeSetters.get(t.id);
    if (set) void set('pages');
    else to.mode.value = 'pages';
  }, 900);
}
function away() {
  clearTimeout(wait);
  target.value = '';
}
async function drop(t: Tab) {
  const c = carried.value,
    to = editors.get(t.id);
  away();
  carried.value = null;
  if (c && to) await send(c.from, to, c.pages);
}
async function saveAndClose(id: string) {
  closing.value = null;
  if (await savers.get(id)?.()) {
    if (activeId.value === id) closeWork(id);
    else closeTab(id);
  }
}
function runCaptureAction(action: string) {
  if (!dispatchCaptureAction(action)) {
    const mode =
      action === 'start-recording' || action === 'pause' || action === 'resume' || action === 'toggle-pause'
        ? 'record'
        : 'screenshot';
    openTool('capture', [], { mode });
  }
}
let stopCaptureEvents: (() => void) | undefined;
onMounted(() => {
  if (native) {
    void onCaptureAction(runCaptureAction).then((stop) => {
      stopCaptureEvents = stop;
    });
  }
});
onUnmounted(() => {
  stopCaptureEvents?.();
});
useShortcuts({
  open: () => void pickAndOpen(),
  palette: () => {
    palette.value = true;
  },
  close: () => closeWork(activeId.value),
  settings: () => show('settings'),
  jobs: () => showRunning(),
  'capture-shot': () => runCaptureAction('take-screenshot'),
  'capture-area': () => runCaptureAction('capture-area'),
  'capture-record': () => runCaptureAction('start-recording'),
  'capture-pause': () => runCaptureAction('toggle-pause'),
  'capture-mute': () => runCaptureAction('toggle-mic'),
});
function openBatch() {
  if (activeId.value !== 'batch') batchPane.value = busy.value ? 'running' : 'setup';
  show('batch');
}
</script>
<template>
  <div class="app" :class="{ collapsed }">
    <a class="skip" href="#main">Skip to content</a>
    <nav class="side" aria-label="Main">
      <div class="brand"><BrandMark :size="28" /><span v-if="!collapsed">QuireHut</span></div>
      <ul class="places scroll">
        <li v-for="n in nav" :key="n.id">
          <button
            type="button"
            :class="{ on: activeId === n.id }"
            :aria-current="activeId === n.id ? 'page' : undefined"
            :title="collapsed ? (n.id === 'batch' && busy ? `Batch ${busy} running` : n.label) : undefined"
            :aria-label="n.id === 'batch' && busy ? `Batch ${busy} running` : n.label"
            @click="n.id === 'batch' ? openBatch() : show(n.id)"
          >
            <AppIcon :name="n.icon" /><span v-if="!collapsed">{{ n.label }}</span
            ><strong v-if="n.id === 'batch' && busy" class="count">{{ ` ${busy}` }}</strong>
          </button>
        </li>
        <li>
          <button
            type="button"
            :class="{ on: activeId === 'settings' }"
            :aria-current="activeId === 'settings' ? 'page' : undefined"
            :aria-label="updates.offer ? 'Settings, update available' : 'Settings'"
            :title="updates.offer ? 'Update available' : hint('settings')"
            @click="updates.offer ? openUpdates() : show('settings')"
          >
            <AppIcon name="settings" /><span v-if="!collapsed">Settings</span
            ><strong v-if="updates.offer" class="count" aria-hidden="true">1</strong>
          </button>
        </li>
        <li v-for="tool in pins" :key="tool.id">
          <button
            type="button"
            :class="{ on: active.kind === 'tool' && active.tool === tool.id }"
            :aria-label="tool.name"
            :title="collapsed ? tool.name : undefined"
            @click="openTool(tool.id)"
          >
            <AppIcon :name="tool.icon" /><span v-if="!collapsed">{{ tool.name }}</span>
          </button>
        </li>
      </ul>
      <ul v-if="!narrow" class="low">
        <li>
          <button
            type="button"
            :aria-label="collapsed ? 'Expand the sidebar' : 'Collapse the sidebar'"
            :title="collapsed ? 'Expand' : undefined"
            @click="saveSettings({ sidebarCollapsed: !settings.sidebarCollapsed })"
          >
            <AppIcon name="sidebar" /><span v-if="!collapsed">Collapse</span>
          </button>
        </li>
      </ul>
      <footer><AuthorCredit :compact="collapsed" /></footer>
    </nav>
    <div class="main">
      <AmbientBackdrop />
      <nav v-if="files.length" ref="row" class="tabs scroll" aria-label="Open work">
        <div
          v-for="t in files"
          :key="t.id"
          class="tab"
          :class="{ on: t.id === activeId, target: t.id === target }"
          @mousedown.middle.prevent="closeWork(t.id)"
          @dragover="hover($event, t)"
          @dragleave="away"
          @drop="drop(t)"
        >
          <button type="button" :aria-current="t.id === activeId ? 'page' : undefined" :title="t.title" @click="switchWork(t.id)">
            <span class="sr">Switch to </span><AppIcon :name="icon(t)" :size="16" /><span class="clip">{{ t.title }}</span
            ><span v-if="ordinals.has(t.id)" class="sr">{{ ordinals.get(t.id) }}</span
            ><i
              v-if="(t.kind === 'document' && t.session.dirty) || (savers.has(t.id) && hasUnsaved(t))"
              class="dot"
              title="Unsaved changes"
              ><span class="sr">, unsaved changes</span></i
            >
          </button>
          <button
            type="button"
            class="x"
            :aria-label="`Close ${t.title}${ordinals.get(t.id) ?? ''}`"
            :title="`Close ${t.title}`"
            @click="closeWork(t.id)"
          >
            <AppIcon name="close" :size="14" />
          </button>
        </div>
      </nav>
      <div role="status" aria-live="polite">
        <div v-if="reading && !locked" class="opening">
          <span class="clip">Opening {{ reading }}…</span>
          <div class="progress unknown"><i /></div>
        </div>
      </div>
      <main ref="main" id="main" tabindex="-1">
        <HomeView v-if="active.kind === 'home'" />
        <ToolsView v-else-if="active.kind === 'tools'" />
        <HistoryView v-else-if="active.kind === 'history'" />
        <SettingsView v-else-if="active.kind === 'settings'" />
        <TabHost v-for="t in kept" v-show="t.id === activeId" :key="t.id" :tab="t" />
      </main>
    </div>
    <TransitionGroup tag="div" name="fade" class="notices" role="status" aria-live="polite">
      <div v-for="n in notices" :key="n.id" class="notice" :class="n.tone">
        <AppIcon :name="n.tone === 'error' ? 'warning' : 'check'" :size="18" />
        <div class="grow">
          <strong>{{ n.title }}</strong>
          <p v-if="n.text">{{ n.text }}</p>
          <button
            v-if="n.action"
            type="button"
            class="link"
            @click="
              n.action.run();
              dismiss(n.id);
            "
          >
            {{ n.action.label }}
          </button>
        </div>
        <button type="button" class="x" aria-label="Dismiss" title="Dismiss" @click="dismiss(n.id)">
          <AppIcon name="close" :size="15" />
        </button>
      </div>
    </TransitionGroup>
    <CommandPalette v-if="palette" />
    <PasswordDialog />
    <ModalDialog
      v-if="leaving"
      :title="leaving.unsaved.length ? 'Close without saving?' : 'Stop working files?'"
      @close="leaving = null"
    >
      <p v-if="leaving.unsaved.length" class="muted">
        Not saved yet: <strong>{{ leaving.unsaved.join(', ') }}</strong>. The files on disk stay as they are.
      </p>
      <p v-if="leaving.working" class="muted">Files are still being processed. Finished results are kept, the rest will stop.</p>
      <div class="actions">
        <button type="button" class="btn danger" @click="windowDo('leave')">Close anyway</button
        ><button
          v-if="leaving.background"
          type="button"
          class="btn"
          @click="
            leaving = null;
            void windowDo('hide');
          "
        >
          Keep working in the background</button
        ><button type="button" class="btn primary" autofocus @click="leaving = null">Keep open</button>
      </div>
    </ModalDialog>
    <ModalDialog
      v-if="closing"
      :title="isRunning(closing) ? 'Close while it is working?' : 'Close without saving?'"
      @close="closing = null"
    >
      <p v-if="isRunning(closing)" class="muted">
        <strong>{{ closing.title }}</strong> is still working. Closing the tab can stop it or lose its result.
      </p>
      <p v-else class="muted">
        {{ closing.kind === 'document' || savers.has(closing.id) ? 'Your changes to' : 'The work in' }}
        <strong>{{ closing.title }}</strong>
        {{
          closing.kind === 'document' || savers.has(closing.id)
            ? 'haven’t been saved. The file on disk stays as it is.'
            : 'hasn’t been saved. Closing the tab discards it.'
        }}
      </p>
      <div class="actions">
        <button
          type="button"
          class="btn danger"
          @click="
            closeWork(closing.id, true);
            closing = null;
          "
        >
          {{ isRunning(closing) ? 'Close anyway' : 'Discard' }}</button><button
          type="button"
          class="btn"
          :class="{ primary: !savers.has(closing.id) }"
          :autofocus="!savers.has(closing.id)"
          @click="closing = null"
        >
          Keep open</button
        ><button v-if="savers.has(closing.id)" type="button" class="btn primary" autofocus @click="saveAndClose(closing.id)">
          Save
        </button>
      </div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.app {
  height: 100%;
  display: grid;
  grid-template-columns: 208px minmax(0, 1fr);
}
.app.collapsed {
  grid-template-columns: 60px minmax(0, 1fr);
}
/* Keep covered controls out of the tab order without moving the workspace. */
.app:has(.devtools-main.expanded) > .skip,
.app:has(.devtools-main.expanded) > .side,
.app:has(.devtools-main.expanded) > .main > .tabs {
  visibility: hidden;
}
.skip {
  position: absolute;
  left: 8px;
  top: -60px;
  z-index: 99;
  padding: 8px 14px;
  background: var(--raised);
  border-radius: var(--r);
  box-shadow: var(--shadow-2);
}
.skip:focus {
  top: 8px;
}
.side {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 14px 10px 8px;
  background: var(--panel);
  border-right: 1px solid var(--line);
  min-width: 0;
  min-height: 0;
}
/* Only the places scroll, so Collapse and the credit stay reachable in a low window. */
.side > :not(.places) {
  flex: none;
}
.side .places {
  flex: 1 1 0;
  min-height: 40px;
  align-content: start;
  /* Room for the focus ring, which scrolling would cut off. */
  margin: -4px;
  padding: 4px;
}
.side footer {
  padding-top: 6px;
  margin-top: 2px;
  border-top: 1px solid var(--line);
}
@media (max-height: 420px) {
  .side .brand {
    display: none;
  }
}
.brand {
  display: flex;
  align-items: center;
  gap: 10px;
  height: 34px;
  padding: 0 6px;
  margin-bottom: 12px;
  font: 600 15px/1 var(--display);
  letter-spacing: -0.01em;
  white-space: nowrap;
}
.side button {
  display: flex;
  align-items: center;
  gap: 11px;
  width: 100%;
  height: 36px;
  padding: 0 10px;
  border-radius: var(--r);
  color: var(--muted);
  white-space: nowrap;
  transition:
    background var(--fast),
    color var(--fast);
}
.side button:hover {
  background: var(--sunken);
  color: var(--ink);
}
.side button.on {
  background: var(--tint);
  color: var(--tint-ink);
}
.side button .count {
  margin-left: auto;
  min-width: 1.4em;
  padding: 0 6px;
  border-radius: 99px;
  background: var(--sunken);
  color: var(--ink);
  font-size: 12px;
  font-weight: 650;
  line-height: 18px;
  text-align: center;
}
.app.collapsed .side button .count {
  margin-left: 0;
}
.side ul {
  display: grid;
  gap: 2px;
}
.main {
  position: relative;
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}
.main > .tabs,
.main > main {
  position: relative;
  z-index: 1;
}
main {
  flex: 1;
  min-height: 0;
}
main:focus-visible,
.tab > button:first-child:focus-visible {
  outline-offset: -2px;
}
/* Shown only when reading takes long enough to be noticed. */
.opening {
  position: absolute;
  left: 50%;
  top: 46px;
  translate: -50% 0;
  z-index: 40;
  display: grid;
  gap: 8px;
  width: min(320px, calc(100% - 24px));
  padding: 10px 14px;
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--raised);
  box-shadow: var(--shadow-2);
  animation: appear 1ms linear 250ms backwards;
}
@keyframes appear {
  from {
    visibility: hidden;
  }
}
.tabs {
  display: flex;
  gap: 2px;
  flex: none;
  padding: 6px 8px 0;
  background: var(--sunken);
  border-bottom: 1px solid var(--line);
  overflow-y: hidden;
}
.tab {
  display: flex;
  align-items: center;
  max-width: 230px;
  min-width: 110px;
  height: 34px;
  padding-right: 5px;
  border-radius: 9px 9px 0 0;
  color: var(--muted);
}
.tab:hover {
  background: color-mix(in srgb, var(--panel) 55%, transparent);
}
.tab.target {
  box-shadow: inset 0 0 0 2px var(--focus);
}
.tab.on {
  background: var(--panel);
  color: var(--ink);
  box-shadow: 0 0 0 1px var(--line);
  clip-path: inset(-2px -2px 0 -2px);
}
.tab > button:first-child {
  display: flex;
  align-items: center;
  gap: 7px;
  flex: 1;
  min-width: 0;
  height: 100%;
  padding: 0 6px 0 11px;
  font-size: 13px;
}
.tab > button:first-child svg {
  flex: none;
}
.x {
  display: grid;
  place-items: center;
  width: 24px;
  height: 24px;
  border-radius: 6px;
  flex: none;
  color: var(--muted);
}
.x:hover {
  background: var(--line);
  color: var(--ink);
}
.dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--action);
  flex: none;
}
.notices {
  position: fixed;
  left: 226px;
  bottom: 44px;
  z-index: 80;
  display: grid;
  gap: 8px;
  width: min(370px, calc(100vw - 36px));
}
.collapsed .notices {
  left: 78px;
}
.notice {
  display: flex;
  gap: 10px;
  padding: 12px 10px 12px 14px;
  border-radius: var(--r-l);
  background: var(--raised);
  border: 1px solid var(--line);
  box-shadow: var(--shadow-2);
}
.notice > svg {
  color: var(--action);
  flex: none;
  margin-top: 1px;
}
.notice.error > svg {
  color: var(--danger);
}
.notice p {
  color: var(--muted);
  font-size: 13px;
  overflow-wrap: anywhere;
}
.notice strong {
  overflow-wrap: anywhere;
}
.actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>
