<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import type { HistoryItem } from '@/bindings/HistoryItem';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { combo, label } from '@/lib/shortcuts';
import BrandMark from '@/components/BrandMark.vue';
import FileThumb from '@/components/FileThumb.vue';
import { call } from '@/lib/bridge';
import { bytes, plural } from '@/lib/format';
import { interrupted, refreshTransfers, unfinished } from '@/lib/transfers';
import {
  capabilities,
  chooseAnother,
  currentOffer,
  notify,
  openCommand,
  pickAndOpen,
  imageEdits,
  forgetUnsaved,
  leftovers,
  openSearched,
  openTool,
  openTransfer,
  offeredFiles,
  recover,
  history,
  refreshHistory,
  reopen,
  report,
  settings,
  show,
  track,
} from '@/lib/store';
import { findAnything, type SearchRow } from '@/lib/search';
import { homeTools, suited } from '@/lib/tools';
import { openUpdates } from '@/lib/updates';
const query = ref('');
const searching = computed(() => query.value.trim().length > 0);
const found = computed(() => findAnything(query.value, capabilities.value?.ocrLanguages ?? [], settings.ocrLanguages));
const home = computed(() => homeTools(settings.favourites, settings.homeSet));
const toolsShown = computed(() => [...home.value.chosen, ...home.value.popular]);
const suggestions = computed(() => {
  const f = offeredFiles()[0];
  if (searching.value || f?.info?.type !== 'image' || (!f.info.hasGps && f.bytes <= 1_000_000)) return [];
  const edited = imageEdits.get(currentOffer.value?.id ?? '')?.changed();
  return suited(f)
    .filter((t) => !edited || t.view === 'image')
    .slice(0, 3);
});
const removal = ref<{ kind: 'changes' | 'batch' | 'transfer'; id: string; name: string } | null>(null);
async function discard() {
  const request = removal.value;
  removal.value = null;
  if (!request) return;
  if (request.kind === 'changes') {
    const u = leftovers.value.find((x) => x.id === request.id);
    if (u) await forgetUnsaved(u);
  } else if ((request.kind === 'batch' ? unfinished.value : interrupted.value).some((x) => x.id === request.id)) {
    await forget(request.id, request.kind === 'transfer');
  }
}
function openRow(r: SearchRow) {
  if ('tool' in r) openSearched(query.value, r.tool.id);
  else if ('place' in r) r.place === 'updates' ? openUpdates() : show(r.place);
  else
    openCommand(
      query.value,
      r.option,
      offeredFiles().filter((f) => f.info?.type === r.command.kind),
    );
  query.value = '';
}
/** What a result says, whichever kind of row it is. */
const said = (r: SearchRow) =>
  'tool' in r
    ? { icon: r.tool.icon, name: r.tool.name, summary: r.tool.summary }
    : 'place' in r
      ? { icon: r.place === 'history' ? ('history' as const) : ('settings' as const), name: r.name, summary: r.summary }
      : { icon: 'play' as const, name: r.command.title, summary: `${r.command.steps.join(', then ')}. ${r.command.output}.` };
function openFirst() {
  if (found.value.rows[0]) openRow(found.value.rows[0]);
}
const over = ref(false);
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
      notify('The rest is being worked on', 'See it in Batch, under What’s running.');
    }
    await refreshTransfers();
  } catch (e) {
    report(e);
  }
}
const recent = computed(() => history.value.filter((h) => h.file).slice(0, 6));
async function forgetRecent(h: HistoryItem) {
  await call('forgetHistory', { id: h.id }).catch(report);
  await refreshHistory();
}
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
      <div class="backdrop" aria-hidden="true">
        <span class="sheet one"></span>
        <span class="sheet two"></span>
        <span class="sheet three"></span>
        <svg class="contours" viewBox="0 0 900 280" preserveAspectRatio="none">
          <g fill="none" stroke="currentColor" stroke-width="1">
            <path d="M-40 250C100 180 190 250 310 150S510 90 700 160" opacity=".22" />
            <path d="M-40 282C110 210 210 278 340 180S550 120 780 190" opacity=".15" />
            <path d="M-40 314C120 240 230 306 370 210S590 150 900 220" opacity=".1" />
          </g>
        </svg>
      </div>
      <div class="say">
        <h1>{{ over ? 'Drop to open' : 'What would you like to work on?' }}</h1>
        <p>Drop PDFs, pictures or documents anywhere here. Everything stays on this computer.</p>
        <div class="entry">
          <div class="search" role="search">
            <AppIcon name="search" :size="20" />
            <input
              v-model="query"
              type="search"
              placeholder="Search tools or type what to do"
              aria-label="Search tools or type what to do, for example compress PDF or PDF to Word"
              :aria-controls="searching ? 'home-results' : undefined"
              autocomplete="off"
              @keydown.enter="
                if (!$event.isComposing) {
                  $event.preventDefault();
                  openFirst();
                }
              "
              @keydown.esc.prevent="query = ''"
            />
          </div>
          <button type="button" class="btn open" @click="pickAndOpen">
            Open files… <span class="muted">{{ label(combo('open')) }}</span>
          </button>
        </div>
      </div>
      <div class="art" aria-hidden="true">
        <BrandMark :size="156" class="mark" />
      </div>
    </section>
    <section v-if="currentOffer" class="row wrap">
      <p class="grow clip">Use current file {{ currentOffer.name }}</p>
      <button v-for="tool in suggestions" :key="tool.id" type="button" class="btn quiet" @click="openTool(tool.id)">
        {{ tool.name }}<template v-if="tool.id === 'image-privacy'"> · GPS</template
        ><template v-if="tool.id === 'compress-image'"> · {{ bytes(offeredFiles()[0]!.bytes) }}</template>
      </button>
      <button type="button" class="btn" @click="chooseAnother()">Choose another</button>
    </section>
    <section v-if="leftovers.length" aria-labelledby="kept" class="kept">
      <h2 id="kept">Changes that weren’t saved</h2>
      <p class="muted">QuireHut ended before this work was saved. The original files haven’t changed.</p>
      <ul>
        <li v-for="u in leftovers" :key="u.id" class="row wrap">
          <AppIcon name="page" :size="20" />
          <span class="grow clip"
            >{{ u.name }}
            <span class="muted"
              ><template v-if="u.changes">{{ u.changes === 1 ? 'One change' : `${u.changes} changes` }}, </template>
              {{ new Date(u.when).toLocaleString(settings.language, { dateStyle: 'medium', timeStyle: 'short' }) }}</span
            ></span
          >
          <button
            type="button"
            class="btn"
            :aria-label="`Discard the changes to ${u.name}`"
            @click="removal = { kind: 'changes', id: u.id, name: u.name }"
          >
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
          <button
            type="button"
            class="btn"
            :aria-label="`Forget the batch with ${u.name}`"
            @click="removal = { kind: 'batch', id: u.id, name: u.name }"
          >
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
          <button
            type="button"
            class="btn"
            :aria-label="`Forget the transfer of ${t.from}`"
            @click="removal = { kind: 'transfer', id: t.id, name: t.from }"
          >
            Forget</button
          ><button type="button" class="btn primary" :aria-label="`Go on with the transfer of ${t.from}`" @click="goOn(t.id)">
            Go on
          </button>
        </li>
      </ul>
    </section>
    <section v-if="searching" id="home-results" aria-labelledby="found">
      <header class="row">
        <h2 id="found" class="grow">
          {{ found.closest ? 'Closest tools' : 'Search results'
          }}<span v-if="found.rows.length" class="sr" role="status"> {{ found.rows.length }} results</span>
        </h2>
        <button type="button" class="link" @click="show('tools')">All tools</button
        ><button type="button" class="link" @click="query = ''">Clear</button>
      </header>
      <ul v-if="found.rows.length" class="favs">
        <li v-for="r in found.rows" :key="r.key">
          <button type="button" class="card" @click="openRow(r)">
            <span class="ic"><AppIcon :name="said(r).icon" :size="22" /></span
            ><span class="grow"
              ><strong>{{ said(r).name }}</strong
              ><span>{{ said(r).summary }}</span></span
            >
          </button>
        </li>
      </ul>
      <p v-if="found.missed" class="muted" role="status">
        “{{ found.missed }}” isn’t something this box understands. Name the pages, size, format or language, for example “compress
        below 2 MB”.
      </p>
      <p v-else-if="!found.rows.length" class="muted" role="status">
        No tool matches “{{ query.trim() }}”. Try a simpler word, such as “shrink”, “join” or “scan”.
      </p>
    </section>
    <template v-else>
      <section aria-labelledby="fav">
        <header class="row">
          <h2 id="fav" class="grow">Tools</h2>
          <button type="button" class="link" @click="show('tools')">All tools</button>
        </header>
        <ul class="favs">
          <li v-for="t in toolsShown" :key="t.id">
            <button type="button" class="card" @click="openTool(t.id)">
              <span class="ic"><AppIcon :name="t.icon" :size="22" /></span
              ><span class="grow"
                ><strong>{{ t.name }}</strong
                ><span>{{ t.summary }}</span></span
              >
            </button>
          </li>
        </ul>
      </section>
      <section v-if="settings.keepRecents" aria-labelledby="rec">
        <header class="row">
          <h2 id="rec" class="grow">Recent files</h2>
          <button v-if="history.length" type="button" class="link" @click="show('history')">Full history</button>
        </header>
        <ul v-if="recent.length" class="recent">
          <li v-for="h in recent" :key="h.id">
            <button type="button" class="recent-open" @click="reopen(h)">
              <FileThumb :handle="h.file!.handle" :name="h.name" :size="40" /><span class="grow clip">{{ h.name }}</span
              ><span class="muted num">{{ bytes(h.file!.bytes) }}</span>
            </button>
            <button
              type="button"
              class="icon-btn recent-remove"
              title="Remove from recent files"
              :aria-label="`Remove ${h.name} from recent files`"
              @click="forgetRecent(h)"
            >
              <AppIcon name="close" :size="15" />
            </button>
          </li>
        </ul>
        <p v-else class="muted">Files you open and save will appear here.</p>
      </section>
    </template>
    <ModalDialog
      v-if="removal"
      :title="removal.kind === 'changes' ? 'Discard unsaved changes?' : 'Forget this unfinished ' + removal.kind + '?'"
      @close="removal = null"
    >
      <p class="clip">{{ removal.name }}</p>
      <p>
        {{
          removal.kind === 'changes'
            ? 'These changes cannot be recovered. The original stays unchanged.'
            : 'You will no longer be able to resume this work. Completed files stay where they are.'
        }}
      </p>
      <div class="actions">
        <button type="button" class="btn danger" @click="discard">
          {{ removal.kind === 'changes' ? 'Discard changes' : 'Forget' }}</button><button
          type="button"
          class="btn primary"
          autofocus
          @click="removal = null"
        >
          Keep
        </button>
      </div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.home {
  height: 100%;
  display: grid;
  grid-auto-rows: max-content;
  gap: clamp(22px, 2.4vw, 30px);
  align-content: start;
  padding: 28px clamp(16px, 3vw, 40px) 40px;
}
.home > section {
  max-width: 1320px;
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
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  column-gap: clamp(20px, 4vw, 56px);
  min-height: 0;
  padding: clamp(24px, 3vw, 38px) clamp(22px, 3.5vw, 44px);
  border-radius: 18px;
  overflow: hidden;
  background:
    radial-gradient(circle at 82% 24%, rgb(78 217 138 / 0.16), transparent 32%),
    linear-gradient(135deg, #0d5c36 0%, #0e4b35 55%, #0a3d2c 100%);
  color: #f2fbf6;
  transition: box-shadow var(--slow);
  isolation: isolate;
}
.hero.over {
  box-shadow: 0 0 0 3px var(--focus);
}
.backdrop {
  position: absolute;
  inset: 0;
  z-index: 0;
  overflow: hidden;
  pointer-events: none;
}
.backdrop::before {
  content: '';
  position: absolute;
  inset: 0;
  background:
    radial-gradient(62% 145% at -4% 112%, rgb(78 217 138 / 0.24), transparent 62%),
    radial-gradient(42% 95% at 20% -35%, rgb(240 154 0 / 0.1), transparent 68%),
    repeating-linear-gradient(118deg, rgb(255 255 255 / 0.025) 0 1px, transparent 1px 30px);
}
.sheet {
  position: absolute;
  border-radius: 20px;
  border: 1px solid rgb(255 255 255 / 0.1);
  background: linear-gradient(145deg, rgb(255 255 255 / 0.075), rgb(255 255 255 / 0.008));
  box-shadow: 0 18px 38px rgb(0 0 0 / 0.1);
}
.sheet.one {
  width: 170px;
  height: 214px;
  left: -68px;
  bottom: -142px;
  rotate: -17deg;
}
.sheet.two {
  width: 142px;
  height: 186px;
  left: 42px;
  bottom: -148px;
  rotate: 8deg;
  border-color: rgb(255 255 255 / 0.13);
}
.sheet.three {
  width: 104px;
  height: 138px;
  left: 136px;
  bottom: -118px;
  rotate: 22deg;
  border-color: rgb(240 154 0 / 0.22);
  background: linear-gradient(145deg, rgb(240 154 0 / 0.09), rgb(255 255 255 / 0.01));
}
.contours {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  color: #b9f3d8;
  opacity: 0.55;
  mask-image: linear-gradient(90deg, #000 0%, rgb(0 0 0 / 0.55) 48%, transparent 76%);
}
.say {
  position: relative;
  z-index: 1;
  display: grid;
  gap: 10px;
  max-width: 760px;
}
.hero h1 {
  font-size: 32px;
}
.hero p {
  color: #c3dfd2;
  font-size: 15px;
  max-width: 42ch;
}
.entry {
  display: flex;
  flex-wrap: wrap;
  gap: 12px;
  align-items: center;
  margin-top: 4px;
}
.open {
  min-height: 46px;
  color: var(--ink);
}
.search {
  flex: 1 1 270px;
  min-width: 0;
  position: relative;
  display: flex;
  align-items: center;
  width: min(560px, 100%);
}
.search > svg {
  position: absolute;
  left: 14px;
  color: #2e6a55;
  pointer-events: none;
}
.search input {
  width: 100%;
  min-height: 46px;
  padding: 0 14px 0 44px;
  border-radius: 12px;
  border: 1px solid transparent;
  background: #f4fbf7;
  color: #102a20;
  font-size: 15px;
  box-shadow: 0 2px 10px rgb(0 0 0 / 0.16);
}
.search input::placeholder {
  color: #51675d;
}
.search input:focus {
  border-color: #fff;
  box-shadow: 0 0 0 3px rgb(255 255 255 / 0.35);
}
.wrap {
  flex-wrap: wrap;
  margin-top: 12px;
}
.art {
  position: relative;
  z-index: 1;
  display: grid;
  place-items: center;
  width: clamp(128px, 14vw, 172px);
  aspect-ratio: 1;
  flex: none;
}
.art::before,
.art::after {
  content: '';
  position: absolute;
  z-index: -1;
}
.art::before {
  inset: -10%;
  border-radius: 30%;
  border: 1px solid rgb(242 251 246 / 0.14);
  background: rgb(78 217 138 / 0.12);
  rotate: 9deg;
}
.art::after {
  width: 38%;
  aspect-ratio: 1;
  right: -8%;
  top: -6%;
  border-radius: 50%;
  background: rgb(240 154 0 / 0.32);
}
.mark {
  width: 100%;
  height: auto;
  border-radius: 22%;
  filter: drop-shadow(0 14px 28px rgb(0 0 0 / 0.24));
}
header.row {
  margin-bottom: 12px;
  gap: 18px;
}
.favs {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(100%, 220px), 1fr));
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
  grid-template-columns: repeat(auto-fill, minmax(min(100%, 330px), 1fr));
  gap: 8px;
}
.recent li {
  display: flex;
  align-items: center;
  gap: 2px;
  min-width: 0;
  padding-right: 4px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--panel);
  transition:
    border-color var(--fast),
    box-shadow var(--fast);
}
.recent li:hover {
  border-color: color-mix(in srgb, var(--action) 30%, var(--line));
  box-shadow: var(--shadow-1);
}
.recent-open {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 7px 8px;
  border-radius: 10px;
  text-align: left;
}
.recent-open:hover {
  background: var(--canvas);
}
.recent-remove {
  width: 30px;
  height: 30px;
}
@media (max-width: 1100px) {
  .home {
    gap: 24px;
  }
  .hero {
    column-gap: 24px;
    padding: 24px 26px;
  }
  .hero h1 {
    font-size: 27px;
  }
  .art {
    width: 116px;
  }
}
@media (max-width: 1000px) {
  .home {
    padding: 22px 18px 32px;
  }
}
@media (max-width: 860px) {
  .hero {
    grid-template-columns: 1fr;
    min-height: 0;
  }
  .art {
    display: none;
  }
}
</style>
