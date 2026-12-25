<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue';
import type { ScratchPlace } from '@/bindings/ScratchPlace';
import type { Settings } from '@/bindings/Settings';
import UpdatesPanel from '@/components/UpdatesPanel.vue';
import { updates } from '@/lib/updates';
import AddedFonts from '@/components/AddedFonts.vue';
import AppIcon from '@/components/AppIcon.vue';
import BrandMark from '@/components/BrandMark.vue';
import ComponentManager from '@/components/ComponentManager.vue';
import LanguageField from '@/components/LanguageField.vue';
import LanguageManager from '@/components/LanguageManager.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import { call } from '@/lib/bridge';
import { settingsAt } from '@/lib/components';
import { bytes } from '@/lib/format';
import type { IconName } from '@/lib/icons';
import { languages, refreshLanguages } from '@/lib/languages';
import { combo, commands, label, pressed, type CommandName } from '@/lib/shortcuts';
import { capabilities, notify, refreshHistory, report, saveSettings, settings } from '@/lib/store';
import { forgetAll } from '@/lib/tiles';
const sections = ['General', 'Privacy', 'Shortcuts', 'Text recognition', 'Extras', 'Updates', 'About'] as const,
  section = ref<(typeof sections)[number]>('General'),
  languagesOpen = ref(false),
  cache = ref(0),
  author = ref(settings.author);
const info: Record<(typeof sections)[number], { icon: IconName; summary: string }> = {
  General: { icon: 'sliders', summary: 'Appearance, measurements and the defaults for your files.' },
  Privacy: { icon: 'shield', summary: 'Your files are processed on this computer and stay here.' },
  Shortcuts: { icon: 'cursor', summary: 'Change the keys you use most so they fit the way you work.' },
  'Text recognition': { icon: 'scan-text', summary: 'Choose the languages QuireHut reads in scans and pictures.' },
  Extras: { icon: 'layers', summary: 'Optional translation and picture models, and fonts you have added.' },
  Updates: { icon: 'updates', summary: 'Check for new versions and choose when to download them.' },
  About: { icon: 'info', summary: 'Version, licence and what this app stands for.' },
};
watch(
  settingsAt,
  (v) => {
    section.value = sections.find((s) => s === v) ?? section.value;
    settingsAt.value = '';
  },
  { immediate: true },
);
const set = <K extends keyof Settings>(k: K) =>
  computed({
    get: () => settings[k],
    set: (v: Settings[K]) => {
      void saveSettings({ [k]: v } as Partial<Settings>);
    },
  });
const theme = set('theme'),
  motion = set('motion'),
  units = set('units'),
  resource = set('resource'),
  conflict = set('conflict'),
  unsavedKept = set('keepUnsaved'),
  ocrLanguages = set('ocrLanguages'),
  recents = computed({
    get: () => settings.keepRecents,
    set: (v: boolean) => {
      void saveSettings({ keepRecents: v }).then(refreshHistory);
    },
  });
const speeds: Record<Settings['resource'], string> = {
  auto: 'Follows this computer. Slower on battery, or when memory is low.',
  eco: 'One thing at a time. Quieter, and uses less power.',
  balanced: 'A steady pace for everyday work.',
  fast: 'As fast as this computer can go.',
};
const scratch = ref<ScratchPlace | null>(null);
async function choose(usual: boolean) {
  try {
    scratch.value = await call('chooseScratch', { usual });
    await measure();
  } catch (e) {
    report(e);
  }
}
const measure = () =>
  call('cacheBytes').then((n) => {
    cache.value = n;
  }, report);
async function clear() {
  try {
    const was = cache.value,
      n = was - (await call('clearCache'));
    forgetAll();
    notify('Temporary files cleared', `${bytes(Math.max(0, n))} freed. Results you hadn’t saved were removed.`);
    await measure();
  } catch (e) {
    report(e);
  }
}
async function release() {
  try {
    await call('releaseMemory');
    forgetAll();
    notify('Memory freed', 'Files you are not looking at load again when you go back to them.');
  } catch (e) {
    report(e);
  }
}
onMounted(() => {
  void measure();
  call('scratch').then((s) => {
    scratch.value = s;
  }, report);
  void refreshLanguages().catch(report);
  author.value = settings.author;
});
const taking = ref<CommandName | null>(null);
function take(e: KeyboardEvent, c: CommandName) {
  if (taking.value !== c || ['Control', 'Shift', 'Alt', 'Meta', 'Tab'].includes(e.key)) return;
  e.preventDefault();
  e.stopPropagation();
  if (e.key === 'Escape') {
    taking.value = null;
    return;
  }
  const p = pressed(e),
    clash = (Object.keys(commands) as CommandName[]).find((x) => x !== c && combo(x) === p);
  if (!/^(Mod|Alt)\+/.test(p) && !/^(F\d+|Delete)$/.test(p)) {
    notify('Add Ctrl or Command', 'Single letters would get in the way of typing.', 'error');
    return;
  }
  if (clash) {
    notify('Already in use', `${label(p)} belongs to ${commands[clash][0]}.`, 'error');
    return;
  }
  const next = { ...settings.shortcuts };
  if (p === commands[c][1]) delete next[c];
  else next[c] = p;
  taking.value = null;
  void saveSettings({ shortcuts: next });
}
const parts = computed(() => {
  const c = capabilities.value;
  return c
    ? [
        { name: 'Opening and editing PDFs', ok: c.pdf, text: c.pdf ? 'Ready.' : 'Install the app again.' },
        {
          name: 'Apple photos (HEIC)',
          ok: c.heic,
          text: c.heic
            ? 'Ready.'
            : 'This computer can’t open these photos. Save them as JPG, or install photo support, then open the app again.',
        },
        {
          name: 'Word, Excel and PowerPoint',
          ok: true,
          text: 'Ready.',
        },
        {
          name: 'Reading text in scans',
          ok: c.ocrLanguages.length > 0 && !!languages.value?.engine,
          text: !languages.value?.engine
            ? 'Install the app again.'
            : c.ocrLanguages.length
              ? 'Ready.'
              : 'Add a language under Text recognition.',
        },
        {
          name: 'Removing a picture background',
          ok: c.background,
          text: c.background ? 'Ready.' : 'Not included in this copy of the app.',
        },
        {
          name: 'Checking a PDF for long-term keeping',
          ok: c.pdf,
          text: c.pdf ? 'Ready.' : 'Install the app again.',
        },
      ]
    : [];
});
</script>
<template>
  <div class="settings scroll">
    <div class="wrap">
      <header class="page-head">
        <div class="head-title">
          <BrandMark :size="44" class="brand" />
          <div>
            <h1>Settings</h1>
            <p class="muted">Make QuireHut fit the way you work. Changes save automatically on this computer.</p>
          </div>
        </div>
        <span class="saved"><AppIcon name="check" :size="15" />Saved automatically</span>
      </header>
      <div class="cols">
        <aside class="nav-panel">
          <div class="tabs" role="tablist" aria-orientation="vertical" aria-label="Sections">
            <button v-for="s in sections" :key="s" type="button" role="tab" :aria-selected="section === s" @click="section = s">
              <AppIcon :name="info[s].icon" :size="18" /><span>{{ s }}</span
              ><small v-if="s === 'Updates' && updates.offer" class="badge">New</small>
            </button>
          </div>
          <div class="nav-foot">
            <AppIcon name="shield" :size="18" />
            <p>Works offline. Your files never leave this computer.</p>
          </div>
        </aside>
        <section class="body" role="tabpanel" :aria-label="section">
          <header class="section-head">
            <span class="section-ic"><AppIcon :name="info[section].icon" :size="21" /></span>
            <div>
              <h2>{{ section }}</h2>
              <p>{{ info[section].summary }}</p>
            </div>
          </header>
          <div class="content">
            <template v-if="section === 'General'">
              <div class="group">
                <div class="group-name">Look and feel</div>
                <div class="rows">
                  <div class="item">
                    <div>
                      <h3>Appearance</h3>
                      <p>The same as your computer, or a look you pick.</p>
                    </div>
                    <SegmentedControl
                      v-model="theme"
                      label="Appearance"
                      :options="[
                        { value: 'system', label: 'System' },
                        { value: 'light', label: 'Light' },
                        { value: 'dark', label: 'Dark' },
                        { value: 'contrast', label: 'High contrast' },
                      ]"
                    />
                  </div>
                  <div class="item">
                    <div>
                      <h3>Movement</h3>
                      <p>How much the screen moves. Less is calmer.</p>
                    </div>
                    <SegmentedControl
                      v-model="motion"
                      label="Movement"
                      :options="[
                        { value: 'system', label: 'System' },
                        { value: 'reduced', label: 'Less' },
                        { value: 'full', label: 'More' },
                      ]"
                    />
                  </div>
                  <div class="item">
                    <div>
                      <h3>Measurements</h3>
                      <p>Margins, crops and page size.</p>
                    </div>
                    <SegmentedControl
                      v-model="units"
                      label="Measurements"
                      :options="[
                        { value: 'mm', label: 'mm' },
                        { value: 'cm', label: 'cm' },
                        { value: 'in', label: 'inches' },
                      ]"
                    />
                  </div>
                </div>
              </div>
              <div class="group">
                <div class="group-name">Files and workflow</div>
                <div class="rows">
                  <div class="item">
                    <div>
                      <h3>Speed</h3>
                      <p>{{ speeds[resource] }}</p>
                    </div>
                    <SegmentedControl
                      v-model="resource"
                      label="Speed"
                      :options="[
                        { value: 'auto', label: 'Automatic' },
                        { value: 'eco', label: 'Quiet' },
                        { value: 'balanced', label: 'Balanced' },
                        { value: 'fast', label: 'Fast' },
                      ]"
                    />
                  </div>
                  <div class="item">
                    <div>
                      <h3>When a name is already used</h3>
                      <p>The starting choice when a new file would use a name that is already there.</p>
                    </div>
                    <select v-model="conflict" class="select pick" aria-label="When a name is already used">
                      <option value="number">Keep both</option>
                      <option value="skip">Skip the file</option>
                      <option value="ask">Ask me</option>
                    </select>
                  </div>
                  <div class="item">
                    <div>
                      <h3>Your name on comments</h3>
                      <p>Written on comments you add. It is not taken from your computer’s account.</p>
                    </div>
                    <input
                      v-model="author"
                      class="input pick"
                      maxlength="60"
                      aria-label="Your name on comments"
                      @change="saveSettings({ author: author.trim() || 'Reviewer' })"
                    />
                  </div>
                </div>
              </div>
            </template>
            <template v-else-if="section === 'Privacy'">
              <div class="callout">
                <span class="callout-ic"><AppIcon name="shield" :size="20" /></span>
                <p>Your files stay on this computer. There is no account, and nothing you open is sent anywhere.</p>
              </div>
              <div class="group">
                <div class="group-name">History and recovery</div>
                <div class="rows">
                  <ToggleSwitch
                    v-model="recents"
                    label="Keep a list of files you opened and saved"
                    hint="Names and times, only on this computer. Turning this off deletes the list."
                  />
                  <ToggleSwitch
                    v-model="unsavedKept"
                    label="Keep unfinished work if the app closes"
                    hint="Recover edits, scans and captures after a crash. Protected documents are excluded. Turning this off clears edit and scan recovery copies. Existing captures stay in Recent captures until discarded."
                  />
                </div>
              </div>
              <div class="group">
                <div class="group-name">Storage and memory</div>
                <div class="rows">
                  <div class="item">
                    <div>
                      <h3>Temporary files</h3>
                      <p>
                        Previews and results you have not saved use {{ bytes(cache) }}. They are removed when you close the app.
                      </p>
                    </div>
                    <button type="button" class="btn" @click="clear">Clear now</button>
                  </div>
                  <div v-if="scratch" class="item">
                    <div>
                      <h3>Where temporary files are kept</h3>
                      <p>
                        {{
                          scratch.missing
                            ? `“${scratch.name}” isn’t available, so the usual folder is used until the next start.`
                            : scratch.name
                              ? `In “${scratch.name}”.`
                              : 'In the app’s own folder.'
                        }}
                        {{ scratch.free === null ? '' : `${bytes(scratch.free)} free.` }} Work that has already started stays
                        where it is.
                      </p>
                    </div>
                    <div class="row wrap-actions">
                      <button v-if="scratch.name" type="button" class="btn" @click="choose(true)">Use the usual folder</button
                      ><button type="button" class="btn" @click="choose(false)">Choose a folder</button>
                    </div>
                  </div>
                  <div class="item">
                    <div>
                      <h3>Memory</h3>
                      <p>Frees memory from files you are not looking at. Unsaved edits stay.</p>
                    </div>
                    <button type="button" class="btn" @click="release">Free memory</button>
                  </div>
                </div>
              </div>
            </template>
            <template v-else-if="section === 'Shortcuts'">
              <div class="callout soft">
                <span class="callout-ic"><AppIcon name="cursor" :size="20" /></span>
                <p>Click a shortcut, then press the new keys. Escape leaves it unchanged.</p>
              </div>
              <div class="keys">
                <div
                  v-for="[id, c] in Object.entries(commands) as [CommandName, readonly [string, string]][]"
                  :key="id"
                  class="key"
                >
                  <span class="grow">{{ c[0] }}</span><button
                    v-if="settings.shortcuts[id]"
                    type="button"
                    class="link"
                    @click="
                      (() => {
                        const n = { ...settings.shortcuts };
                        delete n[id];
                        void saveSettings({ shortcuts: n });
                      })()
                    "
                  >
                    Reset</button
                  ><button
                    type="button"
                    class="combo num"
                    :class="{ on: taking === id }"
                    :aria-label="`Change shortcut for ${c[0]}`"
                    @click="taking = id"
                    @keydown="take($event, id)"
                    @blur="taking = null"
                  >
                    {{ taking === id ? 'Press keys' : label(combo(id)) }}
                  </button>
                </div>
              </div>
            </template>
            <template v-else-if="section === 'Text recognition'">
              <div class="group block">
                <div class="block-head">
                  <span class="section-ic small"><AppIcon name="scan-text" :size="18" /></span>
                  <div>
                    <h3>Languages to read</h3>
                    <p>Used for scans and photos. The usual languages are already included.</p>
                  </div>
                </div>
                <LanguageField v-model="ocrLanguages" label="Languages to read" plain />
              </div>
              <div class="more">
                <button type="button" class="btn" :aria-expanded="languagesOpen" @click="languagesOpen = !languagesOpen">
                  Add or remove a language
                </button>
                <div v-if="languagesOpen" class="manager-wrap">
                  <LanguageManager />
                </div>
              </div>
            </template>
            <template v-else-if="section === 'Extras'">
              <div v-if="parts.length && parts.every((p) => p.ok)" class="callout soft">
                <span class="callout-ic"><AppIcon name="check" :size="20" /></span>
                <p>Everything needed is ready.</p>
              </div>
              <div v-else-if="parts.some((p) => !p.ok)" class="group">
                <div class="group-name">Needs attention</div>
                <div class="rows">
                  <div v-for="p in parts.filter((p) => !p.ok)" :key="p.name" class="item">
                    <div>
                      <h3>{{ p.name }}</h3>
                      <p>{{ p.text }}</p>
                    </div>
                    <span class="badge warn">Not available</span>
                  </div>
                </div>
              </div>
              <div class="group block">
                <h3>Translation and pictures</h3>
                <ComponentManager />
              </div>
              <div class="group block">
                <AddedFonts />
              </div>
            </template>
            <UpdatesPanel v-else-if="section === 'Updates'" />
            <template v-else>
              <div class="about-card">
                <div class="about-top">
                  <div class="about-mark"><BrandMark :size="64" /></div>
                  <div>
                    <h2>QuireHut</h2>
                    <p class="muted">Free PDF and image tools that work offline.</p>
                    <span class="version num">Version {{ capabilities?.version }}</span>
                  </div>
                </div>
                <ul class="pledges">
                  <li><AppIcon name="shield" :size="15" />Works offline</li>
                  <li><AppIcon name="lock" :size="15" />No account</li>
                  <li><AppIcon name="save" :size="15" />Originals stay unless you choose Replace</li>
                </ul>
              </div>
              <div class="group block legal">
                <p>© 2026 QuireHut. Licensed under the Apache License 2.0.</p>
                <p class="hint">Credit for other people’s work is in the notices that come with the app.</p>
              </div>
            </template>
          </div>
        </section>
      </div>
    </div>
  </div>
</template>
<style scoped>
.settings {
  height: 100%;
  padding: 28px clamp(16px, 3vw, 40px) 40px;
}
.wrap {
  max-width: 1200px;
  margin: 0 auto;
  display: grid;
  gap: clamp(20px, 2.2vw, 26px);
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
.brand {
  width: 44px;
  height: auto;
  border-radius: 22%;
  flex: none;
  filter: drop-shadow(0 6px 14px rgb(24 40 34 / 0.12));
}
.head-title h1 {
  font-size: 28px;
}
.head-title p {
  margin-top: 2px;
  font-size: 13px;
  max-width: 62ch;
}
.saved {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 6px 12px;
  border-radius: 99px;
  border: 1px solid var(--line);
  background: var(--panel);
  color: var(--muted);
  font-size: 12.5px;
  font-weight: 550;
  white-space: nowrap;
}
.saved svg {
  color: var(--action);
}
.cols {
  display: grid;
  grid-template-columns: 230px minmax(0, 1fr);
  gap: clamp(20px, 2.5vw, 32px);
  align-items: start;
}
.nav-panel {
  position: sticky;
  top: 0;
  display: grid;
  gap: 12px;
}
.tabs {
  display: grid;
  gap: 3px;
  padding: 8px;
  border: 1px solid var(--line);
  border-radius: 18px;
  background: var(--panel);
  box-shadow: var(--shadow-1);
}
.tabs button {
  display: flex;
  align-items: center;
  gap: 11px;
  text-align: left;
  min-height: 42px;
  padding: 0 12px;
  border-radius: 11px;
  color: var(--muted);
  font-weight: 550;
  font-size: 13.5px;
  transition:
    background var(--fast),
    color var(--fast);
}
.tabs button span:last-child {
  flex: 1;
}
.tabs button svg {
  flex: none;
  transition: color var(--fast);
}
.tabs button:hover {
  background: var(--canvas);
  color: var(--ink);
}
.tabs button:hover svg {
  color: var(--ink);
}
.tabs [aria-selected='true'] {
  background: var(--tint);
  color: var(--tint-ink);
  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--action) 16%, transparent);
}
.tabs [aria-selected='true'] svg {
  color: var(--action);
}
.nav-foot {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 14px 16px;
  border-radius: 16px;
  border: 1px solid color-mix(in srgb, var(--action) 16%, var(--line));
  background: color-mix(in srgb, var(--tint) 48%, var(--panel));
  color: var(--tint-ink);
  font-size: 12.5px;
  line-height: 1.45;
}
.nav-foot svg {
  flex: none;
  margin-top: 1px;
  opacity: 0.78;
}
.nav-foot p {
  opacity: 0.88;
}
.body {
  display: grid;
  align-content: start;
  border: 1px solid var(--line);
  border-radius: 20px;
  background: var(--panel);
  box-shadow: var(--shadow-1);
  overflow: hidden;
  min-width: 0;
}
.section-head {
  display: flex;
  align-items: flex-start;
  gap: 14px;
  padding: clamp(20px, 2.4vw, 28px);
  border-bottom: 1px solid var(--line);
  background: linear-gradient(135deg, color-mix(in srgb, var(--tint) 36%, var(--panel)), var(--panel) 62%);
}
.section-ic {
  display: grid;
  place-items: center;
  width: 42px;
  height: 42px;
  flex: none;
  border-radius: 13px;
  background: var(--tint);
  color: var(--action);
}
.section-ic.small {
  width: 34px;
  height: 34px;
  border-radius: 10px;
}
.section-head h2 {
  font-size: 19px;
}
.section-head p {
  margin-top: 3px;
  color: var(--muted);
  font-size: 13px;
  line-height: 1.45;
  max-width: 66ch;
}
.content {
  display: grid;
  gap: 18px;
  align-content: start;
  padding: clamp(18px, 2.2vw, 26px);
}
.group {
  border: 1px solid var(--line);
  border-radius: 16px;
  padding: 0 18px;
  background: color-mix(in srgb, var(--canvas) 45%, var(--panel));
  min-width: 0;
}
.group.block {
  display: grid;
  gap: 14px;
  align-content: start;
  padding: 18px;
}
.group-name {
  padding: 14px 2px 0;
  font-size: 11.5px;
  font-weight: 650;
  letter-spacing: 0.07em;
  text-transform: uppercase;
  color: var(--faint);
}
.rows {
  display: grid;
  padding-bottom: 4px;
}
.rows > * {
  padding: 14px 0;
}
.rows > * + * {
  border-top: 1px solid var(--line);
}
.item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: clamp(20px, 4vw, 48px);
  min-width: 0;
}
.item > div:first-child {
  min-width: 0;
}
.item h3 {
  font-size: 13.5px;
  font-weight: 600;
}
.item p {
  margin-top: 2px;
  color: var(--muted);
  font-size: 13px;
  line-height: 1.45;
  max-width: 54ch;
}
.item > :last-child {
  flex: none;
}
.pick {
  width: 220px;
}
.body :deep(.seg) {
  min-width: 220px;
  padding: 4px;
  border: 1px solid var(--line);
  border-radius: 11px;
  background: var(--canvas);
}
.body :deep(.seg > button) {
  min-height: 30px;
  border-radius: 8px;
}
.body :deep(.seg > button[aria-checked='true']) {
  background: var(--panel);
  box-shadow: var(--shadow-1);
}
.callout {
  display: flex;
  align-items: flex-start;
  gap: 12px;
  padding: 14px 16px;
  border-radius: 14px;
  border: 1px solid color-mix(in srgb, var(--action) 18%, var(--line));
  background: color-mix(in srgb, var(--tint) 42%, var(--panel));
}
.callout.soft {
  border-color: var(--line);
  background: color-mix(in srgb, var(--canvas) 55%, var(--panel));
}
.callout-ic {
  display: grid;
  place-items: center;
  width: 36px;
  height: 36px;
  flex: none;
  border-radius: 11px;
  background: var(--tint);
  color: var(--tint-ink);
}
.callout p {
  padding-top: 6px;
  color: var(--muted);
  font-size: 13px;
  line-height: 1.45;
  max-width: 68ch;
}
.callout:not(.soft) p {
  color: var(--tint-ink);
}
.keys {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(310px, 1fr));
  gap: 8px;
}
.key {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 44px;
  padding: 0 10px 0 14px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: color-mix(in srgb, var(--canvas) 38%, var(--panel));
}
.key:hover {
  border-color: color-mix(in srgb, var(--action) 30%, var(--line));
}
.key .grow {
  font-size: 13px;
}
.key .link {
  font-size: 12px;
  font-weight: 500;
}
.combo {
  min-width: 104px;
  min-height: 30px;
  padding: 0 10px;
  border-radius: 8px;
  border: 1px solid var(--line-strong);
  background: var(--panel);
  font-size: 12.5px;
  font-weight: 600;
  box-shadow: 0 1px 0 var(--line);
  transition:
    border-color var(--fast),
    background var(--fast);
}
.combo:hover {
  border-color: var(--action);
}
.combo.on {
  border-color: var(--action);
  background: var(--tint);
  color: var(--tint-ink);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--action) 16%, transparent);
}
.block-head {
  display: flex;
  align-items: flex-start;
  gap: 12px;
}
.block-head h3 {
  font-size: 13.5px;
}
.block-head p {
  margin-top: 2px;
  color: var(--muted);
  font-size: 13px;
  line-height: 1.45;
  max-width: 56ch;
}
.more {
  display: grid;
  gap: 14px;
  justify-items: start;
}
.manager-wrap {
  width: 100%;
  padding: 18px;
  border: 1px solid var(--line);
  border-radius: 16px;
  background: color-mix(in srgb, var(--canvas) 45%, var(--panel));
}
.about-card {
  display: grid;
  gap: 18px;
  padding: clamp(20px, 2.4vw, 28px);
  border: 1px solid var(--line);
  border-radius: 16px;
  background:
    radial-gradient(circle at 100% 0%, color-mix(in srgb, var(--tint) 75%, transparent), transparent 55%),
    color-mix(in srgb, var(--canvas) 35%, var(--panel));
}
.about-top {
  display: flex;
  align-items: center;
  gap: 16px;
}
.about-mark {
  display: grid;
  place-items: center;
  width: 86px;
  height: 86px;
  flex: none;
  border-radius: 24px;
  border: 1px solid var(--line);
  background: var(--panel);
  box-shadow: var(--shadow-1);
}
.about-top h2 {
  font-size: 20px;
}
.about-top p {
  margin-top: 2px;
  font-size: 13px;
}
.version {
  display: inline-block;
  margin-top: 6px;
  padding: 2px 9px;
  border-radius: 99px;
  background: var(--tint);
  color: var(--tint-ink);
  font-size: 12px;
  font-weight: 600;
}
.pledges {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.pledges li {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 6px 11px;
  border: 1px solid var(--line);
  border-radius: 99px;
  background: var(--panel);
  color: var(--muted);
  font-size: 12.5px;
}
.pledges svg {
  color: var(--action);
  flex: none;
}
.legal p {
  font-size: 13px;
}
.wrap-actions {
  flex-wrap: wrap;
  justify-content: flex-end;
  max-width: 340px;
}
@media (max-width: 1100px) {
  .cols {
    grid-template-columns: 1fr;
    gap: 18px;
  }
  .nav-panel {
    position: static;
  }
  .tabs {
    grid-auto-flow: column;
    grid-template-columns: none;
    overflow-x: auto;
    scrollbar-width: none;
    padding: 6px;
  }
  .tabs::-webkit-scrollbar {
    display: none;
  }
  .tabs button {
    white-space: nowrap;
    min-height: 38px;
  }
  .nav-foot {
    display: none;
  }
  .settings {
    padding: 22px 18px 32px;
  }
}
@media (max-width: 700px) {
  .head-title {
    align-items: flex-start;
  }
  .tabs {
    grid-auto-flow: row;
    grid-template-columns: repeat(auto-fill, minmax(160px, 1fr));
    overflow-x: visible;
  }
  .item {
    flex-wrap: wrap;
    gap: 12px;
  }
  .item > :last-child {
    flex: 1 1 auto;
  }
  .pick {
    width: 100%;
  }
  .body :deep(.seg) {
    min-width: 0;
  }
  .wrap-actions {
    justify-content: flex-start;
    max-width: none;
  }
  .keys {
    grid-template-columns: 1fr;
  }
  .about-top {
    align-items: flex-start;
  }
}
</style>
