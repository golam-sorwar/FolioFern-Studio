<script setup lang="ts">
/** Words, address and look of a link or a picture. */
import { computed, reactive, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type { Desk } from '@/lib/markdown/desk';
import { decode } from '@/lib/markdown/figures';
import { write, type Linked } from '@/lib/markdown/links';
import { report } from '@/lib/store';
const props = defineProps<{ desk: Desk; now: Omit<Linked, 'range'>; known: boolean }>();
const emit = defineEmits<{ close: []; put: [string]; remove: [] }>();
const x = reactive({ ...props.now });
const width = /(?:^|\s)width=(\d{1,3})%/.exec(props.now.attributes)?.[1];
const wide = ref(width ?? ''),
  align = ref(/(?:^|\s)align=(left|center|right)/.exec(props.now.attributes)?.[1] ?? '');
const headings = computed(() => props.desk.headings.value.filter((h) => h.words.trim()).slice(0, 500));
async function choose() {
  try {
    const a = await props.desk.choose(x.picture);
    if (!a) return;
    x.address = a;
    const name = decode(a.split('/').pop()!.replace(/>$/, '')).replace(/\.\w+$/, '');
    x.words ||= x.picture ? name.replace(/[-_]+/g, ' ') : name;
  } catch (e) {
    report(e);
  }
}
function done() {
  if (!x.address.trim()) return;
  let attributes = x.attributes;
  if (x.picture) {
    attributes = attributes.replace(/(^|\s)(width|align)=("[^"]*"|\S+)/g, ' ').trim();
    if (wide.value) attributes += ` width=${wide.value}%`;
    if (align.value) attributes += ` align=${align.value}`;
  }
  // An address picked here may be written in angle brackets already.
  emit('put', write({ ...x, address: x.address.trim().replace(/^<(.*)>$/, '$1'), attributes: attributes.trim() }));
}
</script>
<template>
  <ModalDialog :title="x.picture ? 'Picture' : 'Link'" @close="emit('close')">
    <form class="stack" @submit.prevent="done">
      <label class="field"
        ><span class="label">{{ x.picture ? 'What the picture shows' : 'Words' }}</span
        ><input v-model="x.words" class="input" :autofocus="!x.words" /><span v-if="x.picture" class="hint"
          >Read aloud by screen readers and shown when the picture is missing</span
        ></label
      >
      <div class="field">
        <label class="label" for="md-address">Address</label>
        <div class="row">
          <input id="md-address" v-model="x.address" class="input grow" :autofocus="!!x.words" spellcheck="false" />
          <button type="button" class="btn" @click="choose"><AppIcon name="open" :size="17" />File…</button>
        </div>
        <span v-if="desk.folder.value === null" class="hint"
          >Save the document first, so that files beside it get a short address.</span
        >
      </div>
      <label v-if="!x.picture && headings.length" class="field"
        ><span class="label">Or a heading in this document</span
        ><select
          class="select"
          :value="x.address.startsWith('#') ? x.address : ''"
          @change="x.address = ($event.target as HTMLSelectElement).value"
        >
          <option value=""></option>
          <option v-for="h in headings" :key="h.anchor" :value="`#${h.anchor}`">{{ h.words }}</option>
        </select></label
      >
      <template v-if="x.picture">
        <label class="field"><span class="label">Text below the picture</span><input v-model="x.title" class="input" /></label>
        <div class="row">
          <label class="field grow"
            ><span class="label">Width</span
            ><select v-model="wide" class="select">
              <option value="">Its own</option>
              <option v-if="wide && !['25', '50', '75', '100'].includes(wide)" :value="wide">{{ wide }}%</option>
              <option value="25">A quarter</option>
              <option value="50">Half</option>
              <option value="75">Three quarters</option>
              <option value="100">Full</option>
            </select></label
          ><label class="field grow"
            ><span class="label">Place</span
            ><select v-model="align" class="select">
              <option value="">Usual</option>
              <option value="left">Left</option>
              <option value="center">Middle</option>
              <option value="right">Right</option>
            </select></label
          >
        </div>
      </template>
      <div class="actions">
        <button v-if="known && !x.picture" type="button" class="btn" @click="emit('remove')">Remove the link</button
        ><span class="grow" /> <button type="button" class="btn" @click="emit('close')">Cancel</button
        ><button type="submit" class="btn primary" :disabled="!x.address.trim()">{{ known ? 'Change' : 'Insert' }}</button>
      </div>
    </form>
  </ModalDialog>
</template>
<style scoped>
.actions {
  display: flex;
  gap: 8px;
}
</style>
