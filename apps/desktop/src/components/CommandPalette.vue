<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue';
import { noun, type Command } from '@/lib/commands';
import { findAnything, type SearchRow } from '@/lib/search';
import {
  actions,
  active,
  capabilities,
  offeredFiles,
  openCommand,
  openSearched,
  palette,
  settings,
  show,
  type Action,
} from '@/lib/store';
import { findTools, suited } from '@/lib/tools';
import { openUpdates } from '@/lib/updates';
import AppIcon from './AppIcon.vue';
import ModalDialog from './ModalDialog.vue';
const query = ref(''),
  at = ref(0);
const searched = computed(() => findAnything(query.value, capabilities.value?.ocrLanguages ?? [], settings.ocrLanguages));
type Row = SearchRow | { key: string; action: Action };
/** A tool whose name is being typed comes first, then what the words ask for. */
const found = computed<Row[]>(() => {
  const typed = query.value.trim().toLowerCase();
  // Before anything is typed, tools that suit the open file come first.
  if (!typed)
    return [...new Set([...(present.value[0] ? suited(present.value[0]) : []), ...findTools('')])]
      .slice(0, 9)
      .map((tool) => ({ key: tool.id, tool }));
  const list = searched.value.rows,
    first = list[0];
  const named = !!first && 'tool' in first && first.tool.name.toLowerCase().startsWith(typed);
  const own: Row[] = (actions.get(active.value.id) ?? [])
    .filter((a) => typed.split(/\s+/).every((w) => `${a.label} ${a.words ?? ''}`.toLowerCase().includes(w)))
    .slice(0, 5)
    .map((action, i) => ({ key: `do-${i}`, action }));
  return (named ? [...list.slice(0, 1), ...own, ...list.slice(1)] : [...own, ...list]).slice(0, 9);
});
const missed = computed(() => searched.value.missed);
/** The document in front is what a request about it means, with its unsaved changes. */
const present = computed(() => {
  const t = active.value;
  return t.kind === 'document'
    ? [{ handle: t.session.session, revision: '', name: t.file.name, bytes: t.session.bytes, info: t.session.info, error: null }]
    : t.kind === 'tool'
      ? t.files
      : offeredFiles();
});
const filesFor = (c: Command) => present.value.filter((f) => f.info?.type === c.kind);
const scope = (c: Command) => {
  const f = filesFor(c);
  return f.length ? (f.length === 1 ? f[0]!.name : `${f.length} files`) : `${noun[c.kind]} you choose next`;
};
watch(found, (list) => {
  if (at.value >= list.length) at.value = 0;
});
watch(at, async (i) => {
  await nextTick();
  document.getElementById('pal-' + i)?.scrollIntoView?.({ block: 'nearest' });
});
watch(query, () => {
  at.value = 0;
});
function go(r?: Row) {
  if (!r) return;
  // Read before closing: what the box found is gone with it.
  const asked = query.value,
    files = 'command' in r ? filesFor(r.command) : [];
  palette.value = false;
  const trigger = document.activeElement;
  if ('action' in r) r.action.run();
  else if ('tool' in r) openSearched(asked, r.tool.id);
  else if ('place' in r) r.place === 'updates' ? openUpdates() : show(r.place);
  else openCommand(asked, r.option, files);
  if (!('action' in r))
    void nextTick(() => {
      if (
        !document.querySelector('[aria-modal=true]') &&
        (document.activeElement === document.body || document.activeElement === trigger)
      )
        document.getElementById('main')?.focus();
    });
}
</script>
<template>
  <ModalDialog title="Find a tool or say what to do" class="palette" @close="palette = false">
    <input
      v-model="query"
      class="input big"
      autofocus
      placeholder="Try “extract pages 5-12” or “HEIC”"
      role="combobox"
      aria-expanded="true"
      aria-controls="palette-list"
      aria-label="Search tools"
      :aria-activedescendant="found.length ? `pal-${at}` : undefined"
      @keydown.down.prevent="at = Math.max(0, Math.min(found.length - 1, at + 1))"
      @keydown.up.prevent="at = Math.max(0, at - 1)"
      @keydown.enter="
        if (!$event.isComposing) {
          $event.preventDefault();
          go(found[at]);
        }
      "
    />
    <p v-if="found.length && query" :class="{ sr: !searched.closest }" role="status">
      {{ searched.closest ? 'Closest tools · ' : '' }}{{ found.length }} results
    </p>
    <ul id="palette-list" role="listbox" aria-label="Tools">
      <li
        v-for="(r, i) in found"
        :id="`pal-${i}`"
        :key="r.key"
        role="option"
        :aria-selected="i === at"
        @pointermove="at = i"
        @click="go(r)"
      >
        <template v-if="'place' in r"
          ><AppIcon :name="r.place === 'history' ? 'history' : 'settings'" /><span class="grow"
            ><strong>{{ r.name }}</strong
            ><span class="muted clip">{{ r.summary }}</span></span
          ></template
        ><template v-else-if="'tool' in r"
          ><AppIcon :name="r.tool.icon" /><span class="grow"
            ><strong>{{ r.tool.name }}</strong
            ><span class="muted clip">{{ r.tool.summary }}</span></span
          ></template
        ><template v-else-if="'action' in r"
          ><AppIcon :name="r.action.icon" /><span class="grow"
            ><strong>{{ r.action.label }}</strong
            ><span class="muted clip">In {{ active.title }}</span></span
          ></template
        ><template v-else
          ><AppIcon name="play" /><span class="grow"
            ><strong>{{ r.command.title }}</strong
            ><span class="muted">{{ r.command.steps.join(', then ') }}</span
            ><span class="muted clip">{{ scope(r.command) }}. {{ r.command.output }}.</span></span
          ></template
        >
      </li>
    </ul>
    <p v-if="missed" class="muted" role="status">
      “{{ missed }}” isn’t something this box understands. Name the pages, size, format or language, for example “compress below 2
      MB”.
    </p>
    <p v-if="!found.length && !missed" role="status" class="muted">
      No tool matches. Try a simpler word, such as “crop” or “sign”.
    </p>
  </ModalDialog>
</template>
<style scoped>
.big {
  min-height: 42px;
  font-size: 16px;
}
ul {
  display: grid;
  gap: 2px;
  margin: 0 -8px;
}
li {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 8px 10px;
  border-radius: var(--r);
}
li[aria-selected='true'] {
  background: var(--tint);
}
li > svg {
  color: var(--action);
}
li .grow {
  display: grid;
  font-size: 13px;
}
li strong {
  font-size: 14px;
  font-weight: 550;
}
.palette :deep(.dialog) {
  width: min(560px, 100%);
  align-self: start;
  margin-top: 8vh;
}
</style>
