<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue';
import type { ScratchPlace } from '@/bindings/ScratchPlace';
import type { Settings } from '@/bindings/Settings';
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
import { bytes, plural } from '@/lib/format';
import { languages, refreshLanguages } from '@/lib/languages';
import { combo, commands, label, pressed, type CommandName } from '@/lib/shortcuts';
import { capabilities, notify, refreshHistory, report, saveSettings, settings } from '@/lib/store';
import { forgetAll } from '@/lib/tiles';
const sections = ['General', 'Privacy', 'Shortcuts', 'Text recognition', 'Components', 'About'] as const,
  section = ref<(typeof sections)[number]>('General'),
  cache = ref(0),
  author = ref(settings.author);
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
  auto: 'Follows this computer: fewer tasks at once on battery, or when memory is short.',
  eco: 'One task at a time, and helpers close early. Keeps the computer cooler and quieter.',
  balanced: 'Up to two tasks at once.',
  fast: 'As many tasks at once as the processor and memory allow.',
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
    notify('Memory released', 'Open documents reload when you return to them.');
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
        { name: 'PDF engine', ok: c.pdf, text: c.pdf ? 'Ready' : 'Missing. Reinstall the application.' },
        {
          name: 'HEIC and HEIF photos',
          ok: c.heic,
          text: c.heic
            ? 'Ready. Read with the codec of this computer.'
            : 'This computer has no HEIC codec. Add the one from your system’s maker, then restart this app.',
        },
        {
          name: 'Word, Excel and PowerPoint to PDF',
          ok: true,
          text: c.office
            ? 'Ready. Uses the LibreOffice already on this computer, kept offline and with macros off.'
            : 'Ready. Built in.',
        },
        {
          name: 'Text recognition',
          ok: c.ocrLanguages.length > 0 && !!languages.value?.engine,
          text: !languages.value?.engine
            ? 'Missing. Reinstall the application.'
            : c.ocrLanguages.length
              ? `Tesseract ${languages.value.engine} with ${plural(c.ocrLanguages.length, 'model')}. See Text recognition.`
              : 'The engine is here, but it has no languages. Add them under Text recognition.',
        },
        {
          name: 'Background removal',
          ok: c.background,
          text: c.background ? 'Ready. Pictures are processed on this computer.' : 'Not included in this build.',
        },
        {
          name: 'Archive validation',
          ok: c.pdf,
          text: c.archiveCheck
            ? 'Archive copies are checked here, and once more by the veraPDF on this computer.'
            : 'Ready. Archive copies are checked against the main PDF/A rules before they are saved.',
        },
      ]
    : [];
});
</script>
<template>
  <div class="settings scroll">
    <div class="wrap">
      <h1>Settings</h1>
      <div class="cols">
        <div class="tabs" role="tablist" aria-orientation="vertical" aria-label="Sections">
          <button v-for="s in sections" :key="s" type="button" role="tab" :aria-selected="section === s" @click="section = s">
            {{ s }}
          </button>
        </div>
        <div class="body" role="tabpanel" :aria-label="section">
          <template v-if="section === 'General'">
            <div class="item">
              <div>
                <h3>Appearance</h3>
                <p>High contrast also follows your system’s forced colours.</p>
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
                <h3>Motion</h3>
                <p>Reduces movement in panels and progress.</p>
              </div>
              <SegmentedControl
                v-model="motion"
                label="Motion"
                :options="[
                  { value: 'system', label: 'System' },
                  { value: 'reduced', label: 'Reduced' },
                  { value: 'full', label: 'Full' },
                ]"
              />
            </div>
            <div class="item">
              <div><h3>Paper measurements</h3></div>
              <SegmentedControl
                v-model="units"
                label="Paper measurements"
                :options="[
                  { value: 'mm', label: 'mm' },
                  { value: 'cm', label: 'cm' },
                  { value: 'in', label: 'inches' },
                ]"
              />
            </div>
            <div class="item">
              <div>
                <h3>Processing speed</h3>
                <p>{{ speeds[resource] }}</p>
              </div>
              <SegmentedControl
                v-model="resource"
                label="Processing speed"
                :options="[
                  { value: 'auto', label: 'Automatic' },
                  { value: 'eco', label: 'Eco' },
                  { value: 'balanced', label: 'Balanced' },
                  { value: 'fast', label: 'Performance' },
                ]"
              />
            </div>
            <div class="item">
              <div>
                <h3>When a file name is taken</h3>
                <p>The starting choice for new batches.</p>
              </div>
              <select v-model="conflict" class="select pick" aria-label="When a file name is taken">
                <option value="number">Keep both</option>
                <option value="skip">Skip the file</option>
                <option value="ask">Ask me</option>
              </select>
            </div>
            <div class="item">
              <div>
                <h3>Name on new comments</h3>
                <p>Written into PDFs you comment on. It’s never taken from your computer account.</p>
              </div>
              <input
                v-model="author"
                class="input pick"
                maxlength="60"
                aria-label="Name on new comments"
                @change="saveSettings({ author: author.trim() || 'Reviewer' })"
              />
            </div>
            <div class="item">
              <div>
                <h3>Language</h3>
                <p>The interface is available in English. Documents can use any language.</p>
              </div>
              <span class="muted">English</span>
            </div>
          </template>
          <template v-else-if="section === 'Privacy'">
            <div class="note good">
              <AppIcon name="shield" :size="18" />Your files are processed on this computer. There are no accounts, usage reports,
              advertisements or online services, and processing parts can’t open network connections where the system allows that
              to be enforced.
            </div>
            <ToggleSwitch
              v-model="recents"
              label="Keep a history of opened and saved files"
              hint="Names, places and times, only on this computer. Turning this off deletes the list."
            />
            <ToggleSwitch
              v-model="unsavedKept"
              label="Keep unsaved changes in case the app stops"
              hint="A private list of your edits, and of batches and copies in progress with their places, never a copy of a document. It’s deleted when they are done or you close the app. Protected documents are left out."
            />
            <div class="item">
              <div>
                <h3>Temporary files</h3>
                <p>Previews and results waiting to be saved use {{ bytes(cache) }}. They’re deleted when the app closes.</p>
              </div>
              <button type="button" class="btn" @click="clear">Clear now</button>
            </div>
            <div v-if="scratch" class="item">
              <div>
                <h3>Folder for temporary files</h3>
                <p>
                  {{
                    scratch.missing
                      ? `“${scratch.name}” isn’t available, so the app’s own folder is used until the next start.`
                      : scratch.name
                        ? `In “${scratch.name}”.`
                        : 'In the app’s own folder.'
                  }}
                  {{ scratch.free === null ? '' : `${bytes(scratch.free)} free.` }} New files use it; work that has begun ends
                  where it began.
                </p>
              </div>
              <div class="row">
                <button v-if="scratch.name" type="button" class="btn" @click="choose(true)">Use the usual folder</button
                ><button type="button" class="btn" @click="choose(false)">Choose a folder</button>
              </div>
            </div>
            <div class="item">
              <div>
                <h3>Memory</h3>
                <p>Closes idle helper processes. Unsaved edits are kept.</p>
              </div>
              <button type="button" class="btn" @click="release">Release memory</button>
            </div>
          </template>
          <template v-else-if="section === 'Shortcuts'">
            <p class="muted">Choose a shortcut, then press the new keys. Escape cancels.</p>
            <div v-for="[id, c] in Object.entries(commands) as [CommandName, readonly [string, string]][]" :key="id" class="key">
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
          </template>
          <template v-else-if="section === 'Text recognition'">
            <div class="field">
              <h3>Recognise text in</h3>
              <LanguageField v-model="ocrLanguages" label="Recognise text in" plain />
            </div>
            <h3>Language files</h3>
            <LanguageManager />
          </template>
          <template v-else-if="section === 'Components'">
            <p class="muted">What this app works with. Nothing needs to be installed, and nothing is downloaded.</p>
            <div v-for="p in parts" :key="p.name" class="item">
              <div>
                <h3>{{ p.name }}</h3>
                <p>{{ p.text }}</p>
              </div>
              <span class="badge" :class="p.ok ? 'good' : 'warn'">{{ p.ok ? 'Ready' : 'Not available' }}</span>
            </div>
            <h3>Local models</h3>
            <ComponentManager />
            <AddedFonts />
          </template>
          <template v-else>
            <div class="about">
              <BrandMark :size="64" />
              <div>
                <h2>QuireHut</h2>
                <p class="muted num">Version {{ capabilities?.version }}</p>
                <p class="muted">Free PDF and image tools that work offline.</p>
              </div>
            </div>
            <p>© 2026 Golam Sorwar. Licensed under the Apache License 2.0.</p>
            <p class="hint">Full notices are included with the application in THIRD_PARTY_NOTICES.</p>
          </template>
        </div>
      </div>
    </div>
  </div>
</template>
<style scoped>
.settings {
  height: 100%;
  padding: 28px clamp(20px, 3.5vw, 48px) 40px;
}
.wrap {
  max-width: 860px;
  margin: 0 auto;
  display: grid;
  gap: 22px;
}
.cols {
  display: grid;
  grid-template-columns: 150px minmax(0, 1fr);
  gap: 36px;
}
.tabs {
  display: grid;
  gap: 2px;
  align-content: start;
}
.tabs button {
  text-align: left;
  min-height: 36px;
  padding: 0 12px;
  border-radius: var(--r);
  color: var(--muted);
  font-weight: 550;
}
.tabs button:hover {
  background: var(--panel);
}
.tabs [aria-selected='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.body {
  display: grid;
  gap: 22px;
  align-content: start;
}
.item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 24px;
}
.item p {
  color: var(--muted);
  font-size: 13px;
  max-width: 46ch;
}
.item > :last-child {
  flex: none;
}
.pick {
  width: 200px;
}
.body .seg {
  min-width: 200px;
}
.key {
  display: flex;
  align-items: center;
  gap: 12px;
  margin: -9px 0;
  min-height: 36px;
}
.combo {
  min-width: 120px;
  min-height: 30px;
  border-radius: 8px;
  border: 1px solid var(--line-strong);
  background: var(--panel);
  font-size: 13px;
}
.combo.on {
  border-color: var(--action);
  background: var(--tint);
}
.about {
  display: flex;
  gap: 18px;
  align-items: center;
}
@media (max-width: 1100px) {
  .cols {
    grid-template-columns: 1fr;
    gap: 18px;
  }
  .tabs {
    grid-auto-flow: column;
    justify-content: start;
  }
}
</style>
