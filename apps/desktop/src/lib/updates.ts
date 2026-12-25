import { computed, reactive, ref, watch } from 'vue';
import { native, updater, updateEvents, type UpdateOffer } from './bridge';
import { settingsAt } from './components';
import { modals } from './shortcuts';
import { hasUnsaved, leftovers, settings, show, tabs, unsaved, working, savingSettings } from './store';

type Phase = 'idle' | 'checking' | 'current' | 'available' | 'downloading' | 'cancelling' | 'ready' | 'installing';
const day = 86400000;
export const updates = reactive({
  phase: 'idle' as Phase,
  offer: null as UpdateOffer | null,
  received: 0,
  total: null as number | null,
  error: '',
  checked: 0,
  automatic: false,
  confirm: false,
  cancelled: false,
});
/** Work a page runs on its own, outside the list of jobs, which a restart would cut off. */
export const underway = ref(0);
/** Pages that hold nothing a restart would lose unless they say so through `unsaved`. */
const holdsNothing = new Set(['files', 'compare', 'check', 'compress-image', 'copy-files', 'markdown-studio']);
export const blocked = computed(() => {
  if (working.value || underway.value) return 'Wait for running or paused jobs and transfers to finish.';
  if (savingSettings.value) return 'Wait for settings to finish saving.';
  if (leftovers.value.length) return 'Review recovered work before restarting.';
  const names = tabs.filter((tab) => hasUnsaved(tab)).map((t) => t.title);
  if (names.length) return 'Save or close unsaved work first: ' + names.join(', ');
  const tools = tabs.filter((tab) => tab.kind === 'tool' && !unsaved.has(tab.id) && !holdsNothing.has(tab.tool));
  if (tools.length) return 'Save your work and close ' + tools.map((t) => t.title).join(', ') + ' before restarting.';
  return '';
});
const errors = {
  signature: 'The signature or version did not match. The download was discarded. Check for updates again.',
  unsupported: 'This release does not have a compatible package for this computer.',
  unavailable: 'No signed update feed is available yet. Try again after the next release.',
  network: 'Could not reach GitHub or read the update. Check your connection and try again.',
  storage: 'Could not save the download. Check free disk space and try again.',
  space: 'There isn’t enough free disk space for this update. Free some space and try again.',
  durability: 'Update replaced the application, but the drive could not confirm the change. Check the drive before restarting.',
  install: 'Installation failed. Check permissions and disk space, then download again.',
  work: 'Save your changes and finish running tasks before restarting.',
  expired: 'The download is no longer available. Check for updates again.',
  desktop: 'Open the desktop application to check for updates.',
  development: 'Installation is only available in a packaged version of QuireHut.',
  busy: 'An update is already in progress.',
};
const message = (e: unknown) => (Object.hasOwn(errors, String(e)) ? errors[e as keyof typeof errors] : errors.network);
export function openUpdates(check = false) {
  const busy = modals.open || updates.phase === 'installing';
  if (!busy) settingsAt.value = 'Updates';
  show('settings');
  if (check && !busy) void checkUpdates();
}
export async function checkUpdates(automatic = false) {
  if (!['idle', 'current', 'available'].includes(updates.phase) || (automatic && !settings.checkUpdates)) return;
  Object.assign(updates, { phase: 'checking', error: '', cancelled: false, automatic });
  try {
    updates.offer = await updater('check');
    updates.checked = Date.now();
    try {
      localStorage.setItem('quirehut.lastCheck', String(updates.checked));
    } catch {
      /* Optional display history. */
    }
    updates.phase = updates.offer ? 'available' : 'current';
    if (updates.offer && settings.downloadUpdates && settings.checkUpdates) await downloadUpdate(true);
  } catch (e) {
    updates.phase = updates.offer ? 'available' : 'idle';
    updates.error = message(e);
  }
}
/** The version whose download the person stopped. Only they start it again. */
const declinedKey = 'quirehut.declinedUpdate';
let declinedHere = '';
function declined(): string {
  try {
    return localStorage.getItem(declinedKey) ?? '';
  } catch {
    return declinedHere;
  }
}
function decline(version: string) {
  declinedHere = version;
  try {
    localStorage.setItem(declinedKey, version);
  } catch {
    /* Remembered until the app closes. */
  }
}
export async function downloadUpdate(automatic = false) {
  if (!updates.offer || updates.phase !== 'available') return;
  if (automatic && updates.offer.version === declined()) return;
  if (!automatic) decline('');
  Object.assign(updates, { phase: 'downloading', error: '', cancelled: false, received: 0, total: null, automatic });
  try {
    await updater('download');
    updates.phase = 'ready';
  } catch (e) {
    updates.cancelled = e === 'cancelled';
    updates.error = updates.cancelled ? '' : message(e);
    updates.phase = 'available';
    if (e === 'signature' || e === 'expired' || e === 'durability') {
      updates.offer = null;
      updates.phase = 'idle';
    }
  }
}
export async function cancelDownload() {
  if (updates.phase !== 'downloading' || !updates.offer) return;
  decline(updates.offer.version);
  await stopDownload();
}
async function stopDownload() {
  if (updates.phase !== 'downloading') return;
  updates.phase = 'cancelling';
  try {
    await updater('cancel');
  } catch (e) {
    if (updates.phase === 'cancelling') {
      updates.error = message(e);
      updates.phase = 'downloading';
    }
  }
}
export async function installUpdate() {
  if (!updates.confirm || updates.phase !== 'ready' || blocked.value || !updates.offer?.canInstall) return;
  updates.confirm = false;
  updates.phase = 'installing';
  updates.error = '';
  try {
    await updater('install');
  } catch (e) {
    updates.error = message(e);
    // The download is still there when the only trouble is running work or a full disk.
    updates.phase = e === 'work' || e === 'space' ? 'ready' : 'available';
    if (e === 'signature' || e === 'expired' || e === 'durability') {
      updates.offer = null;
      updates.phase = 'idle';
    }
  }
}
export async function startUpdates() {
  if (!native) return;
  const off = await updateEvents(openUpdates, (received, total) => {
    if (updates.phase === 'downloading') Object.assign(updates, { received, total });
  });
  try {
    updates.checked = Number(localStorage.getItem('quirehut.lastCheck')) || 0;
  } catch {
    /* Storage may be disabled. */
  }
  let attempted = 0;
  try {
    attempted = Number(localStorage.getItem('quirehut.autoAttempt')) || 0;
  } catch {
    /* Per-session fallback. */
  }
  const due = () => {
    const now = Date.now(),
      last = Math.max(updates.checked, attempted);
    if (!savingSettings.value && settings.checkUpdates && !updates.offer && (now - last >= day || now < last)) {
      attempted = now;
      try {
        localStorage.setItem('quirehut.autoAttempt', String(now));
      } catch {
        /* Per-session fallback. */
      }
      void checkUpdates(true);
    }
  };
  const timer = window.setInterval(due, 30 * 60 * 1000);
  let enabled = false;
  const stop = watch(
    () => [settings.checkUpdates, settings.downloadUpdates, !!savingSettings.value],
    ([check, download, saving]) => {
      if ((!check || !download) && updates.automatic) void stopDownload();
      if (saving) return;
      if (check && download && !enabled && updates.phase === 'available') void downloadUpdate(true);
      enabled = !!(check && download);
      due();
    },
    { immediate: true },
  );
  return () => {
    stop();
    off();
    window.clearInterval(timer);
  };
}
