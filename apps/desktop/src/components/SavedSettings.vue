<script setup lang="ts">
/** Settings of one tool under a name. They are ordinary recipes, so Batch and folder rules can use them too. */
import { computed, onMounted, ref } from 'vue';
import type { Recipe } from '@/bindings/Recipe';
import type { SavedRecipe } from '@/bindings/SavedRecipe';
import { call } from '@/lib/bridge';
import { notify, report, settings } from '@/lib/store';
import type { Tool, Values } from '@/lib/tools';
import ModalDialog from './ModalDialog.vue';
const props = defineProps<{ tool: Extract<Tool, { view: 'form' }>; blocked: boolean }>();
const values = defineModel<Values>({ required: true });
const all = ref<SavedRecipe[]>([]),
  chosen = ref(''),
  naming = ref<string | null>(null);
const fitting = computed(() =>
  all.value.flatMap((r) => {
    const v = props.tool.kept?.(r.recipe.steps);
    return v ? [{ name: r.name, values: v }] : [];
  }),
);
async function load() {
  try {
    all.value = (await call('recipes')).recipes;
  } catch (e) {
    report(e);
  }
}
onMounted(load);
function use() {
  const r = fitting.value.find((x) => x.name === chosen.value);
  if (r) values.value = { ...values.value, ...r.values };
}
async function save() {
  const name = naming.value?.trim();
  if (!name) return;
  const p = props.tool.build(values.value, []);
  const recipe: Recipe = {
    version: 1,
    input: props.tool.kinds[0]!,
    steps: p.steps,
    output: { name: p.pattern, conflict: settings.conflict },
  };
  try {
    await call('saveRecipe', { name, recipe });
    await load();
    chosen.value = name;
    naming.value = null;
    notify('Settings saved', name);
  } catch (e) {
    report(e);
  }
}
</script>
<template>
  <div class="field">
    <label v-if="fitting.length" class="field"
      ><span class="label">Saved settings</span
      ><select v-model="chosen" class="select" @change="use">
        <option value="">Choose…</option>
        <option v-for="r in fitting" :key="r.name" :value="r.name">{{ r.name }}</option>
      </select></label
    >
    <button type="button" class="link start" :disabled="blocked" @click="naming = chosen">Save these settings…</button>
    <ModalDialog v-if="naming !== null" title="Save these settings" @close="naming = null"
      ><form class="stack" @submit.prevent="save">
        <label class="field"
          ><span class="label">Name</span
          ><input v-model="naming" class="input" autofocus maxlength="60" placeholder="For example Reports on A4"
        /></label>
        <p class="hint">A saved name that exists already is replaced. Batch and folder rules can use it too.</p>
        <div class="actions">
          <button type="button" class="btn" @click="naming = null">Cancel</button
          ><button type="submit" class="btn primary" :disabled="!naming.trim()">Save</button>
        </div>
      </form></ModalDialog
    >
  </div>
</template>
