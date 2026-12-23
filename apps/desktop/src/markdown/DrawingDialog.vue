<script setup lang="ts">
/** Working examples of drawings, each shown before it is put in. */
import { computed, onMounted, ref, shallowRef, watch } from 'vue';
import type { MarkdownDrawing } from '@/bindings/MarkdownDrawing';
import type { MdDrawingTemplate } from '@/bindings/MdDrawingTemplate';
import DrawingView from '@/components/DrawingView.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { ask, type Desk } from '@/lib/markdown/desk';
import { fence, templates } from '@/lib/markdown/drawings';
import { report } from '@/lib/store';
const props = defineProps<{ desk: Desk }>();
const emit = defineEmits<{ close: []; put: [MdDrawingTemplate] }>();
const all = shallowRef<MdDrawingTemplate[]>([]),
  at = ref(0),
  made = shallowRef<MarkdownDrawing | null>(null);
const groups = computed(() => [...new Set(all.value.map((t) => t.group))]);
onMounted(async () => {
  try {
    all.value = await templates();
  } catch (e) {
    report(e);
    emit('close');
  }
});
watch([all, at], async () => {
  const t = all.value[at.value];
  if (!t) return;
  try {
    const m = await ask<MarkdownDrawing>({
      act: 'drawing',
      session: props.desk.session,
      fence: fence(0, t.language, '', t.source),
    });
    if (all.value[at.value] === t) made.value = m;
  } catch (e) {
    report(e);
  }
});
</script>
<template>
  <ModalDialog title="Insert a drawing" class="large" @close="emit('close')">
    <form class="stack" @submit.prevent="all[at] && emit('put', all[at]!)">
      <label class="field"
        ><span class="label">Example</span
        ><select v-model.number="at" class="select" autofocus>
          <optgroup v-for="g in groups" :key="g" :label="g">
            <template v-for="(t, i) in all" :key="i"
              ><option v-if="t.group === g" :value="i">{{ t.name }}</option></template
            >
          </optgroup>
        </select></label
      >
      <div class="stage scroll" tabindex="0" aria-label="How it looks">
        <DrawingView v-if="made?.drawing" :drawing="made.drawing" :zoom="0.8" />
      </div>
      <p class="muted">The source goes into the document, where you replace the words and numbers with your own.</p>
      <div class="actions">
        <button type="button" class="btn" @click="emit('close')">Cancel</button
        ><button type="submit" class="btn primary" :disabled="!all.length">Insert</button>
      </div>
    </form>
  </ModalDialog>
</template>
<style scoped>
.stage {
  height: 280px;
  padding: 12px;
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: #fff;
}
.stage :deep(.sheet) {
  margin-inline: auto;
}
</style>
