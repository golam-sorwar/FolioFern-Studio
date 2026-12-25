<script setup lang="ts">
/** Developer tools shell: preserves all 8 sidebar shortcuts and protected JSON Studio / Email Sandbox views. */
import { computed, nextTick, onBeforeUnmount, reactive, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import WorkspaceSize from '@/components/WorkspaceSize.vue';
import EmailSandboxView from '@/views/EmailSandboxView.vue';
import JsonStudio from '@/components/studio/JsonStudio.vue';
import TextTransformWorkspace, { type TransformKind } from '@/components/devtools/TextTransformWorkspace.vue';
import UtilitiesWorkspace from '@/components/devtools/UtilitiesWorkspace.vue';
import DiagnosticsWorkspace from '@/components/devtools/DiagnosticsWorkspace.vue';
import DesignWorkspace from '@/components/devtools/DesignWorkspace.vue';
import CodesWorkspace from '@/components/devtools/CodesWorkspace.vue';
import type { IconName } from '@/lib/icons';
import { prepareTransfer } from '@/lib/devtools/transfers';
import { unsaved } from '@/lib/store';
import { useVisible } from '@/lib/shortcuts';
import { devToolById, searchDevTools, type DevToolId } from '@/lib/devtools';
import {
  compatibleDiagnosticsMode,
  compatibleTextUtilitiesMode,
  ownerToolForDiagnosticsMode,
  ownerToolForTextUtilitiesMode,
  resolveTaskSearch,
  type DiagnosticsMode,
  type TextUtilitiesMode,
} from '@/lib/devtools/navigation';

const props = withDefaults(
  defineProps<{
    id?: string;
    initialTool?: DevToolId;
    studioMode?: string;
    routeSerial?: number;
  }>(),
  {
    id: 'devtools',
    initialTool: 'structured',
  },
);

const expanded = ref(false);
const visible = useVisible();
const panel = ref<HTMLElement>();

function restore(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing || !expanded.value) return;
  event.preventDefault();
  expanded.value = false;
  void nextTick(() => panel.value?.querySelector<HTMLButtonElement>('.workspace-size')?.focus());
}

const searchQuery = ref('');
const activeToolId = ref<DevToolId>(props.initialTool === 'codegen' ? 'structured' : props.initialTool);

const jsonStudio = ref<InstanceType<typeof JsonStudio>>();
const textWorkspace = ref<InstanceType<typeof TextTransformWorkspace>>();
const utilWorkspace = ref<InstanceType<typeof UtilitiesWorkspace>>();
const diagWorkspace = ref<InstanceType<typeof DiagnosticsWorkspace>>();
const designWorkspace = ref<InstanceType<typeof DesignWorkspace>>();
const codesWorkspace = ref<InstanceType<typeof CodesWorkspace>>();

const jsonActive = computed(() => activeToolId.value === 'structured');
const textActive = computed(() => activeToolId.value === 'text');
const utilActive = computed(() => activeToolId.value === 'utilities');
const diagActive = computed(() => activeToolId.value === 'logs-env' || activeToolId.value === 'http-jwt');
const designActive = computed(() => activeToolId.value === 'design');
const emailActive = computed(() => activeToolId.value === 'email');
const codesActive = computed(() => activeToolId.value === 'codes');

const dirtyMap = reactive({
  json: false,
  text: false,
  util: false,
  diag: false,
  design: false,
  codes: false,
});

const textMode = ref<'transform' | 'lines'>('transform');
const utilMode = ref<'regex' | 'uuid' | 'timestamp' | 'cron'>('regex');
const diagMode = ref<DiagnosticsMode>(activeToolId.value === 'http-jwt' ? 'jwt' : 'env-compare');
const requestedTransform = ref<TransformKind>();
const transformSerial = ref(0);

const lastTextUtilMode = reactive<{ text?: TextUtilitiesMode; utilities?: TextUtilitiesMode }>({});
const lastDiagMode = reactive<{ 'logs-env'?: DiagnosticsMode; 'http-jwt'?: DiagnosticsMode }>({});

const u05RevealSecrets = ref(false);
const u06RevealHarSecrets = ref(false);
const u06RevealHarBodies = ref(false);

watch(
  () => diagWorkspace.value?.revealSecrets,
  (v) => {
    if (typeof v === 'boolean') u05RevealSecrets.value = v;
  },
);
watch(u05RevealSecrets, (v) => {
  if (diagWorkspace.value) diagWorkspace.value.revealSecrets = v;
});
watch(
  () => diagWorkspace.value?.harRevealSecrets,
  (v) => {
    if (typeof v === 'boolean') u06RevealHarSecrets.value = v;
  },
);
watch(u06RevealHarSecrets, (v) => {
  if (diagWorkspace.value) diagWorkspace.value.harRevealSecrets = v;
});
watch(
  () => diagWorkspace.value?.harRevealBodies,
  (v) => {
    if (typeof v === 'boolean') u06RevealHarBodies.value = v;
  },
);
watch(u06RevealHarBodies, (v) => {
  if (diagWorkspace.value) diagWorkspace.value.harRevealBodies = v;
});

function hideSensitiveReveals() {
  u05RevealSecrets.value = false;
  u06RevealHarSecrets.value = false;
  u06RevealHarBodies.value = false;
  if (diagWorkspace.value) {
    diagWorkspace.value.revealSecrets = false;
    diagWorkspace.value.harRevealSecrets = false;
    diagWorkspace.value.harRevealBodies = false;
  }
}

function selectTextUtilitiesMode(mode: TextUtilitiesMode) {
  const owner = ownerToolForTextUtilitiesMode(mode);
  const previous = activeToolId.value;
  if (previous === 'logs-env' || previous === 'http-jwt') hideSensitiveReveals();
  if (mode === 'transform' || mode === 'lines') {
    textMode.value = mode;
    lastTextUtilMode.text = mode;
  } else {
    utilMode.value = mode;
    lastTextUtilMode.utilities = mode;
  }
  activeToolId.value = owner;
  expanded.value = expanded.value && (previous === 'text' || previous === 'utilities');
  void nextTick(() => panel.value?.querySelector<HTMLButtonElement>(`[data-mode-id="${mode}"]`)?.focus());
}

function selectDiagnosticsMode(mode: DiagnosticsMode) {
  const owner = ownerToolForDiagnosticsMode(mode);
  hideSensitiveReveals();
  diagMode.value = mode;
  lastDiagMode[owner] = mode;
  const previous = activeToolId.value;
  activeToolId.value = owner;
  expanded.value = expanded.value && (previous === 'logs-env' || previous === 'http-jwt');
  void nextTick(() => panel.value?.querySelector<HTMLButtonElement>(`[data-mode-id="${mode}"]`)?.focus());
}

function handleOpenTimestamp(seconds: string) {
  const transfer = prepareTransfer({
    sourceTool: activeToolId.value,
    sourceLabel: activeTool.value.title,
    destinationTool: 'utilities',
    destinationMode: 'timestamp',
    kind: 'timestamp',
    summary: 'Unix time in seconds',
    content: seconds,
  });
  if (!transfer.ok) return;
  hideSensitiveReveals();
  utilMode.value = 'timestamp';
  lastTextUtilMode.utilities = 'timestamp';
  activeToolId.value = 'utilities';
  void nextTick(() => {
    if (utilActive.value) utilWorkspace.value?.inspectSeconds(transfer.payload.content);
  });
}

function selectTool(id: DevToolId) {
  const nextId: DevToolId = id === 'codegen' ? 'structured' : id;
  if (activeToolId.value !== nextId) hideSensitiveReveals();
  expanded.value = false;
  activeToolId.value = nextId;

  const resolved = resolveTaskSearch(nextId, searchQuery.value);
  if (resolved?.kind === 'text-utilities') {
    if (resolved.mode === 'transform' || resolved.mode === 'lines') {
      textMode.value = resolved.mode;
      lastTextUtilMode.text = resolved.mode;
      if (resolved.transform) {
        requestedTransform.value = resolved.transform;
        transformSerial.value += 1;
      }
    } else {
      utilMode.value = resolved.mode;
      lastTextUtilMode.utilities = resolved.mode;
    }
  } else if (nextId === 'text' || nextId === 'utilities') {
    const mode = compatibleTextUtilitiesMode(nextId, lastTextUtilMode[nextId]);
    if (mode === 'transform' || mode === 'lines') textMode.value = mode;
    else utilMode.value = mode;
  } else if (resolved?.kind === 'diagnostics') {
    diagMode.value = resolved.mode;
    lastDiagMode[ownerToolForDiagnosticsMode(resolved.mode)] = resolved.mode;
  } else if (nextId === 'logs-env' || nextId === 'http-jwt') {
    diagMode.value = compatibleDiagnosticsMode(nextId, lastDiagMode[nextId]);
  } else if (resolved?.kind === 'json') {
    void nextTick(() => jsonStudio.value?.route(resolved.studioMode));
  }
}

watch([() => props.initialTool, () => props.routeSerial], ([next]) => {
  selectTool(next);
  if (next === 'codegen' || next === 'structured') {
    void nextTick(() => jsonStudio.value?.route(props.studioMode === 'compare' ? 'compare' : next));
  }
  if (!filteredTools.value.some((tool) => tool.id === next)) searchQuery.value = '';
});

const filteredTools = computed(() => searchDevTools(searchQuery.value));
const tabStop = computed(
  () => filteredTools.value.find((tool) => tool.id === activeToolId.value)?.id ?? filteredTools.value[0]?.id,
);
const activeTool = computed(() => devToolById(activeToolId.value));
const toolIcons: Record<DevToolId, IconName> = {
  structured: 'braces',
  codegen: 'code',
  text: 'text',
  utilities: 'sliders',
  'logs-env': 'doc',
  'http-jwt': 'shield',
  design: 'contrast',
  email: 'mail',
  codes: 'grid',
};

function onSidebarKeydown(event: KeyboardEvent, index: number) {
  const list = filteredTools.value;
  if (list.length === 0) return;
  let nextIndex: number | null = null;
  if (event.key === 'ArrowDown' || event.key === 'ArrowRight') nextIndex = (index + 1) % list.length;
  else if (event.key === 'ArrowUp' || event.key === 'ArrowLeft') nextIndex = (index - 1 + list.length) % list.length;
  else if (event.key === 'Home') nextIndex = 0;
  else if (event.key === 'End') nextIndex = list.length - 1;
  if (nextIndex === null) return;
  event.preventDefault();
  const next = list[nextIndex];
  if (next) {
    selectTool(next.id);
    document.getElementById(`devtool-tab-${next.id}`)?.focus();
  }
}

unsaved.set(props.id, () => Object.values(dirtyMap).some(Boolean));
onBeforeUnmount(() => unsaved.delete(props.id));

function loadExampleForActiveTool() {
  if (textActive.value) textWorkspace.value?.loadExample();
  else if (utilActive.value) utilWorkspace.value?.loadExample();
  else if (diagActive.value) diagWorkspace.value?.loadExample();
  else if (designActive.value) designWorkspace.value?.loadExample();
  else if (codesActive.value) codesWorkspace.value?.loadExample();
}

async function handleExplicitCopy() {
  if (textActive.value) await textWorkspace.value?.copyOutput();
  else if (utilActive.value) await utilWorkspace.value?.copyOutput();
  else if (diagActive.value) await diagWorkspace.value?.copyOutput();
  else if (designActive.value) await designWorkspace.value?.copyOutput();
  else if (codesActive.value) await codesWorkspace.value?.copyOutput();
}

defineExpose({
  activeToolId,
  u05RevealSecrets,
  u06RevealHarSecrets,
  u06RevealHarBodies,
  loadExampleForActiveTool,
  handleExplicitCopy,
});
</script>

<template>
  <section class="devtools-shell" aria-label="Developer Tools Workspace">
    <header :inert="expanded" class="devtools-header">
      <div class="row wrap">
        <h1>Developer Tools</h1>
        <span class="chip">Offline</span>
        <span class="muted header-note">Local only — clipboard never read or written automatically</span>
      </div>
    </header>

    <div class="devtools-body">
      <aside :inert="expanded" class="devtools-sidebar scroll" aria-label="Developer tool picker">
        <div class="sidebar-search">
          <label class="sr" for="devtools-search">Search developer tools</label>
          <input
            id="devtools-search"
            v-model="searchQuery"
            type="search"
            class="input"
            placeholder="Search tools…"
            data-testid="devtools-search-input"
          />
        </div>

        <span class="sidebar-label">Tools · {{ filteredTools.length }}</span>
        <nav class="tool-list" role="tablist" aria-orientation="vertical" aria-label="Developer tools">
          <button
            v-for="(tool, index) in filteredTools"
            :id="`devtool-tab-${tool.id}`"
            :key="tool.id"
            type="button"
            role="tab"
            :aria-selected="activeToolId === tool.id"
            aria-controls="devtool-panel"
            :tabindex="tabStop === tool.id ? 0 : -1"
            class="tool-item"
            :class="{ active: activeToolId === tool.id }"
            :data-testid="`tool-tab-${tool.id}`"
            @click="selectTool(tool.id)"
            @keydown="onSidebarKeydown($event, index)"
          >
            <span class="tool-icon"><AppIcon :name="toolIcons[tool.id]" :size="17" /></span>
            <span class="tool-text">
              <span class="tool-title">{{ tool.title }}</span>
              <span class="tool-cat">{{ tool.category }}</span>
            </span>
            <span class="tool-code">{{ tool.code }}</span>
          </button>
        </nav>

        <p v-if="filteredTools.length === 0" class="muted empty-search" role="status">
          No matching tool. Clear the filter to show all tools.
        </p>
      </aside>

      <div
        id="devtool-panel"
        ref="panel"
        class="devtools-main"
        :class="{ 'mail-main': emailActive, expanded: expanded && visible }"
        role="tabpanel"
        aria-labelledby="devtool-title"
        @keydown.esc="restore"
      >
        <!-- Protected Email Sandbox topbar & view (unchanged) -->
        <template v-if="emailActive">
          <div class="tool-topbar fit-760">
            <div class="stack topbar-info">
              <div class="row wrap">
                <h2 id="devtool-title">{{ activeTool.title }}</h2>
                <span class="chip subtle">{{ activeTool.code }}</span>
                <span class="privacy-badge warn" data-testid="email-privacy-badge">Local only — never delivers</span>
              </div>
              <p class="hint">{{ activeTool.summary }}</p>
            </div>
            <div class="row">
              <WorkspaceSize v-model="expanded" />
            </div>
          </div>
          <EmailSandboxView />
        </template>

        <!-- Protected JSON Studio (unchanged) -->
        <KeepAlive>
          <JsonStudio
            v-if="jsonActive"
            ref="jsonStudio"
            :initial="props.studioMode === 'compare' ? 'compare' : props.initialTool"
            @dirty="dirtyMap.json = $event"
          >
            <template #size><WorkspaceSize v-model="expanded" /></template>
          </JsonStudio>
        </KeepAlive>

        <!-- Redesigned Text & Utilities -->
        <KeepAlive>
          <TextTransformWorkspace
            v-if="textActive"
            ref="textWorkspace"
            :active-mode="textMode"
            :requested-transform="requestedTransform"
            :transform-serial="transformSerial"
            @select-mode="selectTextUtilitiesMode"
            @dirty="dirtyMap.text = $event"
          >
            <template #size><WorkspaceSize v-model="expanded" /></template>
          </TextTransformWorkspace>
        </KeepAlive>
        <KeepAlive>
          <UtilitiesWorkspace
            v-if="utilActive"
            ref="utilWorkspace"
            :active-mode="utilMode"
            @select-mode="selectTextUtilitiesMode"
            @dirty="dirtyMap.util = $event"
          >
            <template #size><WorkspaceSize v-model="expanded" /></template>
          </UtilitiesWorkspace>
        </KeepAlive>

        <!-- Redesigned Diagnostics -->
        <KeepAlive>
          <DiagnosticsWorkspace
            v-if="diagActive"
            ref="diagWorkspace"
            :active-mode="diagMode"
            @select-mode="selectDiagnosticsMode"
            @dirty="dirtyMap.diag = $event"
            @open-timestamp="handleOpenTimestamp"
          >
            <template #size><WorkspaceSize v-model="expanded" /></template>
          </DiagnosticsWorkspace>
        </KeepAlive>

        <!-- Redesigned Design & Web Helpers -->
        <KeepAlive>
          <DesignWorkspace v-if="designActive" ref="designWorkspace" @dirty="dirtyMap.design = $event">
            <template #size><WorkspaceSize v-model="expanded" /></template>
          </DesignWorkspace>
        </KeepAlive>

        <!-- Redesigned QR & Barcodes -->
        <KeepAlive>
          <CodesWorkspace v-if="codesActive" ref="codesWorkspace" @dirty="dirtyMap.codes = $event">
            <template #size><WorkspaceSize v-model="expanded" /></template>
          </CodesWorkspace>
        </KeepAlive>
      </div>
    </div>
  </section>
</template>

<style scoped>
.devtools-shell {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  overflow: auto;
  background: var(--canvas);
  color: var(--ink);
}

.devtools-main.expanded {
  position: fixed;
  inset: 0;
  z-index: 45;
  background: var(--canvas);
  padding: 16px;
}

.mail-main > .tool-topbar {
  flex: none;
}

.mail-main > .email-sandbox {
  flex: 1 0 440px;
  height: 0;
}

.devtools-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 16px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
  flex: none;
}

.header-note {
  font-size: 12.5px;
}

.chip {
  display: inline-flex;
  align-items: center;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 11.5px;
  font-weight: 600;
  background: var(--tint);
  color: var(--tint-ink);
}

.chip.subtle {
  background: var(--sunken);
  color: var(--muted);
}

.devtools-body {
  display: grid;
  grid-template-columns: 228px minmax(0, 1fr);
  flex: 1;
  min-height: 0;
  overflow: hidden;
}

.devtools-sidebar {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  background: var(--panel);
  border-right: 1px solid var(--line);
  min-height: 0;
}

.sidebar-label {
  padding: 2px 2px 0;
  color: var(--muted);
  font-size: 11px;
  font-weight: 650;
  letter-spacing: 0.05em;
  text-transform: uppercase;
}

.tool-list {
  display: grid;
  gap: 4px;
}

.tool-item {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 6px 8px;
  border-radius: var(--r);
  border: 1px solid transparent;
  text-align: left;
  transition:
    background var(--fast),
    border-color var(--fast);
}

.tool-item:hover {
  background: var(--sunken);
}

.tool-item.active {
  background: var(--tint);
  color: var(--tint-ink);
  border-color: var(--action);
}

.tool-icon {
  display: grid;
  place-items: center;
  width: 26px;
  height: 26px;
  flex: none;
  border-radius: 8px;
  background: var(--sunken);
  color: var(--muted);
}

.tool-item.active .tool-icon {
  background: var(--panel);
  color: var(--action);
}

.tool-text {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
  flex: 1;
}

.tool-title {
  font-size: 13px;
  line-height: 1.2;
}

.tool-cat {
  font-size: 11px;
  color: var(--muted);
}

.tool-code {
  flex: none;
  font-size: 12px;
  color: var(--muted);
  font-variant-numeric: tabular-nums;
}

.empty-search {
  font-size: 12.5px;
  padding: 8px 4px;
}

.devtools-main {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px 16px;
  min-height: 0;
  min-width: 0;
  overflow: auto;
}

.tool-topbar {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px 12px;
  padding-bottom: 10px;
  border-bottom: 1px solid var(--line);
  flex: none;
}

.stack.topbar-info {
  flex: 1 1 280px;
  gap: 4px;
  min-width: 0;
}

.tool-topbar > .row {
  flex: none;
}

.wrap {
  flex-wrap: wrap;
}

.privacy-badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 9px;
  border-radius: 999px;
  font-size: 12px;
  font-weight: 600;
}

.privacy-badge.warn {
  background: var(--warn-tint);
  color: var(--warn);
}

@media (max-width: 1250px) {
  .devtools-body {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: auto minmax(200px, 1fr);
    overflow: auto;
  }
  .devtools-sidebar {
    flex-direction: row;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 10px;
    padding: 8px 12px;
    border-right: 0;
    border-bottom: 1px solid var(--line);
    min-height: 96px;
    max-height: 34vh;
    overflow-y: auto;
  }
  .sidebar-search {
    flex: 1 1 190px;
    max-width: 260px;
  }
  .sidebar-label {
    display: none;
  }
  .tool-list {
    display: flex;
    flex-wrap: wrap;
    flex: 1 1 480px;
    gap: 4px;
  }
  .tool-item {
    width: auto;
    flex: 0 1 auto;
    padding: 5px 8px;
  }
  .tool-item .tool-cat,
  .tool-item .tool-code {
    display: none;
  }
  .tool-icon {
    width: 22px;
    height: 22px;
  }
}

@media (max-width: 920px) {
  .header-note {
    display: none;
  }
  .devtools-main {
    padding: 10px 12px;
  }
}

@media (max-width: 680px) {
  .devtools-sidebar {
    max-height: 40vh;
  }
  .sidebar-search {
    max-width: none;
    flex-basis: 100%;
  }
  .tool-list {
    flex-basis: 100%;
  }
  .tool-title {
    font-size: 12px;
  }
}
</style>
