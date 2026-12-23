<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import FileThumb from '@/components/FileThumb.vue';
import FernArt from '@/components/FernArt.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { call } from '@/lib/bridge';
import { bytes, plural } from '@/lib/format';
import { interrupted, refreshTransfers, unfinished } from '@/lib/transfers';
import type { IconName } from '@/lib/icons';
import {
  notify,
  openFiles,
  forgetUnsaved,
  leftovers,
  openTool,
  openTransfer,
  pickAndOpen,
  recover,
  history,
  refreshHistory,
  reopen,
  report,
  saveSettings,
  settings,
  show,
  track,
} from '@/lib/store';
import { hint } from '@/lib/shortcuts';
import { toolById, tools, type Tool } from '@/lib/tools';
const favourites = computed(() => settings.favourites.map(toolById).filter((t): t is Tool => !!t));
const editing = ref(false),
  picked = ref<string[]>([]),
  over = ref(false);
async function paste() {
  try {
    const f = await call('pasteImage');
    if (f.length) await openFiles(f);
    else notify('There’s no picture to paste', 'Copy a picture first, then choose Paste.');
  } catch (e) {
    report(e);
  }
}
const starts: { label: string; icon: IconName; run: () => void }[] = [
  { label: 'New PDF', icon: 'plus-page', run: () => openTool('new-pdf') },
  { label: 'Import scans', icon: 'scan', run: () => openTool('images-to-pdf') },
  { label: 'Paste picture', icon: 'paste', run: () => void paste() },
];
async function forget(id: string, transfer: boolean) {
  await call(transfer ? 'forgetInterrupted' : 'forgetUnfinished', { id }).catch(report);
  await refreshTransfers().catch(report);
}
async function goOn(id: string) {
  try {
    openTransfer(await call('resumeTransfer', { id }));
    await refreshTransfers();
  } catch (e) {
    report(e);
  }
}
async function finish(id: string) {
  try {
    const job = await call('resume', { id });
    if (job) {
      await track(job);
      notify('The rest is being worked on', 'See it under Jobs.');
    }
    await refreshTransfers();
  } catch (e) {
    report(e);
  }
}
function edit() {
  picked.value = [...settings.favourites];
  editing.value = true;
}
function flip(id: string) {
  picked.value = picked.value.includes(id) ? picked.value.filter((x) => x !== id) : [...picked.value, id];
}
async function done() {
  editing.value = false;
  await saveSettings({ favourites: picked.value });
}
const recent = computed(() => history.value.filter((h) => h.file).slice(0, 6));
onMounted(refreshHistory);
</script>
<template>
  <div class="home scroll">
    <section
      class="hero"
      :class="{ over }"
      @dragenter="over = true"
      @dragover.prevent="over = true"
      @dragleave.self="over = false"
      @drop.prevent="over = false"
    >
      <div class="say">
        <h1>{{ over ? 'Drop to open' : 'What would you like to work on?' }}</h1>
        <p>Drop PDFs, pictures or documents anywhere here. Everything stays on this computer.</p>
        <div class="row wrap">
          <button type="button" class="btn primary big" :title="hint('open')" @click="pickAndOpen">
            <AppIcon name="open" />Open files</button
          ><button v-for="s in starts" :key="s.label" type="button" class="btn big" @click="s.run">
            <AppIcon :name="s.icon" />{{ s.label }}
          </button>
        </div>
      </div>
      <FernArt class="art" />
    </section>
    <section v-if="leftovers.length" aria-labelledby="kept" class="kept">
      <h2 id="kept">Changes that weren’t saved</h2>
      <p class="muted">QuireHut ended before these documents were saved. The original files haven’t changed.</p>
      <ul>
        <li v-for="u in leftovers" :key="u.id" class="row wrap">
          <AppIcon name="page" :size="20" />
          <span class="grow clip"
            >{{ u.name }}
            <span class="muted"
              >{{ u.changes === 1 ? 'One change' : `${u.changes} changes` }},
              {{ new Date(u.when).toLocaleString(settings.language, { dateStyle: 'medium', timeStyle: 'short' }) }}</span
            ></span
          >
          <button type="button" class="btn" :aria-label="`Discard the changes to ${u.name}`" @click="forgetUnsaved(u)">
            Discard</button
          ><button type="button" class="btn primary" :aria-label="`Open ${u.name} with its changes`" @click="recover(u)">
            Open with changes
          </button>
        </li>
      </ul>
    </section>
    <section v-if="unfinished.length || interrupted.length" aria-labelledby="stopped" class="kept">
      <h2 id="stopped">Work that was interrupted</h2>
      <p class="muted">
        QuireHut ended before this was finished. Results that were saved are kept, and your originals are unchanged unless you
        chose to move them.
      </p>
      <ul>
        <li v-for="u in unfinished" :key="u.id" class="row wrap">
          <AppIcon name="batch" :size="20" />
          <span class="grow clip"
            >{{ u.files === 1 ? u.name : `${u.name} and ${plural(u.files - 1, 'more file')}` }}
            <span class="muted"
              >{{ u.done.toLocaleString() }} of {{ u.files.toLocaleString() }} done, into {{ u.folder }}</span
            ></span
          >
          <button type="button" class="btn" :aria-label="`Forget the batch with ${u.name}`" @click="forget(u.id, false)">
            Forget</button
          ><button type="button" class="btn primary" :aria-label="`Finish the batch with ${u.name}`" @click="finish(u.id)">
            Finish the rest
          </button>
        </li>
        <li v-for="t in interrupted" :key="t.id" class="row wrap">
          <AppIcon name="copy" :size="20" />
          <span class="grow clip"
            >{{ t.from }} to {{ t.to }}
            <span class="muted">{{ t.done.toLocaleString() }} of {{ t.files.toLocaleString() }} copied</span></span
          >
          <button type="button" class="btn" :aria-label="`Forget the transfer of ${t.from}`" @click="forget(t.id, true)">
            Forget</button
          ><button type="button" class="btn primary" :aria-label="`Go on with the transfer of ${t.from}`" @click="goOn(t.id)">
            Go on
          </button>
        </li>
      </ul>
    </section>
    <section aria-labelledby="fav">
      <header class="row">
        <h2 id="fav" class="grow">Favourites</h2>
        <button type="button" class="link" @click="edit">Change</button
        ><button type="button" class="link" @click="show('tools')">All tools</button>
      </header>
      <ul class="favs">
        <li v-for="t in favourites" :key="t.id">
          <button type="button" class="card" @click="openTool(t.id)">
            <span class="ic"><AppIcon :name="t.icon" :size="22" /></span
            ><span class="grow"
              ><strong>{{ t.name }}</strong
              ><span>{{ t.summary }}</span></span
            >
          </button>
        </li>
      </ul>
      <p v-if="!favourites.length" class="muted">No favourites yet. Choose Change to pick some.</p>
    </section>
    <section v-if="settings.keepRecents" aria-labelledby="rec">
      <header class="row">
        <h2 id="rec" class="grow">Recent files</h2>
        <button v-if="history.length" type="button" class="link" @click="show('history')">Full history</button>
      </header>
      <ul v-if="recent.length" class="recent">
        <li v-for="h in recent" :key="h.id">
          <button type="button" @click="reopen(h)">
            <FileThumb :handle="h.file!.handle" :name="h.name" :size="40" /><span class="grow clip">{{ h.name }}</span
            ><span class="muted num">{{ bytes(h.file!.bytes) }}</span>
          </button>
        </li>
      </ul>
      <p v-else class="muted">Files you open and save will appear here.</p>
    </section>
    <ModalDialog v-if="editing" title="Choose favourites" @close="editing = false">
      <p class="muted">Pick the tools you want on Home. {{ picked.length }} chosen.</p>
      <div class="pick scroll">
        <button v-for="t in tools" :key="t.id" type="button" :aria-pressed="picked.includes(t.id)" @click="flip(t.id)">
          <AppIcon :name="t.icon" :size="18" /><span class="grow">{{ t.name }}</span
          ><AppIcon v-if="picked.includes(t.id)" name="check" :size="18" />
        </button>
      </div>
      <div class="actions">
        <button type="button" class="btn" @click="editing = false">Cancel</button
        ><button type="button" class="btn primary" @click="done">Save</button>
      </div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.home {
  height: 100%;
  display: grid;
  grid-auto-rows: max-content;
  gap: 30px;
  align-content: start;
  padding: 28px clamp(20px, 3.5vw, 48px) 40px;
}
.home > section {
  max-width: 1120px;
  width: 100%;
  margin: 0 auto;
}
.kept {
  display: grid;
  gap: 8px;
  padding: 18px 20px;
  border: 1px solid var(--line);
  border-radius: 14px;
  background: var(--raised);
}
.kept ul {
  display: grid;
  gap: 8px;
}
.hero {
  position: relative;
  display: grid;
  align-items: center;
  min-height: 268px;
  padding: 34px 38px;
  border-radius: 18px;
  overflow: hidden;
  background: #0f4a36;
  color: #f2fbf6;
  transition: box-shadow var(--slow);
  isolation: isolate;
}
.hero.over {
  box-shadow: 0 0 0 3px var(--focus);
}
.say {
  display: grid;
  gap: 10px;
  max-width: 640px;
}
.hero h1 {
  font-size: 32px;
}
.hero p {
  color: #c3dfd2;
  font-size: 15px;
  max-width: 42ch;
}
.wrap {
  flex-wrap: wrap;
  margin-top: 12px;
}
.hero .btn {
  border-color: transparent;
  background: rgb(255 255 255 / 0.12);
  color: #f2fbf6;
  box-shadow: none;
}
.hero .btn:hover {
  background: rgb(255 255 255 / 0.2);
}
.hero .btn.primary {
  background: #f2fbf6;
  color: #0c3b2b;
}
.hero .btn.primary:hover {
  background: #fff;
}
.hero :focus-visible {
  outline-color: #fff;
}
.art {
  position: absolute;
  right: -64px;
  bottom: 0;
  height: 100%;
  z-index: -1;
}
header.row {
  margin-bottom: 12px;
  gap: 18px;
}
.favs {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(250px, 1fr));
  gap: 10px;
}
.card {
  display: flex;
  gap: 14px;
  align-items: center;
  width: 100%;
  height: 100%;
  padding: 14px;
  text-align: left;
  border-radius: var(--r-l);
  background: var(--panel);
  border: 1px solid var(--line);
  transition:
    border-color var(--fast),
    box-shadow var(--slow),
    translate var(--slow) var(--ease);
}
.card:hover {
  border-color: color-mix(in srgb, var(--action) 45%, var(--line));
  box-shadow: var(--shadow-2);
  translate: 0 -1px;
}
.card .grow {
  display: grid;
  gap: 1px;
}
.card span span {
  color: var(--muted);
  font-size: 13px;
  line-height: 1.35;
}
.ic {
  display: grid;
  place-items: center;
  width: 44px;
  height: 44px;
  flex: none;
  border-radius: 12px;
  background: var(--tint);
  color: var(--action);
}
.recent {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(330px, 1fr));
  gap: 2px 14px;
}
.recent button {
  display: flex;
  align-items: center;
  gap: 12px;
  width: 100%;
  padding: 7px 8px;
  border-radius: var(--r);
  text-align: left;
}
.recent button:hover {
  background: var(--panel);
}
.pick {
  display: grid;
  gap: 2px;
  max-height: 330px;
  margin: 0 -8px;
}
.pick button {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 36px;
  padding: 0 10px;
  border-radius: var(--r);
  text-align: left;
}
.pick button:hover {
  background: var(--sunken);
}
.pick [aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
  font-weight: 550;
}
@media (max-width: 1100px) {
  .home {
    gap: 24px;
  }
  .hero {
    min-height: 220px;
    padding: 26px 28px;
  }
  .hero h1 {
    font-size: 27px;
  }
  /* Keeps the drawing clear of the buttons. */
  .art {
    right: -90px;
  }
}
@media (max-width: 860px) {
  .hero {
    min-height: 0;
  }
  .art {
    display: none;
  }
}
</style>
