<script setup lang="ts">
/** Saves an open document in another format. What that costs is said before anything is saved. */
import { computed, onMounted, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { useCandidate } from '@/lib/candidate';
import { explain, note, plural } from '@/lib/format';
import type { Desk } from '@/lib/markdown/desk';
import { mistakes } from '@/lib/markdown/drawings';
import { pagesOf, sourceOf, wrongIn } from '@/lib/markdown/pages';
import { formats, losses } from '@/lib/markdown/publish';
const props = defineProps<{
  desk: Desk;
  /** A selection that is saved as a picture. Without one, the whole document is saved. */
  part?: [number, number];
}>();
const emit = defineEmits<{ close: []; fix: [line: number] }>();
const own = props.part
    ? [
        ['png', 'PNG picture'],
        ['jpeg', 'JPEG picture'],
      ]
    : formats.filter(([f]) => f !== 'pdf'),
  to = ref(props.part ? 'png' : 'docx'),
  pages = pagesOf(props.desk);
const wrong = computed(() => Object.keys(wrongIn(pages)).length > 0);
const made = useCandidate(() => (wrong.value ? null : sourceOf(props.desk, pages, to.value, undefined, props.part)), 0);
onMounted(() => void made.make());
watch(to, () => made.touch());
const warnings = computed(() => made.outputs.value.flatMap((o) => o.facts.warnings)),
  faults = computed(() => mistakes(warnings.value));
/** First what is true for every document, then what was found in this one. */
const always = computed(() => losses(to.value)),
  here = computed(() =>
    [...new Set(warnings.value.filter((w) => w.code !== 'md-drawing-failed').map(note))].filter((t) => !always.value.includes(t)),
  );
const failed = computed(() => (made.error.value ? explain(made.error.value) : null));
async function save() {
  if (await made.save()) emit('close');
}
</script>
<template>
  <ModalDialog :title="part ? 'Save the selection as a picture' : 'Save in another format'" @close="emit('close')">
    <form class="stack" @submit.prevent="save">
      <label class="field"
        ><span class="label">Format</span
        ><select v-model="to" class="select" autofocus>
          <option v-for="[f, name] in own" :key="f" :value="f">{{ name }}</option>
        </select></label
      >
      <p v-if="wrong" class="note bad" role="alert">A page setting isn’t right. Correct it in the print preview first.</p>
      <div v-if="always.length" class="losses">
        <span class="label">In this format</span>
        <ul>
          <li v-for="t in always" :key="t">{{ t }}.</li>
        </ul>
      </div>
      <div v-if="!made.working.value && (here.length || faults.length)" class="losses">
        <span class="label">In this document</span>
        <ul>
          <li v-for="f in faults" :key="f.words">
            {{ f.words }}. The source stands in place of the drawing.
            <button type="button" class="link" @click="emit('fix', f.line)">Fix it</button>
          </li>
          <li v-for="t in here" :key="t">{{ t }}.</li>
        </ul>
      </div>
      <p v-if="failed" class="note bad" role="alert">{{ failed.title }}. {{ failed.next }}</p>
      <p class="hint" role="status">
        {{
          made.working.value
            ? 'Making the file…'
            : made.outputs.value.length > 1
              ? `${plural(made.outputs.value.length, 'file')} for a folder`
              : (made.output.value?.name ?? '')
        }}
      </p>
      <div class="actions">
        <button type="button" class="btn" @click="emit('close')">Cancel</button
        ><button type="submit" class="btn primary" :disabled="!made.ready.value">
          <AppIcon name="save" :size="17" />{{ faults.length ? 'Save with the source…' : 'Save…' }}
        </button>
      </div>
    </form>
  </ModalDialog>
</template>
<style scoped>
.losses ul {
  margin: 4px 0 0;
  padding-inline-start: 18px;
  max-height: 180px;
  overflow: auto;
}
</style>
