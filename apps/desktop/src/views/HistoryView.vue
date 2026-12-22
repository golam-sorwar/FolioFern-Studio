<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import type { HistoryItem } from '@/bindings/HistoryItem';
import AppIcon from '@/components/AppIcon.vue';
import FernArt from '@/components/FernArt.vue';
import FileThumb from '@/components/FileThumb.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import { call } from '@/lib/bridge';
import { bytes, plural } from '@/lib/format';
import { history, pickAndOpen, refreshHistory, reopen, report, saveSettings, settings } from '@/lib/store';
import { byDay } from '@/lib/history';
const query = ref(''),
  only = ref<'all' | 'opened' | 'saved'>('all'),
  asking = ref(false);
const shown = computed(() => {
  const q = query.value.trim().toLowerCase();
  return history.value.filter(
    (h) => (only.value === 'all' || h.what === only.value) && (!q || `${h.name} ${h.folder}`.toLowerCase().includes(q)),
  );
});
const days = computed(() => byDay(shown.value, new Date()));
const kinds: { value: 'all' | 'opened' | 'saved'; label: string }[] = [
  { value: 'all', label: 'All' },
  { value: 'opened', label: 'Opened' },
  { value: 'saved', label: 'Saved' },
];
const time = (h: HistoryItem) =>
  h.at ? new Date(h.at * 1000).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' }) : '';
async function forget(h: HistoryItem) {
  await call('forgetHistory', { id: h.id }).catch(report);
  await refreshHistory();
}
async function clear() {
  asking.value = false;
  await call('clearHistory').catch(report);
  await refreshHistory();
}
onMounted(refreshHistory);
</script>
<template>
  <div class="past scroll">
    <header>
      <div class="grow">
        <h1>History</h1>
        <p class="muted">Files you opened and saved. The list stays on this computer.</p>
      </div>
      <button v-if="history.length" type="button" class="btn" @click="asking = true">
        <AppIcon name="trash" :size="18" />Clear history
      </button>
    </header>
    <div v-if="!settings.keepRecents" class="empty">
      <FernArt />
      <h2>History is turned off</h2>
      <p class="muted">Turn it on to find files again after you close them. You can clear it at any time.</p>
      <button type="button" class="btn primary" @click="saveSettings({ keepRecents: true }).then(refreshHistory)">
        Turn on history
      </button>
    </div>
    <div v-else-if="!history.length" class="empty">
      <FernArt />
      <h2>Nothing here yet</h2>
      <p class="muted">Files you open and save from now on appear here.</p>
      <button type="button" class="btn primary" @click="pickAndOpen()">Open files</button>
    </div>
    <template v-else>
      <div class="row bar">
        <label class="search"
          ><AppIcon name="search" :size="19" /><input
            v-model="query"
            class="input"
            type="search"
            placeholder="Search by name or folder"
            aria-label="Search the history"
        /></label>
        <SegmentedControl v-model="only" label="Show" :options="kinds" />
      </div>
      <p v-if="!shown.length" class="muted">No file matches. Try a shorter word.</p>
      <section v-for="d in days" :key="d.name" :aria-label="d.name">
        <h2>{{ d.name }}</h2>
        <ul>
          <li v-for="h in d.list" :key="h.id" :class="{ gone: !h.file }">
            <button type="button" class="file" :disabled="!h.file" @click="reopen(h)">
              <FileThumb v-if="h.file" :handle="h.file.handle" :name="h.name" :size="40" />
              <span v-else class="none"><AppIcon name="warning" :size="18" /></span>
              <span class="grow">
                <strong class="clip">{{ h.name }}</strong>
                <span class="clip">{{
                  h.file
                    ? `${h.what === 'saved' ? 'Saved in' : 'Opened from'} ${h.folder || 'the top folder'} · ${bytes(h.file.bytes)}`
                    : 'Moved, renamed or deleted since'
                }}</span>
              </span>
              <time class="muted num">{{ time(h) }}</time>
            </button>
            <button
              v-if="h.file"
              type="button"
              class="icon-btn"
              title="Show in folder"
              :aria-label="`Show ${h.name} in its folder`"
              @click="call('revealFile', { handle: h.file.handle }).catch(report)"
            >
              <AppIcon name="folder" :size="18" />
            </button>
            <button
              type="button"
              class="icon-btn"
              title="Remove from history"
              :aria-label="`Remove ${h.name} from the history`"
              @click="forget(h)"
            >
              <AppIcon name="close" :size="16" />
            </button>
          </li>
        </ul>
      </section>
    </template>
    <ModalDialog v-if="asking" title="Clear the history?" @close="asking = false">
      <p>{{ plural(history.length, 'entry', 'entries') }} will be removed from this list. Your files aren’t touched.</p>
      <div class="actions">
        <button type="button" class="btn" @click="asking = false">Cancel</button
        ><button type="button" class="btn primary" @click="clear">Clear history</button>
      </div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.past {
  height: 100%;
  padding: 28px clamp(20px, 3.5vw, 48px) 40px;
  display: grid;
  gap: 22px;
  align-content: start;
}
.past > * {
  max-width: 960px;
  width: 100%;
  margin: 0 auto;
}
header {
  display: flex;
  align-items: center;
  gap: 20px;
}
.bar {
  flex-wrap: wrap;
  gap: 12px;
}
.search {
  position: relative;
  flex: 1 1 260px;
}
.search svg {
  position: absolute;
  left: 11px;
  top: 10px;
  color: var(--faint);
}
.search .input {
  min-height: 40px;
  padding-left: 38px;
  border-radius: 12px;
}
section {
  display: grid;
  gap: 8px;
}
h2 {
  font-size: 15px;
  color: var(--muted);
}
ul {
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 14px;
  overflow: hidden;
}
li {
  display: flex;
  align-items: center;
  gap: 2px;
  padding-right: 8px;
}
li + li {
  border-top: 1px solid var(--line);
}
li:hover {
  background: var(--raised);
}
.file {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 10px 14px;
  text-align: left;
}
.file .grow {
  display: grid;
  min-width: 0;
}
.file .grow span {
  color: var(--muted);
  font-size: 13px;
}
.file strong {
  font-weight: 550;
}
.none {
  width: 40px;
  height: 40px;
  display: grid;
  place-items: center;
  color: var(--faint);
}
.gone strong {
  color: var(--muted);
}
.empty {
  display: grid;
  justify-items: center;
  gap: 10px;
  padding: 48px 20px;
  text-align: center;
}
.empty h2 {
  font-size: 18px;
  color: inherit;
}
</style>
