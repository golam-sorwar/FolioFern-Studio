import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
const bridge = vi.hoisted(() => ({ run: vi.fn(), listen: vi.fn(), save: vi.fn().mockResolvedValue(null) }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  native: true,
  updater: bridge.run,
  updateEvents: bridge.listen,
  call: bridge.save,
}));
import UpdatesPanel from '@/components/UpdatesPanel.vue';
import { modals } from '@/lib/shortcuts';
import { activeId, settings, tabs, unsaved, savingSettings } from '@/lib/store';
import { settingsAt } from '@/lib/components';
import { updates as u, checkUpdates, downloadUpdate, installUpdate, startUpdates, openUpdates, blocked } from '@/lib/updates';
const offer = { version: '9.0.0', notes: 'Improved printing <img src="https://invalid.test">', canInstall: true };
let stop: (() => void) | undefined;
beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  Object.assign(u, { phase: 'idle', offer: null, confirm: false, error: '', checked: 0, cancelled: false, automatic: false });
  settings.checkUpdates = false;
  settings.downloadUpdates = false;
  bridge.listen.mockResolvedValue(() => {});
});
afterEach(() => {
  stop?.();
  stop = undefined;
  unsaved.clear();
  tabs.splice(1);
  activeId.value = 'home';
  settingsAt.value = '';
  savingSettings.value = 0;
  modals.open = 0;
});
it('opens Settings even while a dialog is up or an install is in progress', () => {
  modals.open = 1;
  u.phase = 'installing';
  openUpdates();
  expect(activeId.value).toBe('settings');
  expect(settingsAt.value).toBe('');
  modals.open = 0;
  u.phase = 'available';
  openUpdates();
  expect(settingsAt.value).toBe('Updates');
  expect(activeId.value).toBe('settings');
});
it('does not contact GitHub by default; the native shortcut opens Updates and checks once', async () => {
  stop = await startUpdates();
  expect(bridge.run).not.toHaveBeenCalled();
  bridge.run.mockResolvedValueOnce(null);
  bridge.listen.mock.calls[0]![0](true);
  await flushPromises();
  expect(activeId.value).toBe('settings');
  expect(settingsAt.value).toBe('Updates');
  expect(bridge.run).toHaveBeenCalledExactlyOnceWith('check');
  expect(u.phase).toBe('current');
});
it('checks at most once per day in automatic mode and never installs in the background', async () => {
  settings.checkUpdates = true;
  settings.downloadUpdates = true;
  bridge.run.mockResolvedValueOnce(offer).mockResolvedValueOnce(null);
  stop = await startUpdates();
  await flushPromises();
  expect(bridge.run.mock.calls).toEqual([['check'], ['download']]);
  expect(u.phase).toBe('ready');
  stop?.();
  u.phase = 'idle';
  u.offer = null;
  stop = await startUpdates();
  await flushPromises();
  expect(bridge.run).toHaveBeenCalledTimes(2);
});
it('shows plain-text notes, progress and cancellation, and allows retry', async () => {
  stop = await startUpdates();
  const panel = mount(UpdatesPanel);
  bridge.run.mockResolvedValueOnce(offer);
  await panel.get('button.btn.primary').trigger('click');
  await flushPromises();
  expect(panel.text()).toContain('Improved printing');
  expect(panel.find('.notes img').exists()).toBe(false);
  let cancel!: () => void;
  bridge.run
    .mockImplementationOnce(
      () =>
        new Promise((_, reject) => {
          cancel = () => reject('cancelled');
        }),
    )
    .mockImplementationOnce(() => cancel());
  await panel.get('button.btn.primary').trigger('click');
  bridge.listen.mock.calls[0]![1](50, 200);
  await nextTick();
  expect(panel.text()).toContain('25%');
  await panel.get('.summary button').trigger('click');
  await flushPromises();
  expect(panel.text()).toContain('Download cancelled');
  bridge.run.mockResolvedValueOnce(null);
  await downloadUpdate();
  expect(u.phase).toBe('ready');
  panel.unmount();
});
it('requires confirmation and rechecks unsaved work and pending settings writes before installation', async () => {
  u.offer = offer;
  u.phase = 'ready';
  await installUpdate();
  expect(bridge.run).not.toHaveBeenCalled();
  openUpdates();
  unsaved.set('settings', () => true);
  u.confirm = true;
  expect(blocked.value).toContain('Save or close');
  await installUpdate();
  unsaved.clear();
  savingSettings.value = 1;
  await installUpdate();
  expect(bridge.run).not.toHaveBeenCalled();
  savingSettings.value = 0;
  bridge.run.mockRejectedValueOnce('install');
  await installUpdate();
  expect(bridge.run).toHaveBeenCalledExactlyOnceWith('install');
  expect(u.phase).toBe('available');
  expect(u.error).toContain('Installation failed');
});

it('starts a background download when downloads are turned on for an offered update', async () => {
  stop = await startUpdates();
  u.offer = offer;
  u.phase = 'available';
  bridge.run.mockResolvedValueOnce(null);
  settings.checkUpdates = true;
  settings.downloadUpdates = true;
  await flushPromises();
  expect(bridge.run.mock.calls).toEqual([['download']]);
  expect(u.phase).toBe('ready');
});

it('drops an untrusted offer and recovers after a network failure', async () => {
  bridge.run.mockRejectedValueOnce('network').mockResolvedValueOnce(offer).mockRejectedValueOnce('signature');
  await checkUpdates();
  expect(u.error).toContain('connection');
  await checkUpdates();
  await downloadUpdate();
  expect(u.phase).toBe('idle');
  expect(u.offer).toBeNull();
  expect(u.error).toContain('signature');
});
