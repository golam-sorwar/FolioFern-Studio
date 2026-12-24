<script setup lang="ts">
import { computed } from 'vue';
import { native } from '@/lib/bridge';
import { bytes } from '@/lib/format';
import { mac } from '@/lib/shortcuts';
import { capabilities, saveSettings, savingSettings, settings } from '@/lib/store';
import { blocked, cancelDownload, checkUpdates, downloadUpdate, installUpdate, updates as u } from '@/lib/updates';
import AppIcon from './AppIcon.vue';
import BrandMark from './BrandMark.vue';
import ModalDialog from './ModalDialog.vue';
import ToggleSwitch from './ToggleSwitch.vue';

const title = computed(
  () =>
    ({
      idle: 'Check for a newer version',
      checking: 'Checking GitHub Releases…',
      current: 'You’re up to date',
      available: u.cancelled ? 'Download cancelled' : 'Update available',
      downloading: u.total && u.received === u.total ? 'Verifying signature…' : 'Downloading update',
      cancelling: 'Cancelling download…',
      ready: 'Verified and ready to install',
      installing: 'Installing and restarting…',
    })[u.phase],
);
const check = computed({
  get: () => settings.checkUpdates,
  set: (v: boolean) => void saveSettings(v ? { checkUpdates: true } : { checkUpdates: false, downloadUpdates: false }),
});
const download = computed({
  get: () => settings.checkUpdates && settings.downloadUpdates,
  set: (v: boolean) => void saveSettings({ downloadUpdates: v }),
});
const percent = computed(() => (u.total ? Math.min(100, Math.floor((100 * u.received) / u.total)) : null));
</script>
<template>
  <div class="updates">
    <div class="card">
      <div class="summary">
        <BrandMark :size="44" />
        <div aria-live="polite">
          <h3>{{ title }}</h3>
          <p>
            Installed {{ capabilities?.version ?? '…' }} <strong v-if="u.offer"> → {{ u.offer.version }}</strong>
          </p>
        </div>
        <button v-if="u.phase === 'available'" class="btn primary" type="button" @click="downloadUpdate()">
          Download update
        </button>
        <button
          v-else-if="u.phase === 'downloading' || u.phase === 'cancelling'"
          class="btn"
          type="button"
          :disabled="u.phase === 'cancelling'"
          @click="cancelDownload"
        >
          Cancel
        </button>
        <button
          v-else-if="u.phase === 'ready'"
          class="btn primary"
          type="button"
          :disabled="!!blocked || !u.offer?.canInstall"
          @click="u.confirm = true"
        >
          Install and restart
        </button>
        <button
          v-else
          class="btn primary"
          type="button"
          :disabled="!native || u.phase === 'checking' || u.phase === 'installing'"
          @click="checkUpdates()"
        >
          Check for updates
        </button>
      </div>
      <div v-if="u.phase === 'downloading' || u.phase === 'cancelling'" class="transfer">
        <progress :value="percent ?? undefined" max="100" aria-label="Download progress"></progress>
        <p class="num">
          {{ bytes(u.received) }}<template v-if="u.total"> of {{ bytes(u.total) }} · {{ percent }}%</template>
        </p>
      </div>
      <p v-if="u.error" role="alert">{{ u.error }}</p>
      <p v-if="!native">Use the desktop app to check for updates.</p>
      <p v-else-if="u.phase === 'ready'">
        {{
          !u.offer?.canInstall
            ? 'Installation requires a packaged build. This development copy will stay unchanged.'
            : blocked || 'Ready for this session. Closing QuireHut clears the download.'
        }}
      </p>
      <div class="foot">
        <p>{{ u.checked ? 'Last checked ' + new Date(u.checked).toLocaleString() : 'No completed check yet' }}</p>
        <button v-if="u.phase === 'available'" type="button" class="btn quiet" @click="checkUpdates()">Check again</button>
        <span v-else-if="native">{{ mac ? '⌘ ⇧ U' : 'Ctrl + Shift + U' }}</span>
      </div>
    </div>
    <div v-if="u.offer" class="card">
      <h3>What’s new in {{ u.offer.version }}</h3>
      <p class="notes">{{ u.offer.notes || 'No release notes were provided.' }}</p>
    </div>
    <div class="card options">
      <ToggleSwitch
        v-model="check"
        :disabled="!native || !!savingSettings"
        label="Check automatically"
        hint="Check once a day while QuireHut is open."
      />
      <ToggleSwitch
        v-model="download"
        :disabled="!native || !check || !!savingSettings"
        label="Download in the background"
        hint="Download available updates as you work. You decide when to install."
      />
    </div>
    <div class="privacy">
      <AppIcon name="shield" :size="18" />
      <p>
        Checks contact GitHub, which sees your IP address. Your files, history and settings stay here. QuireHut verifies the
        signature and version before installing.
      </p>
    </div>
    <ModalDialog
      v-if="u.confirm || u.phase === 'installing'"
      :title="u.confirm ? 'Install QuireHut ' + u.offer?.version + '?' : 'Installing update…'"
      @close="u.confirm = false"
    >
      <p>
        {{
          u.confirm
            ? blocked || 'QuireHut will close all tabs, install the verified update and restart. Your settings will be kept.'
            : 'Leave QuireHut open until it restarts.'
        }}
      </p>
      <div v-if="u.confirm" class="actions">
        <button class="btn" type="button" autofocus @click="u.confirm = false">Not now</button>
        <button class="btn primary" type="button" :disabled="!!blocked" @click="installUpdate">Install and restart</button>
      </div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.updates,
.card {
  display: grid;
  gap: 16px;
  min-width: 0;
}
.card {
  border: 1px solid var(--line);
  border-radius: 16px;
  padding: 18px;
  background: color-mix(in srgb, var(--canvas) 45%, var(--panel));
}
.summary,
.foot,
.privacy {
  display: flex;
  align-items: center;
  gap: 14px;
}
.summary {
  flex-wrap: wrap;
}
.summary > div {
  flex: 1;
  min-width: 168px;
}
h3 {
  font-size: 15px;
  font-weight: 650;
}
p,
.foot {
  font-size: 13px;
  color: var(--muted);
  line-height: 1.55;
}
strong {
  color: var(--action);
}
.foot,
.options > :last-child {
  border-top: 1px solid var(--line);
  padding-top: 13px;
}
.foot {
  justify-content: space-between;
  flex-wrap: wrap;
}
.foot,
.foot p {
  font-size: 12px;
}
.privacy {
  align-items: flex-start;
  padding: 0 6px;
  gap: 9px;
  color: var(--action);
}
.privacy svg {
  flex: none;
}
.notes {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 230px;
  overflow: auto;
  color: var(--ink);
}
progress {
  width: 100%;
  accent-color: var(--action);
}
[role='alert'] {
  color: var(--danger);
}
</style>
