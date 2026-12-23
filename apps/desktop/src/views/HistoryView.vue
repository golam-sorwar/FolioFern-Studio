<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import type { HistoryItem } from '@/bindings/HistoryItem';
import AppIcon from '@/components/AppIcon.vue';
import BrandMark from '@/components/BrandMark.vue';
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
    <header class="page-head">
      <div class="head-title">
        <span class="head-ic"><AppIcon name="history" :size="22" /></span>
        <div>
          <div class="title-row">
            <h1>History</h1>
            <span v-if="history.length" class="badge num">{{ plural(history.length, 'file') }}</span>
          </div>
          <p class="muted">Files you opened and saved. The list stays on this computer.</p>
        </div>
      </div>
      <button v-if="history.length" type="button" class="btn" @click="asking = true">
        <AppIcon name="trash" :size="17" />Clear history
      </button>
    </header>
    <div v-if="!settings.keepRecents" class="empty">
      <div class="empty-art"><BrandMark :size="60" class="mark" /></div>
      <h2>History is turned off</h2>
      <p class="muted">Turn it on to find files again after you close them. You can clear it at any time.</p>
      <button type="button" class="btn primary" @click="saveSettings({ keepRecents: true }).then(refreshHistory)">
        Turn on history
      </button>
    </div>
    <div v-else-if="!history.length" class="empty">
      <div class="empty-art"><BrandMark :size="60" class="mark" /></div>
      <h2>Nothing here yet</h2>
      <p class="muted">Files you open and save from now on appear here.</p>
      <button type="button" class="btn primary" @click="pickAndOpen()">Open files</button>
    </div>
    <template v-else>
      <div class="toolbar">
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
      <p v-if="!shown.length" class="muted no-match" role="status">No file matches. Try a shorter word.</p>
      <section v-for="d in days" :key="d.name" class="day" :aria-label="d.name">
        <header class="day-head">
          <h2>{{ d.name }}</h2>
          <span class="badge num">{{ d.list.length }}</span>
        </header>
        <ul class="entries">
          <li v-for="h in d.list" :key="h.id" :class="{ gone: !h.file }">
            <button type="button" class="file" :disabled="!h.file" @click="reopen(h)">
              <FileThumb v-if="h.file" :handle="h.file.handle" :name="h.name" :size="40" />
              <span v-else class="none"><AppIcon name="warning" :size="18" /></span>
              <span class="grow">
                <strong class="clip">{{ h.name }}</strong>
                <span class="clip meta">{{
                  h.file
                    ? `${h.what === 'saved' ? 'Saved in' : 'Opened from'} ${h.folder || 'the top folder'} · ${bytes(h.file.bytes)}`
                    : 'Moved, renamed or deleted since'
                }}</span>
              </span>
              <time class="muted num">{{ time(h) }}</time>
            </button>
            <div class="row-actions">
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
            </div>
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
  padding: 28px clamp(16px, 3vw, 40px) 40px;
  display: grid;
  gap: clamp(20px, 2.2vw, 26px);
  align-content: start;
}
.past > * {
  max-width: 1200px;
  width: 100%;
  margin: 0 auto;
}
.page-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 20px;
  flex-wrap: wrap;
}
.head-title {
  display: flex;
  align-items: center;
  gap: 14px;
  min-width: 0;
}
.head-ic {
  display: grid;
  place-items: center;
  width: 46px;
  height: 46px;
  flex: none;
  border-radius: 14px;
  background: var(--tint);
  color: var(--action);
}
.title-row {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}
.head-title h1 {
  font-size: 28px;
}
.head-title p {
  margin-top: 2px;
  font-size: 13px;
}
.toolbar {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
  padding: 10px;
  border: 1px solid var(--line);
  border-radius: 16px;
  background: var(--panel);
  box-shadow: var(--shadow-1);
}
.search {
  position: relative;
  flex: 1 1 280px;
}
.search svg {
  position: absolute;
  left: 12px;
  top: 11px;
  color: var(--faint);
}
.search .input {
  min-height: 40px;
  padding-left: 38px;
  border-radius: 11px;
}
.toolbar :deep(.seg) {
  flex: none;
}
.no-match {
  padding: 8px 4px;
}
.day {
  display: grid;
  gap: 8px;
}
.day-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 2px;
}
.day-head h2 {
  font-size: 14px;
  color: var(--muted);
}
.day-head .badge {
  font-size: 11px;
}
.entries {
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 16px;
  overflow: hidden;
  box-shadow: var(--shadow-1);
}
.entries li {
  display: flex;
  align-items: center;
  gap: 4px;
  padding-right: 10px;
  transition: background var(--fast);
}
.entries li + li {
  border-top: 1px solid var(--line);
}
.entries li:hover {
  background: color-mix(in srgb, var(--canvas) 45%, var(--panel));
}
.file {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 11px 14px;
  text-align: left;
  border-radius: 10px;
}
.file:disabled {
  opacity: 0.72;
}
.file .grow {
  display: grid;
  min-width: 0;
  gap: 1px;
}
.file .meta {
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
  flex: none;
  border-radius: 10px;
  background: var(--warn-tint);
  color: var(--warn);
}
.gone strong {
  color: var(--muted);
}
.row-actions {
  display: flex;
  align-items: center;
  gap: 2px;
  flex: none;
}
.empty {
  display: grid;
  justify-items: center;
  gap: 10px;
  padding: clamp(36px, 6vw, 64px) 20px;
  text-align: center;
  border: 1px solid var(--line);
  border-radius: 18px;
  background: radial-gradient(circle at 50% 0%, var(--tint), transparent 58%), var(--panel);
  box-shadow: var(--shadow-1);
}
.empty-art {
  display: grid;
  place-items: center;
  width: 104px;
  height: 104px;
  margin-bottom: 4px;
  border-radius: 28px;
  border: 1px solid color-mix(in srgb, var(--action) 18%, var(--line));
  background: var(--tint);
}
.mark {
  width: 60px;
  height: auto;
  border-radius: 22%;
  filter: drop-shadow(0 10px 20px rgb(0 0 0 / 0.16));
}
.empty p {
  max-width: 42ch;
}
.empty h2 {
  font-size: 18px;
  color: inherit;
}
@media (max-width: 1000px) {
  .past {
    padding: 22px 18px 32px;
  }
}
@media (max-width: 640px) {
  .file {
    gap: 10px;
    padding: 10px;
  }
  .row-actions .icon-btn {
    width: 30px;
    height: 30px;
  }
}
</style>
