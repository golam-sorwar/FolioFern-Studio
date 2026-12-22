<script setup lang="ts">
/** One open tab. Hidden tabs keep their state; closing a tab releases everything it held. */
import { computed, defineAsyncComponent, provide } from 'vue';
import { tabVisible } from '@/lib/shortcuts';
import { activeId, type Tab } from '@/lib/store';
import { toolById } from '@/lib/tools';
const BatchView = defineAsyncComponent(() => import('./BatchView.vue')),
  CheckDocs = defineAsyncComponent(() => import('./CheckDocs.vue')),
  CompareDocs = defineAsyncComponent(() => import('./CompareDocs.vue')),
  CompressView = defineAsyncComponent(() => import('./CompressView.vue'));
const ReviewText = defineAsyncComponent(() => import('./ReviewText.vue'));
const ImageStudio = defineAsyncComponent(() => import('./ImageStudio.vue')),
  PdfEditor = defineAsyncComponent(() => import('./PdfEditor.vue')),
  ToolView = defineAsyncComponent(() => import('./ToolView.vue'));
const props = defineProps<{ tab: Tab }>();
provide(
  tabVisible,
  computed(() => props.tab.id === activeId.value),
);
const form = computed(() => {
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
        :files="tab.files" /><CheckDocs v-else-if="tab.tool === 'check'" :files="tab.files" /><ReviewText
        v-else-if="tab.tool === 'review-ocr'"
        :id="tab.id"
        :files="tab.files" /><ToolView v-else-if="form" :id="tab.id" :tool="form" :files="tab.files"
    /></template>
  </div>
</template>
<style scoped>
.host {
  height: 100%;
}
</style>
