<script setup lang="ts">
/** Local Email Sandbox: SMTP capture, inbox inspection, project setup, simulations and diagnostics. */
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type { MailAttachment } from '@/bindings/MailAttachment';
import type { MailAttempt } from '@/bindings/MailAttempt';
import type { MailComparison } from '@/bindings/MailComparison';
import type { MailFailureKind } from '@/bindings/MailFailureKind';
import type { MailInboxPage } from '@/bindings/MailInboxPage';
import type { MailMessage } from '@/bindings/MailMessage';
import type { MailMessageDetail } from '@/bindings/MailMessageDetail';
import type { MailProject } from '@/bindings/MailProject';
import type { MailSimulationRule } from '@/bindings/MailSimulationRule';
import type { MailTestResult } from '@/bindings/MailTestResult';
import type { MailWorkspace } from '@/bindings/MailWorkspace';
import { asError, call } from '@/lib/bridge';
import { copyText } from '@/lib/clipboard';
import { emailApiExamples, emailConfigExamples, emailDevices, emailPreviewDocument } from '@/lib/emailSandbox';
import { bytes, explain } from '@/lib/format';
import { mailEvents, notify } from '@/lib/store';

const workspace = ref<MailWorkspace | null>(null);
const projectId = ref(localStorage.getItem('quirehut-mail-project') || 'default');
const section = ref<'inbox' | 'setup' | 'simulate' | 'activity'>('inbox');
const message = ref('');
const error = ref('');
const busy = ref(false);

const projects = computed(() => workspace.value?.projects ?? []);
const current = computed(() => projects.value.find((p) => p.project.id === projectId.value) ?? projects.value[0]);
const project = computed<MailProject | null>(() => current.value?.project ?? null);
const status = computed(() => current.value?.status ?? null);
const stats = computed(() => current.value?.stats ?? null);
const overview = computed(() => workspace.value?.overview ?? null);
const running = computed(() => !!(status.value?.smtpRunning || status.value?.apiRunning));
const statusLabel = computed(() => {
  if (!status.value) return 'Loading';
  if (status.value.smtpRunning && status.value.apiRunning) return 'Running';
  if (status.value.smtpRunning) return 'SMTP only';
  if (status.value.apiRunning) return 'API only';
  if (status.value.smtpError || status.value.apiError) return 'Port conflict';
  return 'Stopped';
});

function flash(text: string) {
  message.value = text;
  error.value = '';
}
function fail(e: unknown) {
  const x = explain(asError(e));
  error.value = `${x.title}. ${x.next}`;
  message.value = '';
}

const editing = ref<MailProject | null>(null);
const dirty = ref(false);
let editingFor = '';
watch(
  () => current.value?.project,
  (p) => {
    if (!p) {
      editing.value = null;
      return;
    }
    if (editingFor !== p.id) {
      editingFor = p.id;
      editing.value = JSON.parse(JSON.stringify(p));
      dirty.value = false;
    } else if (!dirty.value && editing.value) {
      editing.value = JSON.parse(JSON.stringify(p));
    }
  },
  { immediate: true, deep: true },
);
function markDirty() {
  dirty.value = true;
}

async function refreshWorkspace() {
  try {
    const ws = await call('mailWorkspace');
    workspace.value = ws;
    if (!ws.projects.some((p) => p.project.id === projectId.value) && ws.projects[0]) {
      projectId.value = ws.projects[0].project.id;
      localStorage.setItem('quirehut-mail-project', projectId.value);
    }
    if (editingFor !== projectId.value) {
      const p = ws.projects.find((x) => x.project.id === projectId.value)?.project;
      if (p) {
        editing.value = JSON.parse(JSON.stringify(p));
        editingFor = p.id;
        dirty.value = false;
      }
    }
  } catch (e) {
    fail(e);
  }
}

async function switchProject(id: string) {
  projectId.value = id;
  localStorage.setItem('quirehut-mail-project', id);
  editingFor = '';
  dirty.value = false;
  selectedId.value = null;
  selectedIds.value = [];
  detail.value = null;
  comparison.value = null;
  await refreshWorkspace();
  await loadInbox();
  if (section.value === 'activity' || section.value === 'simulate') await loadAttempts();
}

async function toggleService() {
  if (!project.value) return;
  busy.value = true;
  try {
    if (running.value) await call('mailStopProject', { project: project.value.id });
    else await call('mailStartProject', { project: project.value.id });
    await refreshWorkspace();
    flash(running.value ? 'Email Sandbox started on this computer.' : 'Email Sandbox stopped.');
  } catch (e) {
    fail(e);
  } finally {
    busy.value = false;
  }
}

function normalizedProject(source: MailProject): MailProject {
  const p: MailProject = JSON.parse(JSON.stringify(source));
  p.smtpPort = Number(p.smtpPort) || 0;
  p.apiPort = Number(p.apiPort) || 0;
  p.retentionDays = Math.max(0, Number(p.retentionDays) || 0);
  p.maxMessages = Math.max(0, Number(p.maxMessages) || 0);
  p.simulations = p.simulations.map((r) => {
    const rawTimes = r.failTimes as unknown as number | string | null | undefined;
    const failTimes =
      rawTimes === null || rawTimes === undefined || rawTimes === '' || Number.isNaN(Number(rawTimes))
        ? undefined
        : Math.max(1, Math.round(Number(rawTimes)));
    return {
      ...r,
      afterMessages: Math.max(0, Number(r.afterMessages) || 0),
      failTimes,
      delayMs: Math.min(60000, Math.max(0, Number(r.delayMs) || 0)),
    };
  });
  return p;
}

async function saveProject() {
  if (!editing.value) return;
  busy.value = true;
  try {
    await call('mailUpdateProject', { project: normalizedProject(editing.value) });
    dirty.value = false;
    await refreshWorkspace();
    await loadInbox(true);
    flash('Project settings saved.');
  } catch (e) {
    fail(e);
  } finally {
    busy.value = false;
  }
}

async function disableSimulations() {
  if (!project.value) return;
  try {
    const view = await call('mailDisableSimulations', { project: project.value.id });
    editing.value = JSON.parse(JSON.stringify(view.project));
    dirty.value = false;
    await refreshWorkspace();
    flash('All failure simulations are disabled.');
  } catch (e) {
    fail(e);
  }
}

const newProjectName = ref('');
const newProjectColor = ref('#0d5c36');
async function createProject() {
  if (!newProjectName.value.trim()) {
    error.value = 'Enter a project name first.';
    return;
  }
  try {
    const view = await call('mailNewProject', { name: newProjectName.value.trim(), color: newProjectColor.value });
    newProjectName.value = '';
    await switchProject(view.project.id);
    section.value = 'setup';
    flash(`Created ${view.project.name} with its own inbox and ports.`);
  } catch (e) {
    fail(e);
  }
}

const confirm = ref<{ title: string; text: string; label: string; run: () => Promise<void> } | null>(null);
function askDeleteProject() {
  if (!project.value) return;
  if (projects.value.length <= 1) {
    error.value = 'Keep at least one project. Add another project before deleting this one.';
    return;
  }
  const id = project.value.id;
  const name = project.value.name;
  confirm.value = {
    title: `Delete ${name}?`,
    text: 'Its captured emails, attachments, attempts and settings will be permanently removed from this computer.',
    label: 'Delete project',
    run: async () => {
      try {
        await call('mailDeleteProject', { project: id });
        editingFor = '';
        await refreshWorkspace();
        await loadInbox();
        flash('Project deleted.');
      } catch (e) {
        fail(e);
      }
    },
  };
}

const testResult = ref<MailTestResult | null>(null);
const sampleTo = ref('you@example.test');
async function testConnection() {
  if (!project.value) return;
  busy.value = true;
  try {
    testResult.value = await call('mailTestConnection', { project: project.value.id });
    flash(testResult.value.message);
  } catch (e) {
    fail(e);
  } finally {
    busy.value = false;
  }
}
async function sendSample() {
  if (!project.value) return;
  busy.value = true;
  try {
    const res = await call('mailSendSample', { project: project.value.id, to: sampleTo.value.trim() });
    if (res.accepted) flash(res.message);
    else error.value = res.message;
    await refreshWorkspace();
    await loadInbox(true);
  } catch (e) {
    fail(e);
  } finally {
    busy.value = false;
  }
}

const examples = computed(() => (editing.value ? emailConfigExamples(editing.value) : []));
const apiExamples = computed(() => (editing.value ? emailApiExamples(editing.value) : []));
const allExamples = computed(() => [...examples.value, ...apiExamples.value]);
const selectedExample = ref('laravel');
const currentExample = computed(() => allExamples.value.find((x) => x.id === selectedExample.value) ?? allExamples.value[0]);
async function copy(value: string, label: string) {
  if (!value) return;
  const ok = await copyText(value);
  if (ok) flash(`Copied ${label}.`);
  else error.value = 'Could not copy to the clipboard.';
}

const query = reactive({
  folder: '',
  search: '',
  tag: '',
  unreadOnly: false,
  starredOnly: false,
  hasAttachments: false,
  duplicatesOnly: false,
  from: '',
  subject: '',
});
const page = ref<MailInboxPage | null>(null);
const inboxLimit = ref(500);
const messages = computed(() => page.value?.messages ?? []);
const selectedIds = ref<number[]>([]);
const selectedId = ref<number | null>(null);
const detail = ref<MailMessageDetail | null>(null);
const detailTab = ref<'preview' | 'text' | 'html' | 'headers' | 'raw' | 'attachments' | 'links' | 'checks' | 'tools'>('preview');
const groupThreads = ref(false);
const comparison = ref<MailComparison | null>(null);
const allChosen = computed(() => messages.value.length > 0 && selectedIds.value.length === messages.value.length);
const threadGroups = computed(() => {
  if (!groupThreads.value)
    return messages.value.map((m) => ({ key: String(m.id), conversation: m.conversationId, messages: [m] }));
  const map = new Map<string, MailMessage[]>();
  for (const m of messages.value) {
    const key = m.conversationId || String(m.id);
    const list = map.get(key) ?? [];
    list.push(m);
    map.set(key, list);
  }
  return [...map.entries()].map(([key, list]) => ({ key, conversation: key, messages: list }));
});

async function loadInbox(silent = false) {
  if (!project.value) return;
  const oldTop = messages.value[0]?.id ?? null;
  const oldTotal = page.value?.total ?? 0;
  try {
    const res = await call('mailInbox', {
      project: project.value.id,
      query: {
        folder: query.folder,
        search: query.search,
        tag: query.tag,
        unreadOnly: query.unreadOnly,
        starredOnly: query.starredOnly,
        hasAttachments: query.hasAttachments,
        duplicatesOnly: query.duplicatesOnly,
        from: query.from,
        subject: query.subject,
        limit: inboxLimit.value,
        offset: 0,
      },
    });
    page.value = res;
    selectedIds.value = selectedIds.value.filter((id) => res.messages.some((m) => m.id === id));
    if (
      silent &&
      oldTop !== null &&
      res.messages[0] &&
      res.messages[0].id !== oldTop &&
      res.total > oldTotal &&
      project.value.notifications
    ) {
      const newest = res.messages[0];
      notify(`New email: ${newest.subject || '(no subject)'}`, `From ${newest.fromAddress || newest.fromName}`, 'info');
      try {
        if ('Notification' in window && Notification.permission === 'granted') {
          new Notification(`New email: ${newest.subject || '(no subject)'}`, {
            body: `From ${newest.fromAddress || newest.fromName}`,
          });
        }
      } catch {
        // In-app notice already told the person.
      }
    }
  } catch (e) {
    fail(e);
  }
}

async function loadMoreMessages() {
  inboxLimit.value = Math.min(2000, inboxLimit.value + 500);
  await loadInbox(true);
}

function messageLabel(m: MailMessage) {
  return `email ${m.id} from ${m.fromName || m.fromAddress || 'unknown sender'}, ${m.subject || '(no subject)'}`;
}

function toggleSelected(id: number) {
  selectedIds.value = selectedIds.value.includes(id) ? selectedIds.value.filter((x) => x !== id) : [...selectedIds.value, id];
}
function toggleAll() {
  selectedIds.value = allChosen.value ? [] : messages.value.map((m) => m.id);
}

async function setFlags(
  ids: number[],
  patch: { read?: boolean; starred?: boolean; folder?: string; addTag?: string; removeTag?: string },
) {
  if (!project.value || !ids.length) return;
  try {
    await call('mailSetFlags', { project: project.value.id, ids, ...patch });
    await loadInbox(true);
    await refreshWorkspace();
    if (detail.value && ids.includes(detail.value.message.id)) {
      if (patch.read !== undefined) detail.value.message.read = patch.read;
      if (patch.starred !== undefined) detail.value.message.starred = patch.starred;
      if (patch.folder) detail.value.message.folder = patch.folder;
      if (patch.addTag) {
        const tag = patch.addTag.trim();
        if (tag && !detail.value.message.tags.includes(tag)) detail.value.message.tags = [...detail.value.message.tags, tag];
        detailTag.value = '';
      }
      if (patch.removeTag) {
        detail.value.message.tags = detail.value.message.tags.filter((t) => t !== patch.removeTag);
      }
    }
  } catch (e) {
    fail(e);
  }
}

async function toggleStar(m: MailMessage) {
  await setFlags([m.id], { starred: !m.starred });
}

async function openMessage(id: number, markRead = true) {
  if (!project.value) return;
  selectedId.value = id;
  detailTab.value = 'preview';
  try {
    detail.value = await call('mailMessage', { project: project.value.id, id, markRead });
    if (markRead) {
      await loadInbox(true);
      await refreshWorkspace();
    }
  } catch (e) {
    fail(e);
  }
}

const mailList = useTemplateRef<HTMLElement>('mailList');
async function deleteMessages(ids: number[]) {
  if (!project.value || !ids.length) return;
  try {
    const n = await call('mailDeleteMessages', { project: project.value.id, ids });
    if (selectedId.value && ids.includes(selectedId.value)) {
      selectedId.value = null;
      detail.value = null;
    }
    selectedIds.value = selectedIds.value.filter((id) => !ids.includes(id));
    await loadInbox(true);
    await refreshWorkspace();
    flash(`${n} email${n === 1 ? '' : 's'} deleted.`);
    await nextTick();
    if (document.activeElement === document.body) mailList.value?.focus();
  } catch (e) {
    fail(e);
  }
}
function askDeleteMessages(ids: number[]) {
  confirm.value = {
    title: `Delete ${ids.length} email${ids.length === 1 ? '' : 's'}?`,
    text: 'Deleted test emails cannot be recovered.',
    label: 'Delete',
    run: () => deleteMessages(ids),
  };
}
function askClearInbox() {
  if (!project.value) return;
  confirm.value = {
    title: `Clear ${project.value.name} inbox?`,
    text: 'All captured messages and attachments in this project will be permanently deleted. Other projects are not affected.',
    label: 'Clear inbox',
    run: async () => {
      try {
        const n = await call('mailClearInbox', { project: project.value!.id });
        selectedId.value = null;
        detail.value = null;
        selectedIds.value = [];
        await loadInbox(true);
        await refreshWorkspace();
        flash(`Cleared ${n} email${n === 1 ? '' : 's'}.`);
      } catch (e) {
        fail(e);
      }
    },
  };
}

const detailTag = ref('');
watch(
  () => detail.value?.message.id,
  () => {
    detailTag.value = '';
  },
);

async function compareSelected() {
  if (!project.value || selectedIds.value.length !== 2) return;
  try {
    comparison.value = await call('mailCompare', {
      project: project.value.id,
      left: selectedIds.value[0]!,
      right: selectedIds.value[1]!,
    });
  } catch (e) {
    fail(e);
  }
}

const previewWidth = ref(1024);
const compareWidth = ref(375);
const safeWidth = (w: number) => (Number.isFinite(Number(w)) ? Math.min(2000, Math.max(200, Math.round(Number(w)))) : 1024);
const previewPx = computed(() => safeWidth(previewWidth.value));
const comparePx = computed(() => safeWidth(compareWidth.value));
const compareWidths = ref(false);
const previewZoom = ref(100);
const previewDark = ref(false);
const previewImages = ref(false);
const inlineImages = computed(() => {
  const map = new Map<string, string>();
  for (const a of detail.value?.attachments ?? []) {
    if (a.contentId && a.dataUrl) map.set(a.contentId, a.dataUrl);
  }
  return map;
});
const previewDoc = computed(() =>
  detail.value
    ? emailPreviewDocument(detail.value.html, detail.value.text, {
        images: previewImages.value,
        dark: previewDark.value,
        inline: inlineImages.value,
      })
    : '',
);
function useDevice(width: number) {
  previewWidth.value = width;
}

async function saveMessage() {
  if (!project.value || !detail.value) return;
  try {
    const saved = await call('mailSaveMessage', { project: project.value.id, id: detail.value.message.id });
    if (saved) flash('Saved the original EML file.');
    else flash('Save cancelled.');
  } catch (e) {
    fail(e);
  }
}
async function saveAttachment(a: MailAttachment) {
  if (!project.value || !detail.value) return;
  try {
    const saved = await call('mailSaveAttachment', {
      project: project.value.id,
      id: detail.value.message.id,
      index: a.index,
    });
    if (saved) flash(`Saved ${a.filename}.`);
    else flash('Save cancelled.');
  } catch (e) {
    fail(e);
  }
}
async function importMessages() {
  if (!project.value) return;
  try {
    const n = await call('mailImportMessages', { project: project.value.id });
    await loadInbox(true);
    await refreshWorkspace();
    flash(n ? `Imported ${n} message${n === 1 ? '' : 's'} from local EML files.` : 'No messages imported.');
  } catch (e) {
    fail(e);
  }
}
async function exportMbox() {
  if (!project.value) return;
  try {
    const saved = await call('mailExportMbox', { project: project.value.id });
    flash(saved ? 'Exported the inbox as an mbox file.' : 'Export cancelled.');
  } catch (e) {
    fail(e);
  }
}

const attempts = ref<MailAttempt[]>([]);
async function loadAttempts() {
  if (!project.value) return;
  try {
    attempts.value = await call('mailAttempts', { project: project.value.id, limit: 200 });
  } catch (e) {
    fail(e);
  }
}
function changeSection(next: 'inbox' | 'setup' | 'simulate' | 'activity') {
  section.value = next;
  message.value = '';
  error.value = '';
  if (next === 'simulate' || next === 'activity') void loadAttempts();
}
function isCustomWidth() {
  return !emailDevices.some((d) => d.width === previewWidth.value);
}

const simulationKinds: { value: MailFailureKind; label: string }[] = [
  { value: 'temporaryFailure', label: 'Temporary delivery failure (451)' },
  { value: 'permanentRejection', label: 'Permanent rejection (554)' },
  { value: 'recipientRejection', label: 'Recipient rejection (550)' },
  { value: 'authenticationFailure', label: 'Authentication failure (535)' },
  { value: 'slowResponse', label: 'Slow server response' },
  { value: 'connectionInterruption', label: 'Connection interruption' },
  { value: 'messageSizeRejection', label: 'Message size rejection (552)' },
  { value: 'rateLimit', label: 'Rate limiting (452)' },
  { value: 'selectedMessage', label: 'Selected message failure' },
  { value: 'retryThenSuccess', label: 'Failure followed by successful retry' },
];
function addSimulation() {
  if (!editing.value) return;
  editing.value.simulations.push({
    id: `sim-${Date.now().toString(36)}`,
    kind: 'temporaryFailure',
    enabled: true,
    matchSender: '',
    matchRecipient: '',
    matchSubject: '',
    afterMessages: 0,
    failTimes: 1,
    delayMs: 1500,
  } satisfies MailSimulationRule);
  markDirty();
}
function addRoutingRule() {
  if (!editing.value) return;
  editing.value.routingRules.push({
    id: `route-${Date.now().toString(36)}`,
    matchRecipient: '',
    matchSubject: '',
    tag: '',
    folder: 'inbox',
  });
  markDirty();
}
function enableNotifications() {
  if (editing.value?.notifications && 'Notification' in window && Notification.permission === 'default') {
    void Notification.requestPermission();
  }
  markDirty();
}

let liveTimer = 0;
function scheduleLive() {
  clearTimeout(liveTimer);
  liveTimer = window.setTimeout(async () => {
    await refreshWorkspace();
    await loadInbox(true);
    if (section.value === 'simulate' || section.value === 'activity') await loadAttempts();
  }, 140);
}
watch(
  () => mailEvents.get(projectId.value) ?? 0,
  () => scheduleLive(),
);

onMounted(async () => {
  await refreshWorkspace();
  await loadInbox();
});
onUnmounted(() => clearTimeout(liveTimer));
</script>

<template>
  <div class="email-sandbox">
    <header class="mail-top">
      <div class="project-pick">
        <span class="colour-dot" :style="{ background: project?.color ?? '#0d5c36' }" aria-hidden="true" />
        <label class="label" for="mail-project">Project</label>
        <select
          id="mail-project"
          class="select project-select"
          :value="project?.id ?? ''"
          @change="switchProject(($event.target as HTMLSelectElement).value)"
        >
          <option v-for="p in projects" :key="p.project.id" :value="p.project.id">{{ p.project.name }}</option>
        </select>
      </div>
      <div class="row wrap status-row">
        <span
          class="status-pill"
          :class="{ on: running, conflict: !!status?.smtpError || !!status?.apiError }"
          data-testid="mail-status"
        >
          {{ statusLabel }}
        </span>
        <button
          type="button"
          class="btn primary"
          :disabled="busy || !project"
          data-testid="mail-start-stop"
          @click="toggleService"
        >
          {{ running ? 'Stop sandbox' : 'Start sandbox' }}
        </button>
      </div>
    </header>

    <nav class="mail-nav row wrap fit-760" aria-label="Email Sandbox sections">
      <button
        type="button"
        class="btn"
        :aria-pressed="section === 'inbox'"
        :aria-label="stats?.unread ? `Inbox, ${stats.unread} unread` : 'Inbox'"
        title="Inbox"
        @click="changeSection('inbox')"
      >
        <AppIcon name="folder" :size="16" /><span class="bar-word">Inbox</span>
        <span v-if="stats?.unread" class="nav-count">{{ stats.unread }}</span>
      </button>
      <button
        type="button"
        class="btn"
        :aria-pressed="section === 'setup'"
        data-testid="mail-tab-setup"
        aria-label="Connection setup"
        title="Connection setup"
        @click="changeSection('setup')"
      >
        <AppIcon name="code" :size="16" /><span class="bar-word">Connection setup</span>
      </button>
      <button
        type="button"
        class="btn"
        :aria-pressed="section === 'simulate'"
        data-testid="mail-tab-simulate"
        aria-label="Failure simulation"
        title="Failure simulation"
        @click="changeSection('simulate')"
      >
        <AppIcon name="warning" :size="16" /><span class="bar-word">Failure simulation</span>
      </button>
      <button
        type="button"
        class="btn"
        :aria-pressed="section === 'activity'"
        data-testid="mail-tab-activity"
        aria-label="Activity and storage"
        title="Activity and storage"
        @click="changeSection('activity')"
      >
        <AppIcon name="history" :size="16" /><span class="bar-word">Activity and storage</span>
      </button>
    </nav>

    <p v-if="message" class="note mail-note" role="status">{{ message }}</p>
    <p v-if="error" class="note warn mail-note" role="alert">{{ error }}</p>
    <div v-if="status?.smtpError || status?.apiError || status?.suggestions.length" class="note warn mail-conflict" role="alert">
      <AppIcon name="warning" :size="18" />
      <div>
        <strong v-if="status.smtpError">{{ status.smtpError }}</strong>
        <strong v-if="status.apiError">{{ status.apiError }}</strong>
        <ul v-if="status.suggestions.length">
          <li v-for="(s, i) in status.suggestions" :key="i">{{ s }}</li>
        </ul>
      </div>
    </div>

    <!-- INBOX -->
    <section v-if="section === 'inbox'" class="inbox-section" aria-label="Captured email inbox">
      <div class="mail-toolbar stack">
        <div class="row wrap mail-tools fit-760">
          <label class="sr" for="mail-search">Search emails</label>
          <input
            id="mail-search"
            v-model="query.search"
            class="input grow"
            type="search"
            placeholder="Search emails"
            @keydown.enter="loadInbox()"
          />
          <button type="button" class="btn" aria-label="Search" title="Search" @click="loadInbox()">
            <AppIcon name="search" :size="16" />
          </button>
          <button
            type="button"
            class="btn"
            aria-label="Unread"
            title="Unread"
            :aria-pressed="query.unreadOnly"
            @click="((query.unreadOnly = !query.unreadOnly), loadInbox())"
          >
            <AppIcon name="mail" :size="16" /><span class="bar-word">Unread</span>
          </button>
          <button
            type="button"
            class="btn"
            aria-label="Starred"
            title="Starred"
            :aria-pressed="query.starredOnly"
            @click="((query.starredOnly = !query.starredOnly), loadInbox())"
          >
            <AppIcon name="star" :size="16" /><span class="bar-word">Starred</span>
          </button>
          <span class="tools-spacer" />
          <button type="button" class="btn" aria-label="Import" title="Import" @click="importMessages">
            <AppIcon name="open" :size="16" /><span class="bar-word">Import</span>
          </button>
          <button type="button" class="btn" aria-label="Export" title="Export" :disabled="!messages.length" @click="exportMbox">
            <AppIcon name="save" :size="16" /><span class="bar-word">Export</span>
          </button>
          <button
            type="button"
            class="btn danger"
            :disabled="!messages.length"
            aria-label="Clear"
            title="Clear"
            data-testid="mail-clear-inbox"
            @click="askClearInbox"
          >
            <AppIcon name="trash" :size="16" /><span class="bar-word">Clear</span>
          </button>
        </div>
        <div v-if="selectedIds.length" class="row wrap bulk-row" role="region" aria-label="Selected messages">
          <strong>{{ selectedIds.length }} selected</strong>
          <button type="button" class="btn" @click="setFlags(selectedIds, { read: true })">Mark read</button>
          <button type="button" class="btn" @click="setFlags(selectedIds, { read: false })">Mark unread</button>
          <button type="button" class="btn" @click="setFlags(selectedIds, { starred: true })">Star</button>
          <button type="button" class="btn" @click="setFlags(selectedIds, { starred: false })">Unstar</button>
          <button type="button" class="btn" :disabled="selectedIds.length !== 2" @click="compareSelected">Compare two</button>
          <button type="button" class="btn danger" @click="askDeleteMessages([...selectedIds])">
            <AppIcon name="trash" :size="15" />Delete
          </button>
        </div>
      </div>

      <div v-if="comparison" class="comparison-card" role="region" aria-label="Message comparison" tabindex="0">
        <div class="row">
          <strong>Comparing #{{ comparison.left }} and #{{ comparison.right }}</strong>
          <button type="button" class="link" @click="comparison = null">Close</button>
        </div>
        <table class="mail-table">
          <thead>
            <tr>
              <th>Field</th>
              <th>Left</th>
              <th>Right</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="d in comparison.differences" :key="d.field" :class="{ changed: d.changed }">
              <td>{{ d.field }}</td>
              <td>
                <pre class="cell-pre">{{ d.left || '—' }}</pre>
              </td>
              <td>
                <pre class="cell-pre">{{ d.right || '—' }}</pre>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <div v-if="!project" class="empty-state">Loading…</div>
      <div v-else class="inbox-layout">
        <div ref="mailList" class="mail-list" role="region" tabindex="0" aria-label="Email list">
          <div v-if="!messages.length" class="empty-state">
            <p>No captured emails yet.</p>
            <p class="hint">
              Start the sandbox, connect your app with the Connection setup examples, or press Send sample email.
            </p>
          </div>
          <template v-for="group in threadGroups" :key="group.key">
            <div v-if="group.messages.length > 1" class="thread-head">
              <AppIcon name="layers" :size="14" />{{ group.messages.length }} in conversation
            </div>
            <article
              v-for="m in group.messages"
              :key="m.id"
              class="mail-row"
              :class="{ active: selectedId === m.id, unread: !m.read, child: group.messages.length > 1 }"
            >
              <input
                type="checkbox"
                :checked="selectedIds.includes(m.id)"
                :aria-label="`Select ${messageLabel(m)}`"
                @change="toggleSelected(m.id)"
              />
              <button
                type="button"
                class="icon-btn star-btn"
                :aria-label="`Star ${messageLabel(m)}`"
                :aria-pressed="m.starred"
                @click="toggleStar(m)"
              >
                <AppIcon name="star" :size="16" />
              </button>
              <button
                type="button"
                class="mail-row-main"
                :aria-current="selectedId === m.id ? 'true' : undefined"
                :aria-label="`Open ${messageLabel(m)}. ${m.read ? 'Read' : 'Unread'}`"
                @click="openMessage(m.id)"
              >
                <span class="row">
                  <span v-if="!m.read" class="unread-dot" aria-hidden="true" />
                  <strong class="clip from">{{ m.fromName || m.fromAddress || '(no sender)' }}</strong>
                  <span class="date muted">{{ new Date(m.receivedAt).toLocaleString() }}</span>
                </span>
                <span class="subject clip">{{ m.subject || '(No subject)' }}</span>
                <span class="muted clip preview-text">{{ m.preview || 'No visible text' }}</span>
                <span class="row wrap meta-line">
                  <span v-if="m.hasAttachments" class="tag"><AppIcon name="page" :size="11" />{{ m.attachmentCount }}</span>
                  <span v-if="m.duplicateOf" class="tag warn">Repeated</span>
                  <span v-if="m.validationCount" class="tag warn"
                    >{{ m.validationCount }} check{{ m.validationCount === 1 ? '' : 's' }}</span
                  >
                  <span v-for="t in m.tags" :key="t" class="tag">{{ t }}</span>
                  <span v-if="m.envelopeTo.length > 1" class="tag">{{ m.envelopeTo.length }} recipients</span>
                </span>
              </button>
            </article>
          </template>
          <div v-if="messages.length" class="row list-foot">
            <label class="check-row"
              ><input type="checkbox" :checked="allChosen" @change="toggleAll" /><span>Select all</span></label
            >
            <span class="muted"
              >{{ page?.total }} total · {{ page?.conversations }} conversation{{ page?.conversations === 1 ? '' : 's' }}</span
            >
          </div>
          <div v-if="page && messages.length < page.total" class="row list-foot">
            <button type="button" class="btn" @click="loadMoreMessages">Show more emails</button>
            <span class="muted">Showing {{ messages.length }} of {{ page.total }}</span>
          </div>
        </div>

        <div class="message-detail" role="region" tabindex="0" aria-label="Selected email">
          <div v-if="!detail" class="empty-state">
            <p>Select an email to inspect it.</p>
            <p class="hint">
              Nothing is opened or sent away. Links and attachments stay local until you choose to copy or save them.
            </p>
          </div>
          <template v-else>
            <header class="detail-head stack">
              <div class="row wrap">
                <h3 class="detail-subject">{{ detail.message.subject || '(No subject)' }}</h3>
                <button type="button" class="btn" @click="toggleStar(detail.message)">
                  {{ detail.message.starred ? 'Unstar' : 'Star' }}
                </button>
                <button type="button" class="btn" @click="saveMessage"><AppIcon name="save" :size="15" />Save EML…</button>
                <button type="button" class="btn danger" @click="askDeleteMessages([detail.message.id])">
                  <AppIcon name="trash" :size="15" />Delete
                </button>
              </div>
              <div class="detail-meta">
                <div>
                  <strong>From:</strong>
                  <button type="button" class="link" @click="copy(detail.message.fromAddress, 'sender')">
                    {{
                      detail.message.fromName
                        ? `${detail.message.fromName} <${detail.message.fromAddress}>`
                        : detail.message.fromAddress || '—'
                    }}
                  </button>
                </div>
                <div>
                  <strong>To:</strong>
                  <button type="button" class="link" @click="copy(detail.message.to.join(', '), 'recipients')">
                    {{ detail.message.to.join(', ') || '—' }}
                  </button>
                </div>
                <div v-if="detail.message.cc.length"><strong>CC:</strong> {{ detail.message.cc.join(', ') }}</div>
                <div v-if="detail.message.bcc.length"><strong>BCC:</strong> {{ detail.message.bcc.join(', ') }}</div>
                <div v-if="detail.message.replyTo.length"><strong>Reply-To:</strong> {{ detail.message.replyTo.join(', ') }}</div>
                <div>
                  <strong>Received:</strong> {{ new Date(detail.message.receivedAt).toLocaleString() }} ·
                  {{ bytes(detail.message.size) }} · {{ detail.message.encoding }}
                </div>
              </div>
              <div class="row wrap">
                <label class="field-inline">
                  <span class="label">Tag</span>
                  <input
                    v-model="detailTag"
                    class="input compact-input"
                    type="text"
                    placeholder="Add tag"
                    @keydown.enter="detailTag.trim() && setFlags([detail!.message.id], { addTag: detailTag.trim() })"
                  />
                </label>
                <button
                  type="button"
                  class="btn"
                  :disabled="!detailTag.trim()"
                  @click="setFlags([detail!.message.id], { addTag: detailTag.trim() })"
                >
                  Add tag
                </button>
                <button
                  v-for="t in detail.message.tags"
                  :key="t"
                  type="button"
                  class="tag clickable"
                  @click="setFlags([detail!.message.id], { removeTag: t })"
                >
                  {{ t }} ×
                </button>
              </div>
            </header>

            <nav class="row wrap detail-tabs" role="tablist" aria-label="Email inspection views">
              <button
                v-for="t in [
                  ['preview', 'Preview'],
                  ['text', 'Plain text'],
                  ['html', 'HTML source'],
                  ['headers', 'Headers'],
                  ['raw', 'Raw source'],
                  ['attachments', `Attachments (${detail.attachments.length})`],
                  ['links', `Links (${detail.links.length})`],
                  ['checks', `Checks (${detail.validation.length})`],
                  ['tools', 'Developer tools'],
                ]"
                :key="String(t[0])"
                type="button"
                class="btn pill"
                role="tab"
                :aria-selected="detailTab === t[0]"
                :data-testid="`mail-detail-tab-${t[0]}`"
                @click="detailTab = t[0] as typeof detailTab"
              >
                {{ t[1] }}
              </button>
            </nav>

            <div class="detail-body scroll" role="region" aria-label="Email content" tabindex="0">
              <template v-if="detailTab === 'preview'">
                <div class="row wrap preview-controls">
                  <div class="row wrap" role="group" aria-label="Preview width">
                    <button
                      v-for="d in emailDevices"
                      :key="d.id"
                      type="button"
                      class="btn pill"
                      :aria-pressed="previewWidth === d.width"
                      @click="useDevice(d.width)"
                    >
                      {{ d.label }} {{ d.width }}
                    </button>
                    <label class="field-inline">
                      <span class="label">Custom px</span>
                      <input v-model.number="previewWidth" class="input width-input" type="number" min="200" max="2000" />
                    </label>
                    <span v-if="isCustomWidth()" class="tag">Custom width</span>
                  </div>
                  <label class="check-row"> <input v-model="previewDark" type="checkbox" /><span>Dark appearance</span> </label>
                  <label class="check-row">
                    <input v-model="previewImages" type="checkbox" data-testid="mail-show-images" /><span
                      >Show embedded images</span
                    >
                  </label>
                  <label class="check-row">
                    <input v-model="compareWidths" type="checkbox" data-testid="mail-compare-widths" /><span
                      >Compare two widths</span
                    >
                  </label>
                  <label class="field-inline">
                    <span class="label">Zoom</span>
                    <input v-model.number="previewZoom" type="range" min="50" max="150" step="10" aria-label="Preview zoom" />
                    <span>{{ previewZoom }}%</span>
                  </label>
                  <label v-if="compareWidths" class="field-inline">
                    <span class="label">Second width</span>
                    <input v-model.number="compareWidth" class="input width-input" type="number" min="200" max="2000" />
                  </label>
                </div>
                <p class="hint">
                  Local responsive preview only. Remote images and tracking pixels stay blocked; a light/dark switch is not an
                  email-client compatibility test.
                </p>
                <div v-if="!compareWidths" class="preview-scroll" role="region" aria-label="Rendered email" tabindex="0">
                  <div class="preview-stage" :style="{ width: Math.max(1, (previewPx * previewZoom) / 100) + 'px' }">
                    <iframe
                      class="mail-frame"
                      data-testid="mail-preview-frame"
                      title="Email HTML preview"
                      sandbox=""
                      :style="{ width: previewPx + 'px', transform: `scale(${previewZoom / 100})` }"
                      :srcdoc="previewDoc"
                    />
                  </div>
                </div>
                <div v-else class="preview-compare" role="region" aria-label="Email preview widths" tabindex="0">
                  <div v-for="w in [previewPx, comparePx]" :key="w" class="compare-column">
                    <strong>{{ w }} px</strong>
                    <div class="preview-stage" :style="{ width: Math.max(1, (w * previewZoom) / 100) + 'px' }">
                      <iframe
                        class="mail-frame"
                        title="Email HTML preview comparison"
                        sandbox=""
                        :style="{ width: w + 'px', transform: `scale(${previewZoom / 100})` }"
                        :srcdoc="previewDoc"
                      />
                    </div>
                  </div>
                </div>
              </template>
              <pre v-else-if="detailTab === 'text'" class="code-card selectable" data-testid="mail-plain-text">{{
                detail.text || 'No plain-text part.'
              }}</pre>
              <pre v-else-if="detailTab === 'html'" class="code-card selectable">{{ detail.html || 'No HTML part.' }}</pre>
              <template v-else-if="detailTab === 'headers'">
                <div class="info-grid">
                  <div>
                    <span class="label">Message ID</span><code>{{ detail.message.messageId || '—' }}</code>
                  </div>
                  <div>
                    <span class="label">Reply-To</span><span>{{ detail.message.replyTo.join(', ') || '—' }}</span>
                  </div>
                  <div>
                    <span class="label">Envelope From</span><span>{{ detail.envelope.from || '—' }}</span>
                  </div>
                  <div>
                    <span class="label">Envelope To</span><span>{{ detail.envelope.to.join(', ') || '—' }}</span>
                  </div>
                  <div>
                    <span class="label">HELO / Client</span
                    ><span>{{ detail.envelope.helo || '—' }} · {{ detail.envelope.remoteAddr || 'local' }}</span>
                  </div>
                  <div>
                    <span class="label">SMTP Auth</span><span>{{ detail.envelope.authUser || 'Not authenticated' }}</span>
                  </div>
                  <div>
                    <span class="label">SMTP Received</span
                    ><span>{{ new Date(detail.envelope.receivedAt).toLocaleString() }}</span>
                  </div>
                  <div>
                    <span class="label">Encoding</span><span>{{ detail.message.encoding }}</span>
                  </div>
                  <div>
                    <span class="label">Size</span><span>{{ bytes(detail.message.size) }}</span>
                  </div>
                  <div>
                    <span class="label">TLS</span><span>{{ detail.envelope.tls ? 'Yes' : 'No (local plain SMTP)' }}</span>
                  </div>
                </div>
                <table class="mail-table">
                  <thead>
                    <tr>
                      <th>Name</th>
                      <th>Value</th>
                      <th></th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr v-for="(h, i) in detail.headers" :key="`${h.name}-${i}`">
                      <td>{{ h.name }}</td>
                      <td class="wrap-cell">{{ h.value }}</td>
                      <td><button type="button" class="link" @click="copy(h.value, h.name)">Copy</button></td>
                    </tr>
                  </tbody>
                </table>
              </template>
              <pre v-else-if="detailTab === 'raw'" class="code-card selectable">{{ detail.raw }}</pre>
              <template v-else-if="detailTab === 'attachments'">
                <p v-if="!detail.attachments.length" class="muted">This email has no attachments.</p>
                <div v-for="a in detail.attachments" :key="a.index" class="attachment-row">
                  <img v-if="a.dataUrl" :src="a.dataUrl" :alt="a.filename" class="attachment-thumb" />
                  <div v-else class="attachment-icon"><AppIcon name="page" :size="22" /></div>
                  <div class="grow">
                    <strong>{{ a.filename }}</strong>
                    <div class="hint">
                      {{ a.contentType }} · {{ bytes(a.size) }} · {{ a.inline ? 'Embedded image' : 'Attachment' }}
                      <template v-if="a.contentId"> · cid:{{ a.contentId }}</template>
                    </div>
                  </div>
                  <button type="button" class="btn" @click="saveAttachment(a)"><AppIcon name="save" :size="15" />Save…</button>
                </div>
              </template>
              <template v-else-if="detailTab === 'links'">
                <p class="hint">Nothing opens automatically. Copy a link only when you choose to.</p>
                <p v-if="!detail.links.length" class="muted">No links found.</p>
                <table v-else class="mail-table">
                  <thead>
                    <tr>
                      <th>Link</th>
                      <th>What it is</th>
                      <th></th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr v-for="(l, i) in detail.links" :key="i">
                      <td class="wrap-cell">
                        <code>{{ l.url }}</code>
                        <div v-if="l.text" class="hint">{{ l.text }}</div>
                      </td>
                      <td>
                        <span class="tag" :class="{ warn: l.local || !l.valid }">{{ l.note }}</span>
                        <div class="hint">{{ l.kind }} · {{ l.secure ? 'HTTPS' : 'Not HTTPS' }}</div>
                      </td>
                      <td><button type="button" class="link" @click="copy(l.url, 'link')">Copy</button></td>
                    </tr>
                  </tbody>
                </table>
              </template>
              <template v-else-if="detailTab === 'checks'">
                <p v-if="!detail.validation.length" class="note">No warnings found by the local checks.</p>
                <div v-for="(v, i) in detail.validation" :key="`${v.code}-${i}`" class="check-card" :class="v.severity">
                  <strong>{{ v.title }}</strong>
                  <p>{{ v.next }}</p>
                  <code>{{ v.code }} · {{ v.severity }}</code>
                </div>
              </template>
              <template v-else>
                <div class="tool-section">
                  <h4>Verification codes and OTPs</h4>
                  <p v-if="!detail.verificationCodes.length" class="hint">No verification codes found.</p>
                  <div v-for="c in detail.verificationCodes" :key="c" class="row">
                    <code class="code-pill">{{ c }}</code>
                    <button type="button" class="btn" @click="copy(c, 'verification code')">Copy code</button>
                  </div>
                </div>
                <div class="tool-section">
                  <h4>Password-reset links</h4>
                  <p v-if="!detail.resetLinks.length" class="hint">No reset links found.</p>
                  <div v-for="l in detail.resetLinks" :key="l" class="row wrap">
                    <code class="wrap-cell">{{ l }}</code>
                    <button type="button" class="btn" @click="copy(l, 'reset link')">Copy</button>
                  </div>
                </div>
                <div class="tool-section">
                  <h4>Account activation links</h4>
                  <p v-if="!detail.activationLinks.length" class="hint">No activation links found.</p>
                  <div v-for="l in detail.activationLinks" :key="l" class="row wrap">
                    <code class="wrap-cell">{{ l }}</code>
                    <button type="button" class="btn" @click="copy(l, 'activation link')">Copy</button>
                  </div>
                </div>
                <div class="tool-section row wrap">
                  <button type="button" class="btn" @click="copy(detail.text, 'plain-text content')">Copy text content</button>
                  <button type="button" class="btn" @click="copy(detail.html, 'HTML content')">Copy HTML content</button>
                  <button type="button" class="btn" @click="copy(detail.message.subject, 'subject')">Copy subject</button>
                  <button type="button" class="btn" @click="copy(detail.message.fromAddress, 'sender')">Copy sender</button>
                  <button type="button" class="btn" @click="copy(detail.message.to.join(', '), 'recipients')">
                    Copy recipients
                  </button>
                  <button type="button" class="btn" @click="saveMessage"><AppIcon name="save" :size="15" />Download EML…</button>
                </div>
                <p class="hint">
                  Delivery timestamp: {{ new Date(detail.message.receivedAt).toLocaleString() }} · captured locally, never
                  delivered.
                </p>
              </template>
            </div>
          </template>
        </div>
      </div>
    </section>

    <!-- CONNECTION SETUP -->
    <section v-else-if="section === 'setup'" class="panel-section scroll" aria-label="Connection setup">
      <div v-if="!editing" class="empty-state">Loading…</div>
      <template v-else>
        <div class="card stack">
          <div class="row wrap">
            <h3>{{ project?.id === 'default' ? 'Default project' : 'Project setup' }}</h3>
            <span class="hint">Ready to receive local email. Change only what you need.</span>
          </div>
          <div class="form-grid essentials">
            <label v-if="project?.id !== 'default'" class="field"
              ><span class="label">Project name</span><input v-model="editing.name" class="input" type="text" @input="markDirty"
            /></label>
            <label class="field"
              ><span class="label">SMTP host</span><input v-model="editing.smtpHost" class="input" type="text" @input="markDirty"
            /></label>
            <label class="field"
              ><span class="label">SMTP port</span
              ><input v-model.number="editing.smtpPort" class="input" type="number" min="1" max="65535" @input="markDirty"
            /></label>
          </div>
          <div class="row wrap">
            <label class="check-row"
              ><input v-model="editing.authRequired" type="checkbox" @change="markDirty" /><span
                >Require SMTP authentication</span
              ></label
            >
          </div>
          <div v-if="editing.authRequired" class="form-grid">
            <label class="field"
              ><span class="label">SMTP username</span
              ><input v-model="editing.smtpUser" class="input" type="text" autocomplete="off" @input="markDirty"
            /></label>
            <label class="field"
              ><span class="label">SMTP password</span
              ><input v-model="editing.smtpPassword" class="input" type="password" autocomplete="new-password" @input="markDirty"
            /></label>
          </div>
          <div class="row wrap">
            <button
              type="button"
              class="btn primary"
              :disabled="busy || !dirty"
              data-testid="mail-save-project"
              @click="saveProject"
            >
              Save changes
            </button>
            <button type="button" class="btn" :disabled="busy || !project" @click="testConnection">Test connection</button>
            <button type="button" class="btn" :disabled="busy || !project" data-testid="mail-send-sample" @click="sendSample">
              Send sample email
            </button>
            <button
              type="button"
              class="btn quiet"
              :disabled="busy || !dirty"
              @click="((dirty = false), (editing = project ? JSON.parse(JSON.stringify(project)) : null))"
            >
              Discard
            </button>
          </div>
          <div class="row wrap">
            <label class="label" for="mail-sample-to">Sample to</label>
            <input id="mail-sample-to" v-model="sampleTo" class="input compact-input" type="email" />
          </div>
          <div v-if="testResult" class="note" :class="{ warn: !testResult.ok }" role="status">
            <div>
              <strong>{{ testResult.ok ? 'Connection OK' : 'Connection failed' }}</strong>
              <p>{{ testResult.message }}</p>
              <ul>
                <li v-for="(s, i) in testResult.steps" :key="i">{{ s }}</li>
              </ul>
            </div>
          </div>
          <p class="hint">Nothing is ever forwarded to real recipients. Loopback host is safest.</p>

          <details class="advanced-settings">
            <summary>Advanced settings</summary>
            <div class="stack advanced-body">
              <div class="form-grid">
                <label class="field"
                  ><span class="label">Identification colour</span
                  ><input v-model="editing.color" class="input" type="color" @input="markDirty"
                /></label>
                <label class="field"
                  ><span class="label">Local API host</span
                  ><input v-model="editing.apiHost" class="input" type="text" @input="markDirty"
                /></label>
                <label class="field"
                  ><span class="label">Local API port</span
                  ><input v-model.number="editing.apiPort" class="input" type="number" min="1" max="65535" @input="markDirty"
                /></label>
                <label class="field"
                  ><span class="label">Keep emails for (days, 0 = forever)</span
                  ><input
                    v-model.number="editing.retentionDays"
                    class="input"
                    type="number"
                    min="0"
                    max="3650"
                    @input="markDirty"
                /></label>
                <label class="field"
                  ><span class="label">Keep at most (0 = unlimited)</span
                  ><input
                    v-model.number="editing.maxMessages"
                    class="input"
                    type="number"
                    min="0"
                    max="1000000"
                    @input="markDirty"
                /></label>
              </div>
              <div class="row wrap">
                <label class="check-row"
                  ><input v-model="editing.autoStart" type="checkbox" @change="markDirty" /><span
                    >Start automatically with QuireHut</span
                  ></label
                >
                <label class="check-row"
                  ><input v-model="editing.notifications" type="checkbox" @change="enableNotifications" /><span
                    >Desktop notification for new email</span
                  ></label
                >
              </div>
              <h4>Routing and tags</h4>
              <p class="hint">Optional rules add a tag when recipient or subject matches.</p>
              <div v-for="(r, i) in editing.routingRules" :key="r.id" class="rule-row wrap">
                <input
                  v-model="r.matchRecipient"
                  class="input"
                  placeholder="Recipient contains"
                  aria-label="Recipient match"
                  @input="markDirty"
                />
                <input
                  v-model="r.matchSubject"
                  class="input"
                  placeholder="Subject contains"
                  aria-label="Subject match"
                  @input="markDirty"
                />
                <input v-model="r.tag" class="input" placeholder="Tag" aria-label="Tag" @input="markDirty" />
                <button
                  type="button"
                  class="icon-btn"
                  :aria-label="`Remove routing rule ${i + 1}`"
                  @click="
                    editing.routingRules.splice(i, 1);
                    markDirty();
                  "
                >
                  <AppIcon name="trash" :size="15" />
                </button>
              </div>
              <button type="button" class="btn" @click="addRoutingRule">
                <AppIcon name="plus" :size="15" />Add routing rule
              </button>
              <h4>Projects</h4>
              <div class="row wrap">
                <input
                  v-model="newProjectName"
                  class="input compact-input"
                  type="text"
                  placeholder="New project name"
                  aria-label="New project name"
                />
                <input v-model="newProjectColor" class="input color-input" type="color" aria-label="New project colour" />
                <button type="button" class="btn" @click="createProject"><AppIcon name="plus" :size="15" />Add project</button>
                <button type="button" class="btn danger" @click="askDeleteProject">Delete project</button>
              </div>
            </div>
          </details>
        </div>

        <div class="card stack">
          <div class="row wrap">
            <h3>Connect your application</h3>
            <span class="hint">Generated from the settings above.</span>
          </div>
          <div class="row wrap example-picker">
            <label class="label" for="mail-example">Setup for</label>
            <select id="mail-example" v-model="selectedExample" class="select">
              <option v-for="ex in allExamples" :key="ex.id" :value="ex.id">{{ ex.title }}</option>
            </select>
            <button type="button" class="btn" @click="copy(currentExample?.code ?? '', 'example')">Copy example</button>
          </div>
          <pre class="code-card selectable">{{ currentExample?.code }}</pre>
        </div>
      </template>
    </section>

    <!-- FAILURE SIMULATION -->
    <section v-else-if="section === 'simulate'" class="panel-section scroll" aria-label="Failure simulation">
      <div v-if="!editing" class="empty-state">Loading…</div>
      <template v-else>
        <div class="card stack">
          <div class="row wrap">
            <h3>Email failure simulation</h3>
            <button
              type="button"
              class="btn danger"
              :disabled="!project"
              data-testid="mail-disable-simulations"
              @click="disableSimulations"
            >
              Disable all simulations
            </button>
            <button type="button" class="btn primary" :disabled="busy || !dirty" @click="saveProject">Save rules</button>
          </div>
          <p class="hint">
            Rules apply only to this project's local SMTP listener. Leave match fields empty to apply to everyone. Use “after
            messages” to activate a rule later, and “fail times” to fail a chosen number of attempts before a retry succeeds.
            Delay applies to slow responses.
          </p>
          <div v-if="!editing.simulations.length" class="muted">
            No failure simulations configured. Normal capture mode is active.
          </div>
          <div v-for="(r, i) in editing.simulations" :key="r.id" class="sim-card stack">
            <div class="row wrap">
              <label class="check-row">
                <input v-model="r.enabled" type="checkbox" @change="markDirty" /><span>Enabled</span>
              </label>
              <select v-model="r.kind" class="select grow" aria-label="Failure scenario" @change="markDirty">
                <option v-for="k in simulationKinds" :key="k.value" :value="k.value">{{ k.label }}</option>
              </select>
              <button
                type="button"
                class="icon-btn"
                :aria-label="`Remove simulation ${i + 1}`"
                @click="
                  editing.simulations.splice(i, 1);
                  markDirty();
                "
              >
                <AppIcon name="trash" :size="16" />
              </button>
            </div>
            <div class="form-grid four">
              <label class="field"
                ><span class="label">Sender contains</span
                ><input v-model="r.matchSender" class="input" type="text" @input="markDirty"
              /></label>
              <label class="field"
                ><span class="label">Recipient contains</span
                ><input v-model="r.matchRecipient" class="input" type="text" @input="markDirty"
              /></label>
              <label class="field"
                ><span class="label">Subject contains</span
                ><input v-model="r.matchSubject" class="input" type="text" @input="markDirty"
              /></label>
              <label class="field">
                <span class="label">After messages</span>
                <input v-model.number="r.afterMessages" class="input" type="number" min="0" @input="markDirty" />
              </label>
              <label class="field">
                <span class="label">Fail times (empty = always)</span>
                <input v-model.number="r.failTimes" class="input" type="number" min="1" @input="markDirty" />
              </label>
              <label class="field">
                <span class="label">Delay ms</span>
                <input v-model.number="r.delayMs" class="input" type="number" min="0" max="60000" @input="markDirty" />
              </label>
            </div>
          </div>
          <div class="row wrap">
            <button type="button" class="btn" @click="addSimulation">
              <AppIcon name="plus" :size="15" />Add failure scenario
            </button>
          </div>
        </div>

        <div class="card stack">
          <h3>Attempt history</h3>
          <p v-if="!attempts.length" class="muted">No SMTP attempts yet.</p>
          <table v-else class="mail-table">
            <thead>
              <tr>
                <th>Time</th>
                <th>Sender → Recipients</th>
                <th>Subject</th>
                <th>Outcome</th>
                <th>Code</th>
                <th>Reason</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="a in attempts" :key="a.id">
                <td>{{ new Date(a.at).toLocaleString() }}</td>
                <td class="wrap-cell">{{ a.envelopeFrom || '—' }} → {{ a.recipients.join(', ') || '—' }}</td>
                <td class="wrap-cell">{{ a.subject || '—' }}</td>
                <td>
                  <span class="tag" :class="{ warn: a.outcome !== 'accepted' }">{{ a.outcome }}</span>
                </td>
                <td>{{ a.code || '—' }}</td>
                <td class="wrap-cell">{{ a.reason }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </template>
    </section>

    <!-- ACTIVITY AND STORAGE -->
    <section v-else class="panel-section scroll" aria-label="Activity and storage">
      <div class="stat-grid">
        <div class="stat-card">
          <span class="label">Total captured</span><strong>{{ overview?.totalMessages ?? 0 }}</strong>
        </div>
        <div class="stat-card">
          <span class="label">Received today</span><strong>{{ overview?.todayMessages ?? 0 }}</strong>
        </div>
        <div class="stat-card">
          <span class="label">Active projects</span><strong>{{ overview?.activeProjects ?? 0 }}</strong>
        </div>
        <div class="stat-card">
          <span class="label">Accepted attempts</span><strong>{{ overview?.acceptedAttempts ?? 0 }}</strong>
        </div>
        <div class="stat-card">
          <span class="label">Rejected attempts</span><strong>{{ overview?.rejectedAttempts ?? 0 }}</strong>
        </div>
        <div class="stat-card">
          <span class="label">Repeated messages</span><strong>{{ overview?.duplicates ?? 0 }}</strong>
        </div>
        <div class="stat-card">
          <span class="label">Storage used</span><strong>{{ bytes(overview?.storageBytes ?? 0) }}</strong>
        </div>
        <div class="stat-card">
          <span class="label">Project messages</span><strong>{{ stats?.totalMessages ?? 0 }}</strong>
        </div>
      </div>
      <div v-if="overview?.errors.length" class="note warn" role="alert">
        <div>
          <strong>Connection issues</strong>
          <ul>
            <li v-for="(e, i) in overview.errors" :key="i">{{ e }}</li>
          </ul>
        </div>
      </div>
      <div class="card stack">
        <h3>Recent activity</h3>
        <p v-if="!overview?.recentAttempts.length" class="muted">No attempts recorded yet.</p>
        <table v-else class="mail-table">
          <thead>
            <tr>
              <th>Time</th>
              <th>Project</th>
              <th>Sender → Recipients</th>
              <th>Subject</th>
              <th>Outcome</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="a in overview.recentAttempts" :key="a.id">
              <td>{{ new Date(a.at).toLocaleString() }}</td>
              <td>{{ projects.find((p) => p.project.id === a.projectId)?.project.name ?? a.projectId }}</td>
              <td class="wrap-cell">{{ a.envelopeFrom || '—' }} → {{ a.recipients.join(', ') || '—' }}</td>
              <td class="wrap-cell">{{ a.subject || '—' }}</td>
              <td>
                <span class="tag" :class="{ warn: a.outcome !== 'accepted' }">{{ a.outcome }} {{ a.code || '' }}</span>
                {{ a.reason }}
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <div class="card stack">
        <h3>Storage and troubleshooting</h3>
        <div v-if="project && stats" class="info-grid">
          <div>
            <span class="label">Project</span><span>{{ project.name }}</span>
          </div>
          <div>
            <span class="label">Retention</span
            ><span>{{ project.retentionDays ? `${project.retentionDays} days` : 'Keep forever' }}</span>
          </div>
          <div>
            <span class="label">Maximum messages</span><span>{{ project.maxMessages || 'Unlimited' }}</span>
          </div>
          <div>
            <span class="label">Message bytes</span><span>{{ bytes(stats.messageBytes) }}</span>
          </div>
          <div>
            <span class="label">Attachment bytes</span><span>{{ bytes(stats.attachmentBytes) }}</span>
          </div>
          <div>
            <span class="label">Processing errors</span><span>{{ stats.processingErrors }}</span>
          </div>
          <div>
            <span class="label">SMTP listener</span
            ><span>{{ status?.smtpRunning ? status.smtpAddress : status?.smtpError || 'Stopped' }}</span>
          </div>
          <div>
            <span class="label">Local API</span
            ><span>{{ status?.apiRunning ? status.apiAddress : status?.apiError || 'Stopped' }}</span>
          </div>
        </div>
        <ul class="trouble-list">
          <li>
            If another program uses port <code>1025</code> or <code>8025</code>, change the ports in Connection setup or stop that
            program.
          </li>
          <li>Apps inside Docker may need <code>host.docker.internal</code> instead of <code>127.0.0.1</code>.</li>
          <li>Captured emails stay in local SQLite under the QuireHut configuration folder and survive restarts.</li>
          <li>No captured message is ever forwarded to a real address.</li>
        </ul>
      </div>
    </section>

    <ModalDialog v-if="confirm" :title="confirm.title" @close="confirm = null">
      <p class="muted">{{ confirm.text }}</p>
      <div class="row dialog-actions">
        <button type="button" class="btn" @click="confirm = null">Cancel</button>
        <button type="button" class="btn danger" @click="(confirm && void confirm.run(), (confirm = null))">
          {{ confirm.label }}
        </button>
      </div>
    </ModalDialog>
  </div>
</template>

<style scoped>
.email-sandbox {
  display: flex;
  flex-direction: column;
  gap: 10px;
  height: 100%;
  min-height: 0;
  padding: 12px;
  overflow: hidden;
}
.wrap {
  flex-wrap: wrap;
}
.mail-top {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px 16px;
}
.project-pick {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.colour-dot {
  width: 12px;
  height: 12px;
  border-radius: 50%;
  flex: none;
  border: 1px solid var(--line);
}
.project-select {
  min-width: 180px;
  max-width: 280px;
}
.status-row {
  gap: 8px;
}
.status-pill {
  padding: 3px 9px;
  border-radius: 999px;
  background: var(--sunken);
  border: 1px solid var(--line);
  font-size: 12px;
  color: var(--muted);
}
.status-pill.on {
  background: var(--tint);
  color: var(--tint-ink);
  border-color: var(--action);
}
.status-pill.conflict {
  background: var(--warn-tint);
  color: var(--warn);
}
.connection-hint {
  flex-basis: 100%;
  margin: 0;
}
.mail-nav {
  gap: 6px;
  padding-bottom: 8px;
  border-bottom: 1px solid var(--line);
}
.nav-count {
  margin-left: 5px;
  padding: 0 6px;
  border-radius: 999px;
  background: var(--action);
  color: var(--on-action);
  font-size: 11px;
}
.mail-note,
.mail-conflict {
  margin: 0;
  white-space: pre-wrap;
}
.mail-conflict {
  display: flex;
  gap: 8px;
}
.mail-conflict ul,
.trouble-list {
  margin: 4px 0 0;
  padding-left: 18px;
}
.inbox-section {
  display: flex;
  flex-direction: column;
  gap: 10px;
  flex: 1 0 auto;
}
.mail-toolbar {
  gap: 8px;
}
.mail-tools {
  gap: 6px;
  align-items: center;
}
.tools-spacer {
  flex: 1 1 auto;
}
.advanced-settings {
  border-top: 1px solid var(--line);
  padding-top: 8px;
}
.advanced-settings summary {
  cursor: pointer;
  color: var(--muted);
  font-size: 13px;
  font-weight: 600;
}
.advanced-body {
  margin-top: 8px;
}
.card h4 {
  margin: 4px 0 0;
  font-size: 12.5px;
}
.example-picker {
  align-items: center;
}
.example-picker .select {
  flex: 1 1 200px;
  max-width: 320px;
}
.filters-row {
  gap: 8px 12px;
  align-items: center;
}
.field-inline {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12.5px;
}
.compact-input {
  width: 150px;
}
.width-input {
  width: 78px;
}
.color-input {
  width: 42px;
  padding: 2px;
}
.tag-filter,
.preview-controls,
.detail-tabs {
  gap: 6px;
}
.pill {
  min-height: 26px;
  padding: 0 9px;
  font-size: 12px;
}
[aria-pressed='true'],
[aria-selected='true'] {
  border-color: var(--action);
}
.inbox-layout {
  display: grid;
  grid-template-columns: minmax(280px, 370px) minmax(0, 1fr);
  gap: 10px;
  height: 260px;
  flex: 1 0 auto;
}
.mail-list,
.message-detail {
  min-height: 0;
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--panel);
}
.mail-list {
  padding: 6px;
}
.mail-row {
  display: flex;
  gap: 7px;
  align-items: flex-start;
  padding: 8px;
  border-radius: var(--r-s);
  border: 1px solid transparent;
}
.mail-row:hover {
  background: var(--sunken);
}
.mail-row.active {
  background: var(--tint);
  border-color: var(--action);
}
.mail-row.unread .subject,
.mail-row.unread .from {
  font-weight: 700;
}
.mail-row.child {
  margin-left: 14px;
}
.mail-row-main {
  border: 0;
  background: transparent;
  padding: 0;
  text-align: left;
  cursor: pointer;
  grid-template-columns: minmax(0, 1fr);
  min-width: 0;
  flex: 1;
  display: grid;
  gap: 2px;
}
.star-btn {
  border: 0;
  background: transparent;
  padding: 0;
  color: var(--muted);
}
.star-btn[aria-pressed='true'] {
  color: var(--warn);
}
.unread-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--action);
  flex: none;
  margin-top: 6px;
}
.date {
  margin-left: auto;
  font-size: 11px;
  white-space: nowrap;
}
.subject,
.preview-text,
.from {
  font-size: 13px;
}
.meta-line {
  gap: 4px;
  margin-top: 3px;
}
.tag {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--sunken);
  border: 1px solid var(--line);
  font-size: 11px;
  color: var(--muted);
}
.tag.warn,
.tag.conflict {
  background: var(--warn-tint);
  color: var(--warn);
}
.tag.clickable {
  cursor: pointer;
}
.thread-head {
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 6px 8px 2px;
  color: var(--muted);
  font-size: 11.5px;
}
.list-foot {
  justify-content: space-between;
  padding: 8px;
  font-size: 12px;
}
.bulk-row {
  gap: 6px;
  padding: 6px 8px;
  border-radius: var(--r-s);
  background: var(--tint);
}
.comparison-card,
.card,
.stat-card,
.check-card {
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--panel);
  padding: 10px;
}
.comparison-card {
  max-height: 220px;
  overflow: auto;
  display: grid;
  gap: 6px;
}
.empty-state {
  display: grid;
  place-items: center;
  align-content: center;
  gap: 6px;
  padding: 28px 14px;
  text-align: center;
  color: var(--muted);
  min-height: 160px;
}
.detail-head {
  padding: 12px;
  border-bottom: 1px solid var(--line);
}
.detail-subject {
  overflow-wrap: anywhere;
  margin: 0;
  flex: 1;
  min-width: 160px;
  font-size: 16px;
}
.detail-meta {
  display: grid;
  gap: 3px;
  font-size: 12.5px;
  overflow-wrap: anywhere;
}
.detail-tabs {
  padding: 8px 12px;
  border-bottom: 1px solid var(--line);
}
.detail-body {
  padding: 12px;
  display: grid;
  gap: 10px;
  align-content: start;
}
.preview-scroll,
.preview-compare {
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--sunken);
  padding: 10px;
}
.preview-compare {
  display: flex;
  gap: 14px;
  align-items: flex-start;
}
.compare-column {
  display: grid;
  gap: 5px;
  justify-items: start;
}
.preview-stage {
  overflow: hidden;
}
.mail-frame {
  display: block;
  height: 400px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: #fff;
  transform-origin: top left;
}
.code-card {
  margin: 0;
  padding: 10px;
  border-radius: var(--r-s);
  border: 1px solid var(--line);
  background: var(--sunken);
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  font-size: 12.5px;
  white-space: pre-wrap;
  word-break: break-word;
  overflow: auto;
}
.mail-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12.5px;
}
.mail-table th,
.mail-table td {
  text-align: left;
  padding: 6px 8px;
  border-bottom: 1px solid var(--line);
  vertical-align: top;
}
.mail-table tr.changed td {
  background: var(--warn-tint);
}
.cell-pre {
  margin: 0;
  white-space: pre-wrap;
  word-break: break-word;
  max-height: 160px;
  overflow: auto;
  font-size: 11.5px;
}
.wrap-cell {
  overflow-wrap: anywhere;
}
.info-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
  gap: 8px 14px;
  font-size: 12.5px;
}
.info-grid > div {
  display: grid;
  gap: 2px;
  min-width: 0;
}
.attachment-row {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
}
.attachment-thumb {
  width: 44px;
  height: 44px;
  object-fit: cover;
  border-radius: 6px;
  border: 1px solid var(--line);
}
.attachment-icon {
  width: 44px;
  height: 44px;
  display: grid;
  place-items: center;
  border-radius: 6px;
  background: var(--sunken);
}
.check-card {
  display: grid;
  gap: 4px;
}
.check-card p {
  margin: 0;
  color: var(--muted);
  font-size: 12.5px;
}
.check-card.warning {
  border-left: 3px solid var(--warn);
}
.check-card.error {
  border-left: 3px solid var(--danger);
}
.tool-section {
  display: grid;
  gap: 6px;
  padding-bottom: 10px;
  border-bottom: 1px solid var(--line);
}
.tool-section h4 {
  margin: 0;
  font-size: 13px;
}
.code-pill {
  padding: 3px 8px;
  border-radius: 6px;
  background: var(--sunken);
  border: 1px solid var(--line);
  font-size: 14px;
  letter-spacing: 0.06em;
}
.panel-section {
  display: grid;
  gap: 10px;
  align-content: start;
  min-height: 0;
  flex: 1;
  overflow: auto;
  padding-right: 2px;
}
.setup-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
  gap: 10px;
}
.card h3 {
  margin: 0;
  font-size: 14px;
}
.form-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(190px, 1fr));
  gap: 8px 10px;
}
.form-grid.four {
  grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
}
.field {
  display: grid;
  gap: 3px;
  min-width: 0;
}
.rule-row {
  display: flex;
  gap: 6px;
  align-items: center;
}
.rule-row .input {
  flex: 1 1 110px;
  min-width: 90px;
}
.provider-tabs {
  gap: 5px;
}
.code-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.stat-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(130px, 1fr));
  gap: 8px;
}
.stat-card {
  display: grid;
  gap: 4px;
}
.stat-card strong {
  font-size: 20px;
}
.sim-card {
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  padding: 8px;
  background: var(--sunken);
}
.dialog-actions {
  justify-content: flex-end;
  margin-top: 12px;
}
.sr {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip: rect(0 0 0 0);
  white-space: nowrap;
}
@media (max-width: 920px) {
  .inbox-layout {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(200px, 36%) minmax(0, 1fr);
    height: 510px;
  }
}
@media (max-width: 720px) {
  .email-sandbox {
    padding: 8px;
  }
  .compact-input {
    width: 120px;
  }
  .inbox-layout {
    grid-template-rows: minmax(180px, 34%) minmax(0, 1fr);
  }
  .preview-compare {
    flex-direction: column;
  }
}
</style>
