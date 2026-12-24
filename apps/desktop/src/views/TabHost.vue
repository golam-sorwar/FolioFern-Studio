<script setup lang="ts">
/** One open tab. Hidden tabs keep their state; closing a tab releases everything it held. */
import { computed, defineAsyncComponent, provide } from 'vue';
import { tabVisible } from '@/lib/shortcuts';
import { commandTool, understand } from '@/lib/commands';
import { activeId, capabilities, notify, reviewedTables, settings, type Tab } from '@/lib/store';
import { toolById } from '@/lib/tools';
const BatchView = defineAsyncComponent(() => import('./BatchView.vue')),
  PrepareView = defineAsyncComponent(() => import('./PrepareView.vue')),
  CheckDocs = defineAsyncComponent(() => import('./CheckDocs.vue')),
  CompareDocs = defineAsyncComponent(() => import('./CompareDocs.vue')),
  CompressView = defineAsyncComponent(() => import('./CompressView.vue'));
const TablesView = defineAsyncComponent(() => import('./TablesView.vue')),
  ScanView = defineAsyncComponent(() => import('./ScanView.vue')),
  TransferView = defineAsyncComponent(() => import('./TransferView.vue'));
const CleanView = defineAsyncComponent(() => import('./CleanView.vue')),
  DataMerge = defineAsyncComponent(() => import('./DataMerge.vue')),
  FormBuilder = defineAsyncComponent(() => import('./FormBuilder.vue')),
  RedactMany = defineAsyncComponent(() => import('./RedactMany.vue'));
const CaptureView = defineAsyncComponent(() => import('./CaptureView.vue'));
const DataStudio = defineAsyncComponent(() => import('./DataStudio.vue'));
const FilesView = defineAsyncComponent(() => import('./FilesView.vue'));
const DevToolsView = defineAsyncComponent(() => import('./DevToolsView.vue'));
const MarkdownStudio = defineAsyncComponent(() => import('./MarkdownStudio.vue'));
const ReviewText = defineAsyncComponent(() => import('./ReviewText.vue'));
const ImageStudio = defineAsyncComponent(() => import('./ImageStudio.vue')),
  PdfEditor = defineAsyncComponent(() => import('./PdfEditor.vue')),
  ToolView = defineAsyncComponent(() => import('./ToolView.vue'));
const props = defineProps<{ tab: Tab }>();
provide(
  tabVisible,
  computed(() => props.tab.id === activeId.value),
);
const asked = props.tab.kind === 'tool' && props.tab.tool === 'command' ? props.tab.values : undefined;
const command = asked
  ? understand(String(asked.text), capabilities.value?.ocrLanguages ?? [], settings.ocrLanguages).commands[Number(asked.option)]
  : undefined;
const devIds = new Set(['structured', 'codegen', 'text', 'utilities', 'logs-env', 'http-jwt', 'design', 'codes']);
function devTool(
  tab: Tab,
): 'structured' | 'codegen' | 'text' | 'utilities' | 'logs-env' | 'http-jwt' | 'design' | 'codes' | undefined {
  const id = tab.kind === 'tool' ? String(tab.values?.utility ?? '') : '';
  return devIds.has(id)
    ? (id as 'structured' | 'codegen' | 'text' | 'utilities' | 'logs-env' | 'http-jwt' | 'design' | 'codes')
    : undefined;
}
function onCapture(payload: { outcome: { savedPixels: boolean; message: string } }) {
  notify(
    'Capture stays on this computer',
    payload.outcome.savedPixels
      ? 'A real screen still needs the system capture tool. Open a picture to annotate it.'
      : payload.outcome.message || 'Nothing was captured.',
  );
}
function onTable() {
  notify(
    'Review the table here',
    'A simulated table is not sent on as a finished import. Open Data Studio with a saved table when you are ready.',
  );
}
function onRecord() {
  notify('Recording stays in this tab', 'Saving a real recording needs the system capture tool.');
}
const form = computed(() => {
  if (command) return commandTool(command);
  const t = props.tab.kind === 'tool' ? toolById(props.tab.tool) : undefined;
  return t?.view === 'form' ? t : undefined;
});
</script>
<template>
  <div class="host">
    <BatchView v-if="tab.kind === 'batch'" />
    <template v-else-if="tab.kind === 'document'"
      ><PdfEditor v-if="tab.session.info.type === 'pdf'" :tab="tab" /><ImageStudio v-else :tab="tab"
    /></template>
    <template v-else-if="tab.kind === 'tool'"
      ><CompressView v-if="tab.tool === 'compress-image'" :files="tab.files" /><CompareDocs
        v-else-if="tab.tool === 'compare'"
        :files="tab.files" /><PrepareView
        v-else-if="tab.tool === 'prepare-upload'"
        :id="tab.id"
        :files="tab.files"
        :preset="String(tab.values?.preset ?? '')" /><CheckDocs v-else-if="tab.tool === 'check'" :files="tab.files" /><CleanView
        v-else-if="tab.tool === 'sanitise'"
        :id="tab.id"
        :files="tab.files" /><RedactMany v-else-if="tab.tool === 'find-redact'" :id="tab.id" :files="tab.files" /><FormBuilder
        v-else-if="tab.tool === 'build-form'"
        :id="tab.id"
        :files="tab.files" /><DataMerge v-else-if="tab.tool === 'fill-copies'" :id="tab.id" :files="tab.files" /><ReviewText
        v-else-if="tab.tool === 'review-ocr'"
        :id="tab.id"
        :files="tab.files" /><TablesView v-else-if="tab.tool === 'tables'" :id="tab.id" :files="tab.files" /><ScanView
        v-else-if="tab.tool === 'scan'"
        :id="tab.id" /><MarkdownStudio v-else-if="tab.tool === 'markdown-studio'" :id="tab.id" :files="tab.files" /><DataStudio
        v-else-if="tab.tool === 'data-studio'"
        :id="tab.id"
        :files="tab.files"
        :initial-left="reviewedTables.get(tab.id) ?? null" /><CaptureView
        v-else-if="tab.tool === 'capture'"
        :id="tab.id"
        @capture="onCapture"
        @send-to-data-studio="onTable"
        @record-stop="onRecord" /><FilesView
        v-else-if="tab.tool === 'files'"
        :section="String(tab.values?.section ?? '')"
        :incoming="tab.files" /><DevToolsView
        v-else-if="tab.tool === 'developer-tools'"
        :initial-tool="devTool(tab) ?? 'structured'" /><TransferView
        v-else-if="tab.tool === 'copy-files'"
        :id="tab.id" /><ToolView v-else-if="form" :id="tab.id" :tool="form" :files="tab.files" :values="tab.values ?? {}"
    /></template>
  </div>
</template>
<style scoped>
.host {
  height: 100%;
}
</style>
