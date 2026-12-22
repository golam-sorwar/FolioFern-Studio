<script setup lang="ts">
/** Reads a scanned page and turns the chosen paragraphs into text that can be edited. */
import { computed, inject, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import LanguageField from '@/components/LanguageField.vue';
import { editorKey } from '@/lib/editor';
import { settings } from '@/lib/store';
defineEmits<{ close: [] }>();
const ed = inject(editorKey)!;
const languages = ref([...settings.ocrLanguages]);
const scan = computed(() => ed.scan.value),
  chosen = computed(() => scan.value?.chosen.map((i) => scan.value!.parts[i]!) ?? []);
const all = () => {
  const s = scan.value;
  if (s) s.chosen = s.chosen.length === s.parts.length ? [] : s.parts.map((_, i) => i);
};
</script>
<template>
  <section class="scan" aria-label="Editable text from a scan">
    <template v-if="!scan">
      <LanguageField v-model="languages" label="Languages on this page" />
      <div class="two">
        <button type="button" class="btn" @click="$emit('close')">Cancel</button
        ><button type="button" class="btn primary" :disabled="ed.busy.value || !languages.length" @click="ed.readScan(languages)">
          {{ ed.busy.value ? 'Reading…' : 'Find text' }}
        </button>
      </div>
    </template>
    <p v-else-if="!scan.parts.length" class="muted">
      No text was found on this page. <button type="button" class="link" @click="$emit('close')">Close</button>
    </p>
    <template v-else>
      <p class="muted">Click the paragraphs to change. Their letters are taken out of the scan and real text is put there.</p>
      <button type="button" class="link start" @click="all">
        {{ scan.chosen.length === scan.parts.length ? 'Choose none' : 'Choose all' }}
      </button>
      <label v-for="p in chosen" :key="p.area.y + p.area.x" class="field">
        <span class="label">Text to write</span>
        <textarea v-model="p.text" class="input" :rows="Math.min(8, p.lines.length + 1)" />
        <span v-if="p.unsure.length" class="hint warnings"
          ><AppIcon name="warning" :size="16" /> Check: {{ p.unsure.slice(0, 8).join(', ') }}</span
        >
      </label>
      <template v-if="chosen.length">
        <label class="field"
          ><span class="label">Font</span
          ><select v-model="scan.font" class="input">
            <option value="">Closest to the scan</option>
            <option value="sans">Liberation Sans, like Arial</option>
            <option value="serif">Liberation Serif, like Times</option>
            <option value="mono">Liberation Mono, like Courier</option>
          </select></label
        >
        <label class="field"
          ><span class="label">Weight</span
          ><select v-model="scan.weight" class="input">
            <option value="scan">As in the scan</option>
            <option value="regular">Regular</option>
            <option value="bold">Bold</option>
          </select></label
        >
        <p class="hint">
          The new letters resemble the old ones but aren’t the same. This is a correction, not a way to remove secrets: use Redact
          for that.
        </p>
      </template>
      <div class="two">
        <button type="button" class="btn" @click="$emit('close')">Done</button
        ><button type="button" class="btn primary" :disabled="ed.busy.value || !chosen.length" @click="ed.rebuildScan()">
          Make editable
        </button>
      </div>
    </template>
  </section>
</template>
<style scoped>
.scan {
  display: grid;
  gap: var(--s3, 12px);
}
.two {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.link.start {
  justify-self: start;
}
textarea {
  resize: vertical;
}
.warnings {
  display: flex;
  gap: 6px;
  align-items: start;
}
</style>
