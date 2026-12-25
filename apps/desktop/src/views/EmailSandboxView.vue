<script setup lang="ts">
/** Local Email Sandbox: SMTP capture, inbox inspection, project setup, simulations and diagnostics. */
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import MailSpam from '@/components/MailSpam.vue';
import MailSupport from '@/components/MailSupport.vue';
import MailFrame from '@/components/MailFrame.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type { MailAttachment } from '@/bindings/MailAttachment';
import type { MailAttachmentPreview } from '@/bindings/MailAttachmentPreview';
import type { MailAttempt } from '@/bindings/MailAttempt';
import type { MailComparison } from '@/bindings/MailComparison';
import type { MailFailureKind } from '@/bindings/MailFailureKind';
import type { MailInboxPage } from '@/bindings/MailInboxPage';
import type { MailMessage } from '@/bindings/MailMessage';
import type { MailMessageDetail } from '@/bindings/MailMessageDetail';
import type { MailProject } from '@/bindings/MailProject';
import type { MailRetentionPreview } from '@/bindings/MailRetentionPreview';
import type { MailSendResult } from '@/bindings/MailSendResult';
import type { MailSimulationRule } from '@/bindings/MailSimulationRule';
import type { MailTestResult } from '@/bindings/MailTestResult';
import type { MailWorkspace } from '@/bindings/MailWorkspace';
import { asError, call } from '@/lib/bridge';
import { copyText } from '@/lib/clipboard';
import {
  emailApiExamples,
  emailCleanupExamples,
  emailConfigExamples,
  emailDevices,
  emailPreviewResult,
  linkAddress,
  formatApiUrl,
  formatHostPort,
} from '@/lib/emailSandbox';
import { analyseSpam, type SpamReport } from '@/lib/spam';
import { MAIL_FAMILIES, findFeatures, supportReport } from '@/lib/mailSupport';
import { bytes, explain } from '@/lib/format';
import { mailEvents, notify } from '@/lib/store';

type SectionId = 'inbox' | 'setup' | 'simulate' | 'activity';
type DetailTabId = 'preview' | 'text' | 'html' | 'headers' | 'raw' | 'checks' | 'spam' | 'tools';

const workspace = ref<MailWorkspace | null>(null);
const projectId = ref(localStorage.getItem('quirehut-mail-project') || 'default');
const section = ref<SectionId>('inbox');
const message = ref('');
const error = ref('');
const busy = ref(false);
const importReport = ref<string[]>([]);

const projects = computed(() => workspace.value?.projects ?? []);
const current = computed(() => projects.value.find((p) => p.project.id === projectId.value) ?? projects.value[0]);
const project = computed<MailProject | null>(() => current.value?.project ?? null);
const status = computed(() => current.value?.status ?? null);
const stats = computed(() => current.value?.stats ?? null);
const overview = computed(() => workspace.value?.overview ?? null);
const running = computed(() => !!(status.value?.smtpRunning || status.value?.apiRunning));
const activeSimulations = computed(
  () => stats.value?.activeSimulations ?? project.value?.simulations?.filter((s) => s.enabled).length ?? 0,
);

const smtpStatusLabel = computed(() => {
  if (!status.value) return 'SMTP: Loading';
  if (status.value.smtpRunning) return 'SMTP: Running';
  if (status.value.smtpError) return 'SMTP: Error';
  return 'SMTP: Stopped';
});
const smtpStatusTitle = computed(() =>
  status.value?.smtpRunning ? `SMTP: Running (${status.value.smtpAddress})` : smtpStatusLabel.value,
);
const apiStatusLabel = computed(() => {
  if (!status.value) return 'API: Loading';
  if (!status.value.apiEnabled) return 'API: Disabled';
  if (status.value.apiRunning) return 'API: Running';
  if (status.value.apiError) return 'API: Error';
  return 'API: Stopped';
});
const apiStatusTitle = computed(() =>
  status.value?.apiRunning ? `API: Running (${status.value.apiAddress})` : apiStatusLabel.value,
);
const overallStatusLabel = computed(() => {
  if (!status.value) return 'Loading';
  if (status.value.smtpRunning && (!status.value.apiEnabled || status.value.apiRunning)) return 'Running';
  if (status.value.smtpRunning) return 'SMTP only';
  if (status.value.apiRunning) return 'API only';
  if (status.value.smtpError || status.value.apiError) return 'Listener error';
  return 'Stopped';
});

function redactForUi(input: string): string {
  return input
    .replace(/(https?:\/\/[^\s?]+)\?[^\s]*(?:token|code|key|sig|password|secret|otp)=[^\s&]*/gi, '$1?[redacted]')
    .replace(/\b((?:password|passwd|pwd|api[_-]?key|secret[_-]?key|access[_-]?token)\s*[:=]\s*)\S+/gi, '$1[redacted]')
    .replace(/\b(bearer\s+)[A-Za-z0-9._~+/=-]{8,}/gi, '$1[redacted]')
    .replace(/\bsk_(?:live|test)_[A-Za-z0-9]{8,}/g, '[redacted-key]');
}

function flash(text: string) {
  message.value = text;
  error.value = '';
}
// A confirmation leaves by itself. An error stays until the next step.
let messageTimer = 0;
watch(message, (text) => {
  window.clearTimeout(messageTimer);
  if (text) messageTimer = window.setTimeout(() => (message.value = ''), 6000);
});
function fail(e: unknown) {
  const x = explain(asError(e));
  error.value = `${x.title}. ${x.next}`;
  message.value = '';
}

// Request-identity counters to prevent stale async responses from mutating another project or view.
let workspaceSeq = 0;
let inboxSeq = 0;
let detailSeq = 0;
let inlineSeq = 0;
let attemptsSeq = 0;
let compareSeq = 0;
let attachmentSeq = 0;
let retentionSeq = 0;
let unmounted = false;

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
  scheduleRetentionPreview();
}
function discardDraft() {
  if (!project.value) return;
  editing.value = JSON.parse(JSON.stringify(project.value));
  dirty.value = false;
  retentionPreview.value = null;
  flash('Discarded unsaved changes.');
}

async function refreshWorkspace() {
  const seq = ++workspaceSeq;
  try {
    const ws = await call('mailWorkspace');
    if (unmounted || seq !== workspaceSeq) return;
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
    if (!unmounted && seq === workspaceSeq) fail(e);
  }
}

const pendingProjectSwitch = ref<string | null>(null);
function requestSwitchProject(id: string) {
  if (id === projectId.value) return;
  if (dirty.value) {
    pendingProjectSwitch.value = id;
    return;
  }
  void switchProject(id);
}
async function resolvePendingSwitch(action: 'save' | 'discard' | 'cancel') {
  const target = pendingProjectSwitch.value;
  pendingProjectSwitch.value = null;
  if (!target || action === 'cancel') return;
  if (action === 'save') {
    const ok = await saveProject();
    if (!ok) return;
  }
  await switchProject(target);
}

function clearProjectViewState() {
  // Invalidate every in-flight request synchronously before switching projects.
  inboxSeq += 1;
  detailSeq += 1;
  inlineSeq += 1;
  attemptsSeq += 1;
  compareSeq += 1;
  attachmentSeq += 1;
  retentionSeq += 1;

  page.value = null;
  selectedId.value = null;
  selectedIds.value = [];
  detail.value = null;
  comparison.value = null;
  attempts.value = [];
  inlineImagesMap.value = new Map();
  inlineBlockedReasons.value = new Map();
  previewImages.value = false;
  testResult.value = null;
  apiTestResult.value = null;
  sampleResult.value = null;
  retentionPreview.value = null;
  importReport.value = [];
  newMessagesCount.value = 0;
  mobileShowReader.value = false;
  closeAttachmentPreview();
}

async function switchProject(id: string) {
  clearProjectViewState();
  projectId.value = id;
  localStorage.setItem('quirehut-mail-project', id);
  editingFor = '';
  dirty.value = false;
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
    flash(running.value ? 'Email Sandbox started on loopback only.' : 'Email Sandbox stopped.');
  } catch (e) {
    fail(e);
  } finally {
    busy.value = false;
  }
}

async function toggleSmtp() {
  if (!project.value) return;
  busy.value = true;
  try {
    if (status.value?.smtpRunning) await call('mailStopSmtp', { project: project.value.id });
    else await call('mailStartSmtp', { project: project.value.id });
    await refreshWorkspace();
    flash(status.value?.smtpRunning ? 'SMTP listener started.' : 'SMTP listener stopped.');
  } catch (e) {
    fail(e);
  } finally {
    busy.value = false;
  }
}

async function toggleApi() {
  if (!project.value) return;
  busy.value = true;
  try {
    if (status.value?.apiRunning) await call('mailStopApi', { project: project.value.id });
    else await call('mailStartApi', { project: project.value.id });
    await refreshWorkspace();
    flash(status.value?.apiRunning ? 'Local API started.' : 'Local API stopped.');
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
  p.maxBytes = Math.max(0, Number(p.maxBytes) || 0);
  p.maxAttempts = Math.max(0, Number(p.maxAttempts) || 0);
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
      // Clear disallowed match filters on AUTH-stage failures so rules stay valid.
      ...(r.kind === 'authenticationFailure' ? { matchSubject: '', matchRecipient: '' } : {}),
    };
  });
  return p;
}

async function saveProject(): Promise<boolean> {
  if (!editing.value) return false;
  busy.value = true;
  try {
    await call('mailUpdateProject', { project: normalizedProject(editing.value) });
    dirty.value = false;
    retentionPreview.value = null;
    await refreshWorkspace();
    await loadInbox(true);
    flash('Project settings saved and applied.');
    return true;
  } catch (e) {
    fail(e);
    return false;
  } finally {
    busy.value = false;
  }
}

const retentionPreview = ref<MailRetentionPreview | null>(null);
let retentionTimer = 0;
function scheduleRetentionPreview() {
  clearTimeout(retentionTimer);
  if (!editing.value || !project.value) return;
  const draft = normalizedProject(editing.value);
  const changed =
    draft.retentionDays !== project.value.retentionDays ||
    draft.maxMessages !== project.value.maxMessages ||
    draft.maxBytes !== project.value.maxBytes ||
    draft.maxAttempts !== project.value.maxAttempts ||
    draft.protectStarred !== project.value.protectStarred;
  if (!changed) {
    retentionPreview.value = null;
    return;
  }
  retentionTimer = window.setTimeout(async () => {
    const seq = ++retentionSeq;
    try {
      const preview = await call('mailRetentionPreview', {
        project: draft.id,
        retentionDays: draft.retentionDays,
        maxMessages: draft.maxMessages,
        maxBytes: draft.maxBytes,
        maxAttempts: draft.maxAttempts,
        protectStarred: draft.protectStarred,
      });
      if (!unmounted && seq === retentionSeq) retentionPreview.value = preview;
    } catch {
      if (!unmounted && seq === retentionSeq) retentionPreview.value = null;
    }
  }, 180);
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
  const count = stats.value?.totalMessages ?? 0;
  confirm.value = {
    title: `Delete ${name}?`,
    text: `Its ${count} captured email${count === 1 ? '' : 's'}, attachments, attempt history and settings will be permanently removed from this computer.`,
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
const apiTestResult = ref<MailTestResult | null>(null);
const sampleResult = ref<MailSendResult | null>(null);
const sampleTo = ref('you@example.test');
async function testConnection() {
  if (!project.value) return;
  busy.value = true;
  try {
    testResult.value = await call('mailTestConnection', { project: project.value.id });
    if (testResult.value.ok) flash(testResult.value.message);
    else error.value = testResult.value.message;
  } catch (e) {
    fail(e);
  } finally {
    busy.value = false;
  }
}
async function testApiConnection() {
  if (!project.value) return;
  busy.value = true;
  try {
    apiTestResult.value = await call('mailTestApi', { project: project.value.id });
    if (apiTestResult.value.ok) flash(apiTestResult.value.message);
    else error.value = apiTestResult.value.message;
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
    sampleResult.value = res;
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

// Examples are ALWAYS generated from saved, active project settings (never unsaved drafts).
const showSecrets = ref(false);
const exampleOptions = computed(() => ({
  maskSecrets: !showSecrets.value,
  includeCredentials: false,
  boundSmtpPort: status.value?.smtpPortBound ?? null,
  boundApiPort: status.value?.apiPortBound ?? null,
}));
const examples = computed(() => (project.value ? emailConfigExamples(project.value, exampleOptions.value) : []));
const apiExamples = computed(() => (project.value ? emailApiExamples(project.value, exampleOptions.value) : []));
const cleanupExamples = computed(() => (project.value ? emailCleanupExamples(project.value, exampleOptions.value) : []));
const allExamples = computed(() => [...examples.value, ...apiExamples.value]);
const selectedExample = ref('laravel');
const currentExample = computed(() => allExamples.value.find((x) => x.id === selectedExample.value) ?? allExamples.value[0]);

function rawExampleCode(withCredentials: boolean): string {
  if (!project.value) return '';
  const list = [
    ...emailConfigExamples(project.value, {
      maskSecrets: false,
      includeCredentials: withCredentials,
      boundSmtpPort: status.value?.smtpPortBound ?? null,
      boundApiPort: status.value?.apiPortBound ?? null,
    }),
    ...emailApiExamples(project.value, {
      maskSecrets: false,
      includeCredentials: withCredentials,
      boundSmtpPort: status.value?.smtpPortBound ?? null,
      boundApiPort: status.value?.apiPortBound ?? null,
    }),
  ];
  return list.find((x) => x.id === selectedExample.value)?.code ?? '';
}

async function copy(value: string, label: string) {
  if (!value) return;
  const ok = await copyText(value);
  if (ok) flash(`Copied ${label}.`);
  else error.value = 'Could not copy to the clipboard.';
}

const query = reactive({ search: '', unreadOnly: false, starredOnly: false });
const hasActiveFilters = computed(() => !!query.search.trim() || query.unreadOnly || query.starredOnly);
function resetFilters() {
  query.search = '';
  query.unreadOnly = false;
  query.starredOnly = false;
  void loadInbox();
}

const page = ref<MailInboxPage | null>(null);
const inboxLimit = ref(500);
const inboxLoading = ref(false);
const messages = computed(() => page.value?.messages ?? []);
const selectedIds = ref<number[]>([]);
const selectedId = ref<number | null>(null);
const detail = ref<MailMessageDetail | null>(null);
const detailLoading = ref(false);
const detailTab = ref<DetailTabId>('preview');
const showHeaders = ref(false);
const comparison = ref<MailComparison | null>(null);
const mobileShowReader = ref(false);
const newMessagesCount = ref(0);
const mailList = useTemplateRef<HTMLElement>('mailList');
let savedScrollTop = 0;

// Resizable split pane on wide screens.
const listWidth = ref(Number(localStorage.getItem('quirehut-mail-list-width')) || 320);
function setListWidth(next: number) {
  const clamped = Math.min(620, Math.max(240, next));
  listWidth.value = clamped;
  localStorage.setItem('quirehut-mail-list-width', String(Math.round(clamped)));
}
function startResize(event: PointerEvent) {
  const startX = event.clientX;
  const startWidth = listWidth.value;
  const move = (e: PointerEvent) => setListWidth(startWidth + (e.clientX - startX));
  const stop = () => {
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', stop);
  };
  window.addEventListener('pointermove', move);
  window.addEventListener('pointerup', stop);
}

// Boxes for choosing several emails are only in the list when somebody asks for them.
const selecting = ref(false);
function toggleSelecting() {
  selecting.value = !selecting.value;
  if (!selecting.value) selectedIds.value = [];
}

function senderName(m: MailMessage) {
  return m.fromName || m.fromAddress || '(no sender)';
}
function initial(m: MailMessage) {
  return (senderName(m).match(/[\p{L}\p{N}]/u)?.[0] ?? '?').toUpperCase();
}
/** The same sender always has the same colour. */
function tone(m: MailMessage) {
  let sum = 0;
  for (const letter of m.fromAddress || m.fromName) sum = (sum * 33 + letter.charCodeAt(0)) % 65521;
  return `tone-${sum % 5}`;
}

// Files that came with the email are shown beside its text. Pictures inside the text are already there.
const files = computed(() => detail.value?.attachments.filter((a) => !a.inline) ?? []);
function fileIcon(a: MailAttachment) {
  if (a.contentType.startsWith('image/')) return 'image';
  if (/sheet|excel|csv/.test(a.contentType)) return 'table';
  return 'doc';
}

const allChosen = computed(() => messages.value.length > 0 && selectedIds.value.length === messages.value.length);
// What the HTML uses, for the mail apps that may not show it.
const usedFeatures = computed(() => {
  const inside = new Map((detail.value?.attachments ?? []).filter((a) => a.contentId).map((a) => [a.contentId, a.contentType]));
  return findFeatures(detail.value?.html ?? '', inside);
});
const supportIssues = computed(
  () => supportReport(usedFeatures.value, MAIL_FAMILIES, ['desktop', 'mobile', 'web']).issues.length,
);
const oddLinks = computed(() => detail.value?.links.filter((l) => l.local || !l.valid || l.note.includes('not match')) ?? []);

const sourceLine = ref(0);
const sourceMark = useTemplateRef<HTMLElement>('sourceMark');
/** The source in three pieces, so that one line can be marked. */
const sourceParts = computed(() => {
  const html = detail.value?.html ?? '';
  if (!sourceLine.value) return [html, '', ''];
  let from = 0;
  for (let n = 1; n < sourceLine.value; n += 1) from = html.indexOf('\n', from) + 1;
  const end = html.indexOf('\n', from);
  const to = end < 0 ? html.length : end;
  return [html.slice(0, from), html.slice(from, to), html.slice(to)];
});
async function showLine(line: number) {
  sourceLine.value = line;
  detailTab.value = 'html';
  await nextTick();
  sourceMark.value?.scrollIntoView?.({ block: 'center' });
}

/** What the sending program said before the message itself. */
const transaction = computed(() => {
  const d = detail.value;
  if (!d) return [];
  return [
    { name: 'MAIL FROM', value: d.envelope.from || '<> (empty)' },
    ...(d.envelope.to.length ? d.envelope.to : ['—']).map((to) => ({
      name: 'RCPT TO',
      value: to,
      note: d.envelopeOnlyRecipients.includes(to) ? 'Bcc' : '',
    })),
    { name: 'HELO', value: d.envelope.helo || '—' },
    { name: 'Sent from', value: d.envelope.remoteAddr || 'This computer' },
    { name: 'Signed in as', value: d.envelope.authUser || 'Not signed in' },
    { name: 'Encrypted', value: d.envelope.tls ? 'Yes' : 'No, plain SMTP on this computer' },
    { name: 'Received', value: new Date(d.envelope.receivedAt).toLocaleString() },
  ] as { name: string; value: string; note?: string }[];
});

const spam = ref<{ state: 'busy' | 'ready' | 'failed'; report: SpamReport | null }>({ state: 'busy', report: null });
async function checkSpam() {
  const message = detail.value;
  if (!message) return;
  spam.value = { state: 'busy', report: null };
  const report = await analyseSpam(message.raw, message.envelope?.from ?? '');
  if (detail.value === message) spam.value = { state: report ? 'ready' : 'failed', report };
}
// Only looked at when it is asked for: the rules take memory and a moment.
watch([detailTab, detail], ([tab, message], [oldTab, oldMessage]) => {
  if (tab === 'spam' && message && (message !== oldMessage || (oldTab !== 'spam' && spam.value.state !== 'ready')))
    void checkSpam();
  else if (message !== oldMessage) spam.value = { state: 'busy', report: null };
});

const detailTabs = computed(() => {
  const d = detail.value;
  return [
    { id: 'preview' as DetailTabId, label: 'HTML', count: 0 },
    { id: 'text' as DetailTabId, label: 'Text', count: 0 },
    { id: 'html' as DetailTabId, label: 'Source', count: 0 },
    { id: 'headers' as DetailTabId, label: 'Headers', count: d?.headers?.length ?? 0 },
    { id: 'raw' as DetailTabId, label: 'Raw', count: 0 },
    { id: 'checks' as DetailTabId, label: 'HTML checks', count: supportIssues.value },
    { id: 'spam' as DetailTabId, label: 'Spam analysis', count: 0 },
    { id: 'tools' as DetailTabId, label: 'Dev tools', count: 0 },
  ];
});

function listDate(iso: string) {
  const minutes = Math.max(0, Math.round((Date.now() - new Date(iso).getTime()) / 60000));
  if (minutes < 1) return 'now';
  if (minutes < 60) return `${minutes}m ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `${hours}h ago`;
  const days = Math.round(hours / 24);
  if (days < 7) return `${days}d ago`;
  return new Date(iso).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
}

async function loadInbox(silent = false) {
  if (!project.value) return;
  const reqProject = project.value.id;
  const seq = ++inboxSeq;
  const oldTop = messages.value[0]?.id ?? null;
  const oldTotal = page.value?.total ?? 0;
  if (!silent) inboxLoading.value = true;
  try {
    const res = await call('mailInbox', {
      project: reqProject,
      query: {
        folder: '',
        search: query.search,
        tag: '',
        unreadOnly: query.unreadOnly,
        starredOnly: query.starredOnly,
        hasAttachments: false,
        duplicatesOnly: false,
        from: '',
        subject: '',
        envelopeTo: '',
        headerName: '',
        headerValue: '',
        limit: inboxLimit.value,
        offset: 0,
      },
    });
    if (unmounted || seq !== inboxSeq || projectId.value !== reqProject) return;
    page.value = res;
    selectedIds.value = selectedIds.value.filter((id) => res.messages.some((m) => m.id === id));
    const arrived = silent && oldTop !== null && res.messages[0] && res.messages[0].id !== oldTop && res.total > oldTotal;
    if (arrived) {
      const el = mailList.value;
      if (el && el.scrollTop > 40) {
        newMessagesCount.value += res.total - oldTotal;
      }
      const p = project.value;
      if (p?.notifications) {
        const newest = res.messages[0]!;
        const title = p.notificationDetails
          ? `New email: ${newest.subject || '(no subject)'}`
          : `New email captured in ${p.name}`;
        const body = p.notificationDetails
          ? `From ${newest.fromAddress || newest.fromName || 'unknown'}`
          : 'Open Email Sandbox to inspect it locally.';
        notify(title, body, 'info');
        try {
          if ('Notification' in window && Notification.permission === 'granted') {
            new Notification(title, { body });
          }
        } catch {
          // In-app notice already notified the user.
        }
      }
    }
  } catch (e) {
    if (!unmounted && seq === inboxSeq && projectId.value === reqProject) fail(e);
  } finally {
    if (seq === inboxSeq) inboxLoading.value = false;
  }
}

function jumpToNewest() {
  newMessagesCount.value = 0;
  mailList.value?.scrollTo({ top: 0, behavior: 'smooth' });
}
function onListScroll() {
  if (mailList.value && mailList.value.scrollTop <= 20) {
    newMessagesCount.value = 0;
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

const inlineImagesMap = ref(new Map<string, string>());
const inlineBlockedReasons = ref(new Map<string, string>());
const inlineLoading = ref(false);
const previewImages = ref(false);

async function fetchInlineImages(reqProject: string, msgId: number) {
  const seq = ++inlineSeq;
  inlineLoading.value = true;
  try {
    const imgs = await call('mailInlineImages', { project: reqProject, id: msgId });
    if (unmounted || seq !== inlineSeq || projectId.value !== reqProject || selectedId.value !== msgId) return;
    const map = new Map<string, string>();
    const reasons = new Map<string, string>();
    for (const img of imgs) {
      if (img.contentId) {
        if (img.dataUrl) map.set(img.contentId, img.dataUrl);
        else if (img.reason) reasons.set(img.contentId, img.reason);
      }
    }
    inlineImagesMap.value = map;
    inlineBlockedReasons.value = reasons;
  } catch (e) {
    if (!unmounted && seq === inlineSeq) fail(e);
  } finally {
    if (seq === inlineSeq) inlineLoading.value = false;
  }
}

watch(previewImages, (show) => {
  if (show && project.value && detail.value) {
    void fetchInlineImages(project.value.id, detail.value.message.id);
  }
});

async function openMessage(id: number, markRead = true) {
  if (!project.value) return;
  const reqProject = project.value.id;
  const seq = ++detailSeq;
  inlineSeq += 1;
  savedScrollTop = mailList.value?.scrollTop ?? 0;
  selectedId.value = id;
  detailTab.value = 'preview';
  sourceLine.value = 0;
  showHeaders.value = false;
  detailLoading.value = true;
  inlineImagesMap.value = new Map();
  inlineBlockedReasons.value = new Map();
  previewImages.value = false;
  mobileShowReader.value = true;
  try {
    const res = await call('mailMessage', { project: reqProject, id, markRead });
    if (unmounted || seq !== detailSeq || projectId.value !== reqProject) return;
    detail.value = res;
    if (markRead) {
      await loadInbox(true);
      await refreshWorkspace();
    }
  } catch (e) {
    if (!unmounted && seq === detailSeq && projectId.value === reqProject) fail(e);
  } finally {
    if (seq === detailSeq) detailLoading.value = false;
  }
}

async function backToInbox() {
  mobileShowReader.value = false;
  await nextTick();
  if (mailList.value) {
    mailList.value.scrollTop = savedScrollTop;
    mailList.value.focus();
  }
}

async function deleteMessages(ids: number[]) {
  if (!project.value || !ids.length) return;
  try {
    const n = await call('mailDeleteMessages', { project: project.value.id, ids });
    if (selectedId.value && ids.includes(selectedId.value)) {
      selectedId.value = null;
      detail.value = null;
      mobileShowReader.value = false;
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
  const name = project.value?.name ?? 'this project';
  confirm.value = {
    title: `Delete ${ids.length} email${ids.length === 1 ? '' : 's'} from ${name}?`,
    text: 'Deleted test emails and their attachments cannot be recovered. Other projects are not affected.',
    label: 'Delete',
    run: () => deleteMessages(ids),
  };
}
function askClearInbox() {
  if (!project.value) return;
  const count = stats.value?.totalMessages ?? messages.value.length;
  confirm.value = {
    title: `Clear ${count} email${count === 1 ? '' : 's'} in ${project.value.name}?`,
    text: 'All captured messages and attachments in this project will be permanently deleted. Attempt history and the checkpoint counter are preserved. Other projects are not affected.',
    label: 'Clear messages',
    run: async () => {
      try {
        const n = await call('mailClearInbox', { project: project.value!.id });
        selectedId.value = null;
        detail.value = null;
        selectedIds.value = [];
        mobileShowReader.value = false;
        await loadInbox(true);
        await refreshWorkspace();
        flash(`Cleared ${n} email${n === 1 ? '' : 's'} from ${project.value!.name}.`);
      } catch (e) {
        fail(e);
      }
    },
  };
}
function askClearAttempts() {
  if (!project.value) return;
  const count = stats.value?.attemptCount ?? attempts.value.length;
  confirm.value = {
    title: `Clear ${count} attempt record${count === 1 ? '' : 's'} in ${project.value.name}?`,
    text: 'This removes SMTP attempt history and resets simulation hit counters for this project. Captured messages are kept.',
    label: 'Clear attempts',
    run: async () => {
      try {
        const n = await call('mailClearAttempts', { project: project.value!.id });
        attempts.value = [];
        await refreshWorkspace();
        flash(`Cleared ${n} attempt record${n === 1 ? '' : 's'}.`);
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
  const reqProject = project.value.id;
  const seq = ++compareSeq;
  try {
    const res = await call('mailCompare', {
      project: reqProject,
      left: selectedIds.value[0]!,
      right: selectedIds.value[1]!,
    });
    if (!unmounted && seq === compareSeq && projectId.value === reqProject) {
      comparison.value = res;
    }
  } catch (e) {
    if (!unmounted && seq === compareSeq) fail(e);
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
const previewResult = computed(() =>
  detail.value
    ? emailPreviewResult(detail.value.html, detail.value.text, {
        images: previewImages.value,
        dark: previewDark.value,
        inline: inlineImagesMap.value,
        blockedReasons: inlineBlockedReasons.value,
        links: detail.value.links,
      })
    : null,
);
function useDevice(width: number) {
  previewWidth.value = width;
  previewFit.value = true;
}

/** Copies a link's real destination instead of opening it. Warns first when displayed text differs from the target. */
async function copyLink(index: number) {
  const message = detail.value;
  const link = message?.links[index];
  if (!project.value || !message || !link) return;
  const address = linkAddress(link.url);
  if (link.note.includes('not match')) {
    notify('This link goes somewhere else', `The email shows “${link.text}”, but it points to ${address}`, 'info', {
      label: 'Copy target',
      run: () => detail.value === message && void copy(address, 'link'),
    });
    return;
  }
  await copy(address, 'link');
}

// The email is made as small as its pane until somebody chooses a zoom.
const previewFit = ref(true);
const paneWidth = ref(0);
const previewPane = useTemplateRef<HTMLElement>('previewPane');
const zoom = computed({
  get() {
    if (!previewFit.value || !paneWidth.value) return previewZoom.value;
    const wanted = compareWidths.value ? previewPx.value + comparePx.value : previewPx.value;
    const free = paneWidth.value - (compareWidths.value ? 46 : 32);
    return Math.min(100, Math.max(25, Math.floor((free / wanted) * 100)));
  },
  set(value: number) {
    previewFit.value = false;
    previewZoom.value = value;
  },
});
let paneWatch: ResizeObserver | null = null;
watch(previewPane, (pane) => {
  paneWatch?.disconnect();
  if (!pane || typeof ResizeObserver === 'undefined') return;
  paneWatch = new ResizeObserver(([entry]) => (paneWidth.value = Math.floor(entry!.contentRect.width)));
  paneWatch.observe(pane);
});
onUnmounted(() => {
  paneWatch?.disconnect();
  window.clearTimeout(messageTimer);
});

// Attachment viewer state (isolated local preview, Escape close, restore focus).
const attachmentPreview = ref<MailAttachmentPreview | null>(null);
const attachmentLoading = ref(false);
const attachmentError = ref('');
const attachmentZoom = ref(100);
const pdfPage = ref(0);
const pdfPageCount = ref(0);
const pdfDataUrl = ref('');
const pdfDims = ref<{ width: number; height: number } | null>(null);
const pdfLoading = ref(false);
let attachmentTriggerEl: HTMLElement | null = null;
let previewingMessageId: number | null = null;

/** Whether a page or picture is as wide as the viewer, or all of it is in view. */
const attachmentWide = ref(false);
function showAttachment(wide: boolean) {
  attachmentWide.value = wide;
  attachmentZoom.value = 100;
}
/** The picture or PDF page in the viewer. */
const shownPicture = computed(() => {
  const file = attachmentPreview.value;
  if (!file) return null;
  const isPage = file.previewKind === 'pdf';
  const src = isPage ? pdfDataUrl.value : file.previewKind === 'image' ? file.dataUrl : '';
  if (!src) return null;
  const width = (isPage ? pdfDims.value?.width : file.width) || 1000;
  const height = (isPage ? pdfDims.value?.height : file.height) || 1000;
  const whole = `min(100cqw, calc(100cqh * ${width / height})`;
  const fit = attachmentWide.value ? '100cqw' : isPage ? `${whole})` : `${whole}, ${width}px)`;
  return {
    src,
    alt: isPage ? `${file.filename} page ${pdfPage.value + 1}` : file.filename,
    style: { width: `calc(${fit} * ${attachmentZoom.value / 100})` },
  };
});

async function openAttachmentPreview(a: MailAttachment, ev?: Event) {
  if (!project.value || !detail.value) return;
  attachmentTriggerEl = (ev?.currentTarget as HTMLElement | null) ?? (document.activeElement as HTMLElement | null);
  const reqProject = project.value.id;
  const reqMsg = detail.value.message.id;
  previewingMessageId = reqMsg;
  const seq = ++attachmentSeq;
  attachmentPreview.value = null;
  attachmentError.value = '';
  showAttachment(false);
  pdfPage.value = 0;
  pdfPageCount.value = 0;
  pdfDataUrl.value = '';
  pdfDims.value = null;
  attachmentLoading.value = true;
  try {
    const info = await call('mailAttachmentPreview', {
      project: reqProject,
      id: reqMsg,
      index: a.index,
    });
    if (unmounted || seq !== attachmentSeq || projectId.value !== reqProject || selectedId.value !== reqMsg) return;
    attachmentPreview.value = info;
    if (info.previewKind === 'pdf') {
      await loadPdfPage(reqProject, reqMsg, a.index, 0, seq);
    }
  } catch (e) {
    if (!unmounted && seq === attachmentSeq) {
      const x = explain(asError(e));
      attachmentError.value = `${x.title}. ${x.next}`;
    }
  } finally {
    if (seq === attachmentSeq) attachmentLoading.value = false;
  }
}

async function loadPdfPage(reqProject: string, reqMsg: number, index: number, pageNum: number, seq = attachmentSeq) {
  pdfLoading.value = true;
  attachmentError.value = '';
  try {
    const res = await call('mailAttachmentPdfPage', {
      project: reqProject,
      id: reqMsg,
      index,
      page: pageNum,
      max: 2000,
    });
    if (unmounted || seq !== attachmentSeq || projectId.value !== reqProject || selectedId.value !== reqMsg) return;
    pdfPage.value = res.page;
    pdfPageCount.value = res.pageCount;
    pdfDataUrl.value = res.dataUrl;
    pdfDims.value = { width: res.width, height: res.height };
  } catch (e) {
    if (!unmounted && seq === attachmentSeq) {
      const x = explain(asError(e));
      attachmentError.value = `PDF preview unavailable (${x.title}). Use Save as… to open this file.`;
    }
  } finally {
    if (seq === attachmentSeq) pdfLoading.value = false;
  }
}

function stepPdfPage(delta: number) {
  if (!project.value || previewingMessageId === null || !attachmentPreview.value) return;
  const next = Math.min(Math.max(0, pdfPage.value + delta), Math.max(0, pdfPageCount.value - 1));
  if (next === pdfPage.value) return;
  void loadPdfPage(project.value.id, previewingMessageId, attachmentPreview.value.index, next);
}

function closeAttachmentPreview() {
  attachmentSeq += 1;
  attachmentPreview.value = null;
  attachmentLoading.value = false;
  attachmentError.value = '';
  pdfDataUrl.value = '';
  pdfPageCount.value = 0;
  pdfDims.value = null;
  previewingMessageId = null;
  const el = attachmentTriggerEl;
  attachmentTriggerEl = null;
  if (el) void nextTick(() => el.focus());
}

async function saveMessage() {
  if (!project.value || !detail.value) return;
  try {
    const saved = await call('mailSaveMessage', { project: project.value.id, id: detail.value.message.id });
    flash(saved ? 'Saved the original byte-exact EML file.' : 'Save cancelled.');
  } catch (e) {
    fail(e);
  }
}
async function saveAttachment(a: Pick<MailAttachment, 'index' | 'filename'>) {
  if (!project.value || !detail.value) return;
  try {
    const saved = await call('mailSaveAttachment', {
      project: project.value.id,
      id: detail.value.message.id,
      index: a.index,
    });
    flash(saved ? `Saved ${a.filename}.` : 'Save cancelled.');
  } catch (e) {
    fail(e);
  }
}
async function importMessages() {
  if (!project.value) return;
  importReport.value = [];
  try {
    const res = await call('mailImportMessages', { project: project.value.id });
    await loadInbox(true);
    await refreshWorkspace();
    const parts = [`Imported ${res.imported}`];
    if (res.skipped) parts.push(`${res.skipped} skipped`);
    if (res.failed) parts.push(`${res.failed} failed`);
    importReport.value = res.details ?? [];
    if (res.failed || res.skipped) {
      error.value = `${parts.join(', ')}. Review the import details below.`;
      message.value = '';
    } else {
      flash(`${parts.join(', ')} from local EML files.`);
    }
  } catch (e) {
    fail(e);
  }
}
async function exportMbox() {
  if (!project.value) return;
  try {
    const saved = await call('mailExportMbox', { project: project.value.id });
    flash(saved ? 'Exported a snapshot of the project inbox as an mbox file.' : 'Export cancelled.');
  } catch (e) {
    fail(e);
  }
}

const attempts = ref<MailAttempt[]>([]);
async function loadAttempts() {
  if (!project.value) return;
  const reqProject = project.value.id;
  const seq = ++attemptsSeq;
  try {
    const list = await call('mailAttempts', { project: reqProject, limit: 200 });
    if (!unmounted && seq === attemptsSeq && projectId.value === reqProject) {
      attempts.value = list;
    }
  } catch (e) {
    if (!unmounted && seq === attemptsSeq) fail(e);
  }
}
function changeSection(next: SectionId) {
  section.value = next;
  message.value = '';
  error.value = '';
  if (next === 'simulate' || next === 'activity') void loadAttempts();
}
const simulationKinds: { value: MailFailureKind; label: string; hint: string }[] = [
  { value: 'temporaryFailure', label: 'Temporary delivery failure (451)', hint: 'Runs at DATA stage.' },
  { value: 'permanentRejection', label: 'Permanent rejection (554)', hint: 'Runs at DATA stage.' },
  { value: 'recipientRejection', label: 'Recipient rejection (550)', hint: 'Runs at RCPT (or DATA if subject set).' },
  { value: 'authenticationFailure', label: 'Authentication failure (535)', hint: 'Runs at AUTH; subject/recipient unavailable.' },
  { value: 'slowResponse', label: 'Slow server response', hint: 'Adds delay at MAIL/DATA stage.' },
  { value: 'connectionInterruption', label: 'Connection interruption', hint: 'Drops socket during DATA.' },
  { value: 'messageSizeRejection', label: 'Message size rejection (552)', hint: 'Runs at DATA stage.' },
  { value: 'rateLimit', label: 'Rate limiting (452)', hint: 'Triggers when recent attempts exceed threshold.' },
  { value: 'selectedMessage', label: 'Selected message failure', hint: 'Rejects matching messages N times.' },
  { value: 'retryThenSuccess', label: 'Failure followed by successful retry', hint: 'Fails N times with 451, then captures.' },
];
function simStat(ruleId: string) {
  return stats.value?.simulationStats?.find((s) => s.id === ruleId) ?? null;
}
function addSimulation(preset?: Partial<MailSimulationRule>) {
  if (!editing.value) return;
  editing.value.simulations.push({
    id: `sim-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`,
    kind: preset?.kind ?? 'temporaryFailure',
    enabled: true,
    matchSender: preset?.matchSender ?? '',
    matchRecipient: preset?.matchRecipient ?? '',
    matchSubject: preset?.matchSubject ?? '',
    afterMessages: preset?.afterMessages ?? 0,
    failTimes: preset?.failTimes ?? 1,
    delayMs: preset?.delayMs ?? 1500,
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

function handleBeforeUnload(e: BeforeUnloadEvent) {
  if (dirty.value) {
    e.preventDefault();
    e.returnValue = '';
  }
}

function handleKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape' && attachmentPreview.value) {
    closeAttachmentPreview();
  }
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
  window.addEventListener('keydown', handleKeydown);
  window.addEventListener('beforeunload', handleBeforeUnload);
  await refreshWorkspace();
  await loadInbox();
});
onUnmounted(() => {
  unmounted = true;
  clearTimeout(liveTimer);
  clearTimeout(retentionTimer);
  window.removeEventListener('keydown', handleKeydown);
  window.removeEventListener('beforeunload', handleBeforeUnload);
  attachmentSeq += 1;
});
</script>

<template>
  <div class="email-sandbox">
    <header class="mail-top">
      <div v-if="projects.length > 1" class="project-pick">
        <span class="colour-dot" :style="{ background: project?.color ?? '#0d5c36' }" aria-hidden="true" />
        <label class="label" for="mail-project">Project</label>
        <select
          id="mail-project"
          class="select project-select"
          :value="project?.id ?? ''"
          @change="requestSwitchProject(($event.target as HTMLSelectElement).value)"
        >
          <option v-for="p in projects" :key="p.project.id" :value="p.project.id">{{ p.project.name }}</option>
        </select>
      </div>
      <div class="row status-row">
        <span
          class="status-pill"
          :class="{ on: running, conflict: !!status?.smtpError || !!status?.apiError }"
          data-testid="mail-status"
        >
          {{ overallStatusLabel }}
        </span>
        <span
          class="status-sub"
          :class="{ on: status?.smtpRunning, err: !!status?.smtpError }"
          :title="smtpStatusTitle"
          data-testid="mail-smtp-status"
        >
          {{ smtpStatusLabel }}
        </span>
        <span
          class="status-sub"
          :class="{ on: status?.apiRunning, err: !!status?.apiError }"
          :title="apiStatusTitle"
          data-testid="mail-api-status"
        >
          {{ apiStatusLabel }}
        </span>
      </div>
      <div class="row">
        <button
          type="button"
          class="btn"
          :class="{ primary: !running }"
          :disabled="busy || !project"
          :aria-label="running ? 'Stop sandbox' : 'Start sandbox'"
          :title="running ? 'Stop sandbox' : 'Start sandbox'"
          data-testid="mail-start-stop"
          @click="toggleService"
        >
          <AppIcon :name="running ? 'pause' : 'play'" :size="16" />
          {{ running ? 'Stop' : 'Start' }}
        </button>
        <span v-if="dirty" class="tag warn" data-testid="mail-unsaved-badge">Unsaved changes</span>
      </div>
      <nav class="mail-nav" aria-label="Email Sandbox sections">
        <button
          type="button"
          class="mail-tab"
          :aria-pressed="section === 'inbox'"
          :aria-label="stats?.unread ? `Inbox, ${stats.unread} unread` : 'Inbox'"
          title="Inbox"
          @click="changeSection('inbox')"
        >
          <AppIcon name="mail" :size="18" />
          <span v-if="stats?.unread" class="nav-count">{{ stats.unread }}</span>
        </button>
        <button
          type="button"
          class="mail-tab"
          :aria-pressed="section === 'setup'"
          data-testid="mail-tab-setup"
          aria-label="Connection setup"
          title="Connection setup"
          @click="changeSection('setup')"
        >
          <AppIcon name="code" :size="18" />
        </button>
        <button
          type="button"
          class="mail-tab"
          :aria-pressed="section === 'simulate'"
          data-testid="mail-tab-simulate"
          aria-label="Failure simulation"
          title="Failure simulation"
          @click="changeSection('simulate')"
        >
          <AppIcon name="warning" :size="18" />
          <span v-if="activeSimulations" class="nav-count warn-count">{{ activeSimulations }}</span>
        </button>
        <button
          type="button"
          class="mail-tab"
          :aria-pressed="section === 'activity'"
          data-testid="mail-tab-activity"
          aria-label="Activity and storage"
          title="Activity and storage"
          @click="changeSection('activity')"
        >
          <AppIcon name="history" :size="18" />
        </button>
      </nav>
    </header>

    <div v-if="activeSimulations > 0" class="note warn mail-sim-banner" role="status" data-testid="mail-sim-warning">
      <AppIcon name="warning" :size="16" />
      <span class="grow">
        <strong>{{ activeSimulations }} failure simulation{{ activeSimulations === 1 ? '' : 's' }} active</strong>
        for {{ project?.name }}. Incoming SMTP attempts may be delayed, rejected or dropped.
      </span>
      <button type="button" class="btn danger" @click="disableSimulations">Disable all</button>
    </div>

    <div v-if="dirty" class="note mail-dirty-banner" role="status">
      <span class="grow">
        You have unsaved draft settings. Setup examples continue showing your saved active values until you save.
      </span>
      <button type="button" class="btn primary" :disabled="busy" @click="saveProject">Save and apply</button>
      <button type="button" class="btn" :disabled="busy" @click="discardDraft">Discard</button>
    </div>

    <p v-if="message" class="mail-toast" role="status"><AppIcon name="check" :size="16" />{{ message }}</p>
    <p v-if="error" class="note warn mail-note" role="alert">{{ error }}</p>
    <div v-if="importReport.length" class="note warn mail-note" role="status">
      <strong>Import notes</strong>
      <ul class="trouble-list">
        <li v-for="(line, i) in importReport" :key="i">{{ line }}</li>
      </ul>
    </div>
    <div v-if="status?.smtpError || status?.apiError" class="note warn mail-conflict" role="alert">
      <AppIcon name="warning" :size="18" />
      <div class="grow">
        <div v-if="status.smtpError" class="row wrap">
          <strong>{{ status.smtpError }}</strong>
          <button type="button" class="btn" :disabled="busy" @click="toggleSmtp">Retry SMTP</button>
        </div>
        <div v-if="status.apiError" class="row wrap">
          <strong>{{ status.apiError }}</strong>
          <button v-if="project?.apiEnabled" type="button" class="btn" :disabled="busy" @click="toggleApi">Retry API</button>
        </div>
        <ul v-if="status.suggestions.length">
          <li v-for="(s, i) in status.suggestions" :key="i">{{ s }}</li>
        </ul>
      </div>
    </div>

    <!-- INBOX -->
    <section v-if="section === 'inbox'" class="inbox-section" aria-label="Captured email inbox">
      <div v-if="comparison" class="comparison-card" role="region" aria-label="Message comparison" tabindex="0">
        <div class="row">
          <strong>Comparing message #{{ comparison.left }} and message #{{ comparison.right }}</strong>
          <button type="button" class="link" @click="comparison = null">Close</button>
        </div>
        <table class="mail-table">
          <thead>
            <tr>
              <th>Field</th>
              <th>Message #{{ comparison.left }}</th>
              <th>Message #{{ comparison.right }}</th>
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
      <div
        v-else
        class="inbox-layout"
        :class="{ 'show-reader': mobileShowReader }"
        :style="{ '--mail-list-width': `${listWidth}px` }"
      >
        <aside class="mail-side">
          <div class="mail-toolbar stack">
            <label class="mail-search">
              <AppIcon name="search" :size="16" />
              <input
                id="mail-search"
                v-model="query.search"
                class="input"
                type="search"
                placeholder="Search emails"
                aria-label="Search emails"
                @keydown.enter="loadInbox()"
              />
            </label>
            <div class="row mail-tools">
              <button
                type="button"
                class="btn tool-icon"
                aria-label="Unread"
                title="Unread"
                :aria-pressed="query.unreadOnly"
                @click="((query.unreadOnly = !query.unreadOnly), loadInbox())"
              >
                <AppIcon name="mail" :size="16" />
              </button>
              <button
                type="button"
                class="btn tool-icon"
                aria-label="Starred"
                title="Starred"
                :aria-pressed="query.starredOnly"
                @click="((query.starredOnly = !query.starredOnly), loadInbox())"
              >
                <AppIcon name="star" :size="16" />
              </button>
              <button
                type="button"
                class="btn tool-icon"
                aria-label="Select emails"
                title="Select emails to compare or change together"
                :aria-pressed="selecting"
                :disabled="!messages.length && !selecting"
                data-testid="mail-select"
                @click="toggleSelecting"
              >
                <AppIcon name="checklist" :size="16" />
              </button>
              <span class="tools-spacer" />
              <button type="button" class="btn tool-icon" aria-label="Import" title="Import EML files" @click="importMessages">
                <AppIcon name="open" :size="16" />
              </button>
              <button
                type="button"
                class="btn tool-icon"
                aria-label="Export"
                title="Export MBOX snapshot"
                :disabled="!messages.length"
                @click="exportMbox"
              >
                <AppIcon name="save" :size="16" />
              </button>
              <button
                type="button"
                class="btn tool-icon danger"
                :disabled="!messages.length"
                aria-label="Clear"
                title="Clear project inbox"
                data-testid="mail-clear-inbox"
                @click="askClearInbox"
              >
                <AppIcon name="trash" :size="16" />
              </button>
            </div>

            <div v-if="selectedIds.length" class="row wrap bulk-row" role="region" aria-label="Selected messages">
              <strong>{{ selectedIds.length }} selected</strong>
              <button type="button" class="btn" @click="setFlags(selectedIds, { read: true })">Mark read</button>
              <button type="button" class="btn" @click="setFlags(selectedIds, { read: false })">Mark unread</button>
              <button type="button" class="btn" @click="setFlags(selectedIds, { starred: true })">Star</button>
              <button type="button" class="btn" @click="setFlags(selectedIds, { starred: false })">Unstar</button>
              <button type="button" class="btn" :disabled="selectedIds.length !== 2" @click="compareSelected">
                Compare two messages
              </button>
              <button type="button" class="btn danger" @click="askDeleteMessages([...selectedIds])">
                <AppIcon name="trash" :size="15" />Delete
              </button>
            </div>
          </div>

          <div ref="mailList" class="mail-list" role="region" tabindex="0" aria-label="Email list" @scroll="onListScroll">
            <button
              v-if="newMessagesCount > 0"
              type="button"
              class="btn primary new-msg-pill"
              data-testid="mail-new-indicator"
              @click="jumpToNewest"
            >
              {{ newMessagesCount }} new email{{ newMessagesCount === 1 ? '' : 's' }} — view latest
            </button>
            <div v-if="inboxLoading && !messages.length" class="empty-state">Loading messages…</div>
            <div v-else-if="!messages.length" class="empty-state">
              <template v-if="hasActiveFilters">
                <p>No emails match these filters.</p>
                <button type="button" class="btn" @click="resetFilters">Reset filters</button>
              </template>
              <template v-else>
                <span class="empty-icon"><AppIcon name="mail" :size="26" /></span>
                <p>No captured emails yet.</p>
                <p class="hint">
                  Start the sandbox, point your app at {{ formatHostPort(project.smtpHost, project.smtpPort) }}, or send a
                  synthetic sample. Nothing is ever delivered to real recipients.
                </p>
                <div class="row wrap">
                  <button v-if="!running" type="button" class="btn primary" :disabled="busy" @click="toggleService">
                    Start sandbox
                  </button>
                  <button v-else type="button" class="btn primary" :disabled="busy" @click="sendSample">Send sample email</button>
                  <button type="button" class="btn" @click="changeSection('setup')">Open setup guide</button>
                </div>
              </template>
            </div>
            <article v-for="m in messages" :key="m.id" class="mail-row" :class="{ active: selectedId === m.id, unread: !m.read }">
              <input
                v-if="selecting"
                type="checkbox"
                :checked="selectedIds.includes(m.id)"
                :aria-label="`Select ${messageLabel(m)}`"
                @change="toggleSelected(m.id)"
              />
              <button
                type="button"
                class="mail-row-main"
                :aria-current="selectedId === m.id ? 'true' : undefined"
                :aria-label="`Open ${messageLabel(m)}. ${m.read ? 'Read' : 'Unread'}`"
                @click="openMessage(m.id)"
              >
                <span class="avatar" :class="tone(m)" aria-hidden="true">{{ initial(m) }}</span>
                <span class="mail-row-text">
                  <span class="mail-line">
                    <span class="clip from">{{ senderName(m) }}</span>
                    <AppIcon v-if="m.starred" class="starred" name="star" :size="13" />
                    <span class="date">{{ listDate(m.receivedAt) }}</span>
                  </span>
                  <span class="mail-line">
                    <span class="subject clip">{{ m.subject || '(No subject)' }}</span>
                    <span v-if="!m.read" class="unread-dot" aria-hidden="true" />
                  </span>
                  <span class="mail-line to-line">
                    <span class="clip">to {{ m.envelopeTo.join(', ') || m.to.join(', ') || '—' }}</span>
                    <span v-if="m.hasAttachments" class="flag" :title="`Attachments: ${m.attachmentCount}`"
                      ><AppIcon name="page" :size="13" />{{ m.attachmentCount }}</span
                    >
                  </span>
                  <span v-if="m.duplicateOf || m.tags.length || m.envelopeTo.length > 1" class="row wrap meta-line">
                    <span v-if="m.duplicateOf" class="tag warn">Repeated</span>
                    <span v-for="t in m.tags" :key="t" class="tag">{{ t }}</span>
                    <span v-if="m.envelopeTo.length > 1" class="tag">{{ m.envelopeTo.length }} recipients</span>
                  </span>
                </span>
              </button>
            </article>
            <div v-if="messages.length" class="row list-foot">
              <label v-if="selecting" class="check-row"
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
        </aside>

        <div
          class="split-resizer"
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize email list"
          tabindex="0"
          @pointerdown="startResize"
          @keydown.left.prevent="setListWidth(listWidth - 20)"
          @keydown.right.prevent="setListWidth(listWidth + 20)"
        />

        <div class="message-detail" role="region" tabindex="0" aria-label="Selected email">
          <div v-if="detailLoading && !detail" class="empty-state">Loading message…</div>
          <div v-else-if="!detail" class="empty-state">
            <span class="empty-icon"><AppIcon name="mail" :size="26" /></span>
            <p>Select an email to inspect it.</p>
            <p class="hint">
              Nothing is opened or sent away. Links and attachments stay local until you choose to copy or save them.
            </p>
          </div>
          <template v-else>
            <header class="detail-head">
              <div class="row wrap detail-title-row">
                <button type="button" class="btn back-btn" @click="backToInbox">Back to inbox</button>
                <h3 class="detail-subject">{{ detail.message.subject || '(No subject)' }}</h3>
                <div class="row detail-actions">
                  <button
                    type="button"
                    class="icon-btn"
                    :aria-label="detail.message.starred ? 'Unstar email' : 'Star email'"
                    :title="detail.message.starred ? 'Unstar email' : 'Star email'"
                    :aria-pressed="detail.message.starred"
                    @click="toggleStar(detail.message)"
                  >
                    <AppIcon name="star" :size="17" />
                  </button>
                  <button type="button" class="icon-btn" aria-label="Save EML…" title="Save EML…" @click="saveMessage">
                    <AppIcon name="save" :size="17" />
                  </button>
                  <button
                    type="button"
                    class="icon-btn danger"
                    aria-label="Delete email"
                    title="Delete email"
                    @click="askDeleteMessages([detail.message.id])"
                  >
                    <AppIcon name="trash" :size="17" />
                  </button>
                </div>
              </div>
              <div class="detail-mail-meta">
                <span class="avatar big" :class="tone(detail.message)" aria-hidden="true">{{ initial(detail.message) }}</span>
                <div class="detail-addresses">
                  <div class="address-line">
                    <span class="address-label">From:</span>
                    <button type="button" class="link" @click="copy(detail.message.fromAddress, 'sender')">
                      {{
                        detail.message.fromName
                          ? `${detail.message.fromName} <${detail.message.fromAddress}>`
                          : detail.message.fromAddress || '—'
                      }}
                    </button>
                  </div>
                  <div class="address-line">
                    <span class="address-label">To:</span>
                    <button type="button" class="link" @click="copy(detail.message.to.join(', '), 'recipients')">
                      {{ detail.message.to.join(', ') || '—' }}
                    </button>
                  </div>
                  <div v-if="detail.message.cc.length" class="address-line" data-testid="mail-cc">
                    <span class="address-label">Cc:</span>
                    <button type="button" class="link" @click="copy(detail.message.cc.join(', '), 'Cc')">
                      {{ detail.message.cc.join(', ') }}
                    </button>
                  </div>
                  <div v-if="detail.envelopeOnlyRecipients.length" class="address-line" data-testid="mail-bcc">
                    <span class="address-label">Bcc:</span>
                    <button type="button" class="link" @click="copy(detail.envelopeOnlyRecipients.join(', '), 'Bcc')">
                      {{ detail.envelopeOnlyRecipients.join(', ') }}
                    </button>
                    <span class="hint">Received it, but not named in the email</span>
                  </div>
                  <div v-if="detail.message.bcc.length" class="address-line" data-testid="mail-bcc-header">
                    <span class="address-label">Bcc:</span>
                    <button type="button" class="link" @click="copy(detail.message.bcc.join(', '), 'Bcc')">
                      {{ detail.message.bcc.join(', ') }}
                    </button>
                    <span class="tag warn">Everyone can see this Bcc header</span>
                  </div>
                  <button
                    type="button"
                    class="link show-headers"
                    :aria-expanded="showHeaders"
                    @click="showHeaders = !showHeaders"
                  >
                    {{ showHeaders ? 'Hide headers' : 'Show headers' }}
                  </button>
                  <div v-if="showHeaders" class="detail-extra">
                    <div v-if="detail.message.replyTo.length" class="address-line">
                      <span class="address-label">Reply-To:</span><span>{{ detail.message.replyTo.join(', ') }}</span>
                    </div>
                    <div v-if="detail.envelope" class="envelope-note">
                      <strong>SMTP Envelope:</strong>
                      <span>From {{ detail.envelope.from || '<> (null reverse path)' }}</span>
                      ·
                      <span>To {{ detail.envelope.to?.join(', ') || '—' }}</span>
                    </div>
                    <div class="row wrap tag-row">
                      <label class="field-inline tag-field" title="Add tag">
                        <AppIcon name="tag" :size="15" />
                        <input
                          v-model="detailTag"
                          class="input compact-input"
                          type="text"
                          placeholder="Add tag"
                          aria-label="Add tag"
                          @keydown.enter="detailTag.trim() && setFlags([detail!.message.id], { addTag: detailTag.trim() })"
                        />
                      </label>
                      <button
                        type="button"
                        class="btn add-tag-btn"
                        :disabled="!detailTag.trim()"
                        aria-label="Add tag"
                        title="Add tag"
                        @click="setFlags([detail!.message.id], { addTag: detailTag.trim() })"
                      >
                        <AppIcon name="plus" :size="16" />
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
                  </div>
                </div>
                <div class="detail-received muted">
                  {{ new Date(detail.message.receivedAt).toLocaleString() }} · {{ bytes(detail.message.size) }} ·
                  {{ detail.message.encoding }}
                </div>
              </div>

              <div class="detail-tabs-wrap">
                <nav class="row wrap detail-tabs" role="tablist" aria-label="Email inspection views">
                  <button
                    v-for="t in detailTabs"
                    :key="t.id"
                    type="button"
                    class="detail-tab"
                    role="tab"
                    :aria-selected="detailTab === t.id"
                    :data-testid="`mail-detail-tab-${t.id}`"
                    @click="detailTab = t.id"
                  >
                    {{ t.label }}<span v-if="t.count" class="tab-count">{{ t.count }}</span>
                  </button>
                </nav>
                <label class="detail-tab-select-wrap">
                  <span class="sr">Choose inspection view</span>
                  <select v-model="detailTab" class="select detail-tab-select" aria-label="Inspection view">
                    <option v-for="t in detailTabs" :key="t.id" :value="t.id">
                      {{ t.label }}{{ t.count ? ` (${t.count})` : '' }}
                    </option>
                  </select>
                </label>
              </div>

              <div v-if="detailTab === 'preview'" class="row wrap preview-controls detail-toolbar">
                <div class="row device-group" role="group" aria-label="Preview width">
                  <button
                    v-for="d in emailDevices"
                    :key="d.id"
                    type="button"
                    class="device-btn"
                    :aria-pressed="previewWidth === d.width"
                    :aria-label="`${d.label} ${d.width}`"
                    :title="`${d.label} (${d.width} px)`"
                    @click="useDevice(d.width)"
                  >
                    <AppIcon :name="d.id" :size="17" />
                  </button>
                  <label class="field-inline" title="Custom width in pixels">
                    <AppIcon name="ruler" :size="15" />
                    <input
                      v-model.number="previewWidth"
                      class="input width-input"
                      type="number"
                      min="200"
                      max="2000"
                      aria-label="Custom width in pixels"
                    />
                  </label>
                </div>
                <label class="icon-option" title="Dark appearance">
                  <input v-model="previewDark" type="checkbox" aria-label="Dark appearance" />
                  <AppIcon name="contrast" :size="15" />
                </label>
                <label class="icon-option" :title="inlineLoading ? 'Loading embedded images…' : 'Show embedded images'">
                  <input
                    v-model="previewImages"
                    type="checkbox"
                    data-testid="mail-show-images"
                    :aria-label="inlineLoading ? 'Loading embedded images' : 'Show embedded images'"
                  />
                  <AppIcon name="image" :size="15" />
                </label>
                <label class="icon-option" title="Compare layout widths">
                  <input
                    v-model="compareWidths"
                    type="checkbox"
                    data-testid="mail-compare-widths"
                    aria-label="Compare layout widths"
                  />
                  <AppIcon name="compare" :size="15" />
                </label>
                <label class="field-inline" title="Preview zoom">
                  <span class="sr">Preview zoom</span>
                  <input v-model.number="zoom" type="range" min="25" max="150" step="5" aria-label="Preview zoom" />
                  <button type="button" class="link zoom-fit" title="Fit the email to the pane" @click="previewFit = true">
                    {{ zoom }}%
                  </button>
                </label>
                <label v-if="compareWidths" class="field-inline" title="Second width in pixels">
                  <AppIcon name="ruler" :size="15" />
                  <input
                    v-model.number="compareWidth"
                    class="input width-input"
                    type="number"
                    min="200"
                    max="2000"
                    aria-label="Second width in pixels"
                  />
                </label>
              </div>
            </header>

            <div
              class="detail-body scroll"
              :class="{ filled: detailTab === 'preview' }"
              role="region"
              aria-label="Email content"
              tabindex="0"
            >
              <template v-if="detailTab === 'preview'">
                <div v-if="previewResult?.truncated" class="note warn" role="note">
                  Preview shortened at 128,000 characters to stay responsive. Use <strong>Save EML…</strong> for the complete
                  file.
                </div>
                <div
                  v-if="previewResult && (previewResult.missingCids.length || previewResult.blockedCids.length)"
                  class="note warn"
                  role="note"
                >
                  <span v-if="previewResult.missingCids.length">
                    Missing embedded image ID(s): {{ previewResult.missingCids.join(', ') }}.
                  </span>
                  <span v-if="previewResult.blockedCids.length">
                    Blocked {{ previewResult.blockedCids.length }} image reference(s):
                    {{ previewResult.blockedCids.map((b) => b.reason).join(' ') }}
                  </span>
                </div>
                <div ref="previewPane" class="preview-pane">
                  <div v-if="!compareWidths" class="preview-scroll" role="region" aria-label="Rendered email" tabindex="0">
                    <MailFrame
                      label="Email HTML preview"
                      :html="previewResult?.html ?? ''"
                      :width="previewPx"
                      :zoom="zoom / 100"
                      :links="detail.links"
                      @copy="copyLink"
                    />
                  </div>
                  <div v-else class="preview-compare" role="region" aria-label="Email layout width comparison" tabindex="0">
                    <div v-for="w in [previewPx, comparePx]" :key="w" class="compare-column">
                      <strong>{{ w }} px</strong>
                      <MailFrame
                        label="Email HTML preview comparison"
                        :html="previewResult?.html ?? ''"
                        :width="w"
                        :zoom="zoom / 100"
                        :links="detail.links"
                        @copy="copyLink"
                      />
                    </div>
                  </div>
                </div>
                <p class="hint">
                  Approximate local layout only. Links are copy-only and never open externally. Remote images, scripts, forms and
                  tracking pixels stay blocked; a light/dark switch is not an email-client compatibility test.
                </p>
              </template>
              <pre v-else-if="detailTab === 'text'" class="code-card selectable" data-testid="mail-plain-text">{{
                detail.text || 'No plain-text part.'
              }}</pre>
              <!-- prettier-ignore -->
              <pre v-else-if="detailTab === 'html'" class="code-card selectable" data-testid="mail-source">{{ sourceParts[0] || (sourceLine ? '' : 'No HTML part.') }}<mark v-if="sourceLine" ref="sourceMark">{{ sourceParts[1] || ' ' }}</mark>{{ sourceParts[2] }}</pre>
              <template v-else-if="detailTab === 'headers'">
                <section class="card stack" aria-label="SMTP transaction">
                  <h3>SMTP transaction</h3>
                  <p class="hint">Said by the sending program before the email itself. Mail apps do not show it.</p>
                  <table class="mail-table boxed" data-testid="mail-transaction">
                    <thead>
                      <tr>
                        <th>Name</th>
                        <th>Value</th>
                        <th><span class="sr">Copy</span></th>
                      </tr>
                    </thead>
                    <tbody>
                      <tr v-for="(t, i) in transaction" :key="i">
                        <td>{{ t.name }}</td>
                        <td class="wrap-cell">
                          {{ t.value }}
                          <span v-if="t.note" class="tag good" title="Received it, but not named in the email">{{ t.note }}</span>
                        </td>
                        <td>
                          <button type="button" class="btn small" :aria-label="`Copy ${t.name}`" @click="copy(t.value, t.name)">
                            Copy
                          </button>
                        </td>
                      </tr>
                    </tbody>
                  </table>
                </section>
                <section class="card stack" aria-label="Email headers">
                  <h3>Email headers</h3>
                  <p class="hint">As they arrived. A real mail server may add or change some on the way.</p>
                  <table class="mail-table boxed" data-testid="mail-headers">
                    <thead>
                      <tr>
                        <th>Name</th>
                        <th>Value</th>
                        <th><span class="sr">Copy</span></th>
                      </tr>
                    </thead>
                    <tbody>
                      <tr v-for="(h, i) in detail.headers" :key="`${h.name}-${i}`">
                        <td>{{ h.name }}</td>
                        <td class="wrap-cell">{{ h.value }}</td>
                        <td>
                          <button type="button" class="btn small" :aria-label="`Copy ${h.name}`" @click="copy(h.value, h.name)">
                            Copy
                          </button>
                        </td>
                      </tr>
                    </tbody>
                  </table>
                </section>
              </template>
              <template v-else-if="detailTab === 'raw'">
                <p class="hint">
                  Display copy of the captured message. Use <strong>Save EML…</strong> for the exact original bytes.
                </p>
                <pre class="code-card selectable">{{ detail.raw }}</pre>
              </template>
              <template v-else-if="detailTab === 'spam'">
                <MailSpam :report="spam.report" :state="spam.state" @again="checkSpam" />
              </template>
              <template v-else-if="detailTab === 'checks'">
                <MailSupport :found="usedFeatures" @line="showLine" />
                <section
                  v-if="detail.validation.length || detail.parseWarnings?.length || oddLinks.length"
                  class="card stack"
                  aria-label="Other checks"
                >
                  <h3>Other checks</h3>
                  <ul class="other-checks">
                    <li v-for="(v, i) in detail.validation" :key="`${v.code}-${i}`">
                      <strong>{{ v.title }}</strong><span>{{ v.next }}</span>
                    </li>
                    <li v-for="(l, i) in oddLinks" :key="`link-${i}`">
                      <strong>{{ l.note }}</strong><span class="wrap-cell"
                        ><code>{{ l.url }}</code
                        ><template v-if="l.text"> · shown as “{{ l.text }}”</template></span
                      >
                      <button type="button" class="btn small" @click="copy(linkAddress(l.url), 'link')">Copy target</button>
                    </li>
                    <li v-for="(w, i) in detail.parseWarnings" :key="`part-${i}`">
                      <strong>Reading the email</strong><span>{{ w }}</span>
                    </li>
                  </ul>
                </section>
              </template>
              <template v-else>
                <div class="tool-section">
                  <h4>Verification codes and OTPs</h4>
                  <p class="hint">Values are preserved as exact strings (including leading zeros). Copying is manual only.</p>
                  <p v-if="!detail.verificationCodes.length" class="hint">No high-confidence verification codes found.</p>
                  <div v-for="c in detail.verificationCodes" :key="c" class="row">
                    <code class="code-pill">{{ c }}</code>
                    <button type="button" class="btn" @click="copy(c, 'verification code')">Copy code</button>
                  </div>
                </div>
                <div v-if="detail.uncertainCodes?.length" class="tool-section">
                  <h4>Uncertain numeric matches</h4>
                  <p class="hint">These numbers look like long codes or card-like sequences and may not be OTPs.</p>
                  <div v-for="c in detail.uncertainCodes" :key="c" class="row">
                    <code class="code-pill">{{ c }}</code>
                    <button type="button" class="btn" @click="copy(c, 'number')">Copy</button>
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
                  Captured locally at {{ new Date(detail.message.receivedAt).toLocaleString() }}. Never delivered.
                </p>
              </template>
              <ul
                v-if="files.length && (detailTab === 'preview' || detailTab === 'text')"
                class="mail-files"
                aria-label="Attachments"
                data-testid="mail-files"
              >
                <li v-for="a in files" :key="a.index" class="mail-file">
                  <button
                    type="button"
                    class="mail-file-open"
                    :aria-label="`Preview ${a.filename}`"
                    :title="`Preview ${a.filename}`"
                    @click="openAttachmentPreview(a, $event)"
                  >
                    <span class="mail-file-icon"><AppIcon :name="fileIcon(a)" :size="18" /></span>
                    <span class="mail-file-text">
                      <span class="clip">{{ a.filename }}</span>
                      <span class="hint">{{ bytes(a.size) }}</span>
                    </span>
                  </button>
                  <button
                    type="button"
                    class="icon-btn"
                    :aria-label="`Save ${a.filename} as…`"
                    :title="`Save ${a.filename} as…`"
                    @click="saveAttachment(a)"
                  >
                    <AppIcon name="save" :size="16" />
                  </button>
                </li>
              </ul>
            </div>
          </template>
        </div>
      </div>
    </section>

    <!-- CONNECTION SETUP -->
    <section v-else-if="section === 'setup'" class="panel-section scroll" aria-label="Connection setup">
      <div v-if="!editing || !project" class="empty-state">Loading…</div>
      <template v-else>
        <!-- Step 1: Start capture -->
        <div class="card stack">
          <div class="row wrap">
            <h3>1. Start local capture</h3>
            <span class="hint">Plain local SMTP on loopback only (no TLS/STARTTLS). Messages are never delivered.</span>
          </div>
          <div class="service-grid">
            <div class="service-tile">
              <div>
                <strong>SMTP capture</strong>
                <div class="hint">
                  {{ status?.smtpRunning ? status.smtpAddress : formatHostPort(project.smtpHost, project.smtpPort) }}
                </div>
                <div v-if="status?.smtpError" class="hint err-text">{{ status.smtpError }}</div>
              </div>
              <button type="button" class="btn" :disabled="busy" @click="toggleSmtp">
                {{ status?.smtpRunning ? 'Stop SMTP' : 'Start SMTP' }}
              </button>
            </div>
            <div class="service-tile">
              <div>
                <strong>Local REST API</strong>
                <div class="hint">
                  {{
                    !project.apiEnabled
                      ? 'Disabled for this project'
                      : status?.apiRunning
                        ? status.apiAddress
                        : formatApiUrl(project.apiHost, project.apiPort)
                  }}
                </div>
                <div v-if="status?.apiError" class="hint err-text">{{ status.apiError }}</div>
              </div>
              <button type="button" class="btn" :disabled="busy || !project.apiEnabled" @click="toggleApi">
                {{ !project.apiEnabled ? 'Disabled' : status?.apiRunning ? 'Stop API' : 'Start API' }}
              </button>
            </div>
          </div>
          <p class="hint">
            The REST API has no separate token while running on loopback; another program on this computer can read or change
            captured mail. SMTP authentication does not secure REST.
          </p>
        </div>

        <!-- Step 2: Copy configuration -->
        <div class="card stack">
          <div class="row wrap">
            <h3>2. Copy configuration</h3>
            <span class="hint">Generated from your saved active settings — never from production credentials.</span>
          </div>
          <div class="row wrap example-picker">
            <label class="label" for="mail-example">Setup for</label>
            <select id="mail-example" v-model="selectedExample" class="select">
              <option v-for="ex in allExamples" :key="ex.id" :value="ex.id">{{ ex.title }}</option>
            </select>
            <label v-if="project.authRequired" class="check-row">
              <input v-model="showSecrets" type="checkbox" /><span>Show secret</span>
            </label>
            <button type="button" class="btn" @click="copy(rawExampleCode(false), 'configuration')">Copy configuration</button>
            <button
              v-if="project.authRequired || (project.smtpUser && project.smtpPassword)"
              type="button"
              class="btn"
              @click="copy(rawExampleCode(true), 'configuration with credentials')"
            >
              Copy with credentials
            </button>
          </div>
          <p v-if="currentExample?.note" class="hint">{{ currentExample.note }}</p>
          <pre class="code-card selectable" data-testid="mail-example-code">{{ currentExample?.code }}</pre>
        </div>

        <!-- Step 3: Verify sample -->
        <div class="card stack">
          <div class="row wrap">
            <h3>3. Verify with a synthetic sample</h3>
            <span class="hint">Tests the project's own loopback listeners using reserved @example.test addresses.</span>
          </div>
          <div class="row wrap">
            <label class="label" for="mail-sample-to">Sample to</label>
            <input id="mail-sample-to" v-model="sampleTo" class="input compact-input" type="email" />
            <button
              type="button"
              class="btn primary"
              :disabled="busy || !project"
              data-testid="mail-send-sample"
              @click="sendSample"
            >
              Send sample email
            </button>
            <button type="button" class="btn" :disabled="busy || !project" @click="testConnection">Test SMTP</button>
            <button type="button" class="btn" :disabled="busy || !project.apiEnabled" @click="testApiConnection">Test API</button>
          </div>
          <div
            v-if="sampleResult"
            class="note"
            :class="{ warn: !sampleResult.accepted || sampleResult.simulationAffected }"
            role="status"
          >
            <strong>{{ sampleResult.accepted ? 'Sample captured' : 'Sample not captured' }}:</strong>
            {{ sampleResult.message }}
          </div>
          <div v-if="testResult" class="note" :class="{ warn: !testResult.ok }" role="status">
            <div>
              <strong>SMTP {{ testResult.ok ? 'OK' : 'failed' }}:</strong> {{ testResult.message }}
              <ul>
                <li v-for="(s, i) in testResult.steps" :key="i">{{ s }}</li>
              </ul>
            </div>
          </div>
          <div v-if="apiTestResult" class="note" :class="{ warn: !apiTestResult.ok }" role="status">
            <div>
              <strong>API {{ apiTestResult.ok ? 'OK' : 'failed' }}:</strong> {{ apiTestResult.message }}
              <ul>
                <li v-for="(s, i) in apiTestResult.steps" :key="i">{{ s }}</li>
              </ul>
            </div>
          </div>
        </div>

        <!-- Project & settings editor -->
        <div class="card stack">
          <div class="row wrap">
            <h3>Project settings</h3>
            <span v-if="dirty" class="tag warn">Draft differs from saved values</span>
          </div>
          <div class="form-grid essentials">
            <label class="field"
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
                >Require SMTP authentication (PLAIN / LOGIN)</span
              ></label
            >
            <label class="check-row"
              ><input v-model="editing.apiEnabled" type="checkbox" @change="markDirty" /><span>Enable local REST API</span></label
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
              Save and apply
            </button>
            <button type="button" class="btn quiet" :disabled="busy || !dirty" @click="discardDraft">Discard</button>
          </div>

          <details class="advanced-settings">
            <summary>Advanced settings, retention and projects</summary>
            <div class="stack advanced-body">
              <div class="form-grid">
                <label class="field"
                  ><span class="label">Identification colour</span
                  ><input v-model="editing.color" class="input" type="color" @input="markDirty"
                /></label>
                <label class="field"
                  ><span class="label">Local API host</span
                  ><input v-model="editing.apiHost" class="input" type="text" :disabled="!editing.apiEnabled" @input="markDirty"
                /></label>
                <label class="field"
                  ><span class="label">Local API port</span
                  ><input
                    v-model.number="editing.apiPort"
                    class="input"
                    type="number"
                    min="1"
                    max="65535"
                    :disabled="!editing.apiEnabled"
                    @input="markDirty"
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
                  ><span class="label">Keep at most (messages, 0 = unlimited)</span
                  ><input
                    v-model.number="editing.maxMessages"
                    class="input"
                    type="number"
                    min="0"
                    max="1000000"
                    @input="markDirty"
                /></label>
                <label class="field"
                  ><span class="label">Max total bytes (0 = unlimited)</span
                  ><input v-model.number="editing.maxBytes" class="input" type="number" min="0" @input="markDirty"
                /></label>
                <label class="field"
                  ><span class="label">Max attempt history (0 = unlimited)</span
                  ><input
                    v-model.number="editing.maxAttempts"
                    class="input"
                    type="number"
                    min="0"
                    max="1000000"
                    @input="markDirty"
                /></label>
              </div>
              <div class="row wrap">
                <label class="check-row"
                  ><input v-model="editing.protectStarred" type="checkbox" @change="markDirty" /><span
                    >Protect starred messages from automatic retention</span
                  ></label
                >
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
                <label v-if="editing.notifications" class="check-row"
                  ><input v-model="editing.notificationDetails" type="checkbox" @change="markDirty" /><span
                    >Show sender and subject in notifications (less private)</span
                  ></label
                >
              </div>
              <div
                v-if="
                  retentionPreview &&
                  (retentionPreview.willDeleteCount || retentionPreview.willTrimAttempts || retentionPreview.protectedStarred)
                "
                class="note warn"
              >
                Saving these retention rules will remove
                <strong>{{ retentionPreview.willDeleteCount }}</strong> message(s) ({{ bytes(retentionPreview.willDeleteBytes) }})
                and <strong>{{ retentionPreview.willTrimAttempts }}</strong> attempt record(s).
                <span v-if="retentionPreview.protectedStarred">
                  {{ retentionPreview.protectedStarred }} starred message(s) will be kept.
                </span>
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

          <details v-if="cleanupExamples.length" class="advanced-settings destructive-section">
            <summary>Advanced destructive cleanup commands ({{ project.name }})</summary>
            <div class="stack advanced-body">
              <p class="hint">
                These commands permanently delete all messages in <strong>{{ project.name }}</strong>. They are kept out of the
                quick-start setup examples to prevent accidental data loss.
              </p>
              <div v-for="ex in cleanupExamples" :key="ex.id" class="stack">
                <div class="code-head">
                  <strong>{{ ex.title }}</strong>
                  <button type="button" class="btn" @click="copy(ex.code, ex.title)">Copy</button>
                </div>
                <p class="hint">{{ ex.note }}</p>
                <pre class="code-card selectable">{{ ex.code }}</pre>
              </div>
            </div>
          </details>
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
            Rules apply in order to this project's local SMTP listener only and never send retries externally. Leave match fields
            empty to match everyone. Subject matching is unavailable during AUTH and moves Recipient rejections to DATA.
          </p>
          <div class="row wrap">
            <button type="button" class="btn" @click="addSimulation({ kind: 'retryThenSuccess', failTimes: 1 })">
              Preset: 451 retry once
            </button>
            <button type="button" class="btn" @click="addSimulation({ kind: 'recipientRejection', failTimes: undefined })">
              Preset: reject recipient (550)
            </button>
            <button type="button" class="btn" @click="addSimulation({ kind: 'slowResponse', delayMs: 2000 })">
              Preset: slow response (2s)
            </button>
            <button type="button" class="btn" @click="addSimulation({ kind: 'connectionInterruption', failTimes: 1 })">
              Preset: drop connection
            </button>
          </div>
          <div v-if="!editing.simulations.length" class="muted">
            No failure simulations configured. Normal capture mode is active.
          </div>
          <div v-for="(r, i) in editing.simulations" :key="r.id" class="sim-card stack">
            <div class="row wrap">
              <span class="tag">#{{ i + 1 }}</span>
              <label class="check-row">
                <input v-model="r.enabled" type="checkbox" @change="markDirty" /><span>Enabled</span>
              </label>
              <select v-model="r.kind" class="select grow" aria-label="Failure scenario" @change="markDirty">
                <option v-for="k in simulationKinds" :key="k.value" :value="k.value">{{ k.label }}</option>
              </select>
              <span v-if="simStat(r.id)" class="tag">Stage: {{ simStat(r.id)!.stage }}</span>
              <span v-if="simStat(r.id)" class="tag">Matched: {{ simStat(r.id)!.matchedCount }}</span>
              <span v-if="simStat(r.id)?.remainingFailures !== undefined" class="tag">
                Remaining: {{ simStat(r.id)!.remainingFailures }}
              </span>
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
            <p v-if="r.kind === 'authenticationFailure'" class="hint">
              Runs at AUTH stage. Recipient and subject are not known yet, so those filters are disabled.
            </p>
            <p v-if="r.kind === 'recipientRejection' && r.matchSubject.trim()" class="hint">
              Because a subject filter is set, this rule runs after DATA instead of at RCPT.
            </p>
            <p v-if="simStat(r.id)?.warning" class="hint err-text">{{ simStat(r.id)!.warning }}</p>
            <div class="form-grid four">
              <label class="field"
                ><span class="label">Sender contains</span
                ><input v-model="r.matchSender" class="input" type="text" @input="markDirty"
              /></label>
              <label class="field"
                ><span class="label">Recipient contains</span
                ><input
                  v-model="r.matchRecipient"
                  class="input"
                  type="text"
                  :disabled="r.kind === 'authenticationFailure'"
                  @input="markDirty"
              /></label>
              <label class="field"
                ><span class="label">Subject contains</span
                ><input
                  v-model="r.matchSubject"
                  class="input"
                  type="text"
                  :disabled="r.kind === 'authenticationFailure'"
                  @input="markDirty"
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
            <button type="button" class="btn" @click="addSimulation()">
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
                <th>Source</th>
                <th>Outcome</th>
                <th>Code</th>
                <th>Reason</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="a in attempts" :key="a.id">
                <td>{{ new Date(a.at).toLocaleString() }}</td>
                <td class="wrap-cell">{{ a.envelopeFrom || '—' }} → {{ a.recipients.join(', ') || '—' }}</td>
                <td class="wrap-cell">{{ redactForUi(a.subject || '—') }}</td>
                <td>
                  <span class="tag">{{ a.ruleId ? 'Simulated' : 'Service' }}</span>
                </td>
                <td>
                  <span class="tag" :class="a.outcome === 'accepted' ? 'good' : 'warn'">{{ a.outcome }}</span>
                </td>
                <td>{{ a.code || '—' }}</td>
                <td class="wrap-cell">{{ redactForUi(a.reason) }}</td>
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
          <span class="label">Project captured</span><strong>{{ stats?.totalMessages ?? 0 }}</strong>
        </div>
        <div class="stat-card">
          <span class="label">Today (all projects)</span><strong>{{ overview?.todayMessages ?? 0 }}</strong>
        </div>
        <div class="stat-card">
          <span class="label">Active projects</span><strong>{{ overview?.activeProjects ?? 0 }}</strong>
        </div>
        <div class="stat-card">
          <span class="label">Accepted attempts</span><strong>{{ stats?.acceptedAttempts ?? 0 }}</strong>
        </div>
        <div class="stat-card">
          <span class="label">Rejected attempts</span><strong>{{ stats?.rejectedAttempts ?? 0 }}</strong>
        </div>
        <div class="stat-card">
          <span class="label">Repeated messages</span><strong>{{ stats?.duplicates ?? 0 }}</strong>
        </div>
        <div class="stat-card">
          <span class="label">Storage used</span><strong>{{ bytes(overview?.storageBytes ?? 0) }}</strong>
        </div>
        <div class="stat-card">
          <span class="label">Total captured</span><strong>{{ overview?.totalMessages ?? 0 }}</strong>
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
        <h3>Recent activity (redacted)</h3>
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
              <td class="wrap-cell">{{ redactForUi(a.subject || '—') }}</td>
              <td>
                <span class="tag" :class="a.outcome === 'accepted' ? 'good' : 'warn'">
                  {{ a.ruleId ? 'Simulated · ' : '' }}{{ a.outcome }} {{ a.code || '' }}
                </span>
                {{ redactForUi(a.reason) }}
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <div class="card stack">
        <h3>Storage and cleanup</h3>
        <div v-if="project && stats" class="info-grid">
          <div>
            <span class="label">Project</span><span>{{ project.name }}</span>
          </div>
          <div>
            <span class="label">Last captured</span
            ><span>{{ stats.lastCapturedAt ? new Date(stats.lastCapturedAt).toLocaleString() : 'Never' }}</span>
          </div>
          <div>
            <span class="label">Retention</span
            ><span>{{ project.retentionDays ? `${project.retentionDays} days` : 'Keep forever' }}</span>
          </div>
          <div>
            <span class="label">Maximum messages</span><span>{{ project.maxMessages || 'Unlimited' }}</span>
          </div>
          <div>
            <span class="label">Byte quota</span><span>{{ project.maxBytes ? bytes(project.maxBytes) : 'Unlimited' }}</span>
          </div>
          <div>
            <span class="label">Starred protection</span><span>{{ project.protectStarred ? 'Protected' : 'Not protected' }}</span>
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
            ><span>{{
              !project.apiEnabled ? 'Disabled' : status?.apiRunning ? status.apiAddress : status?.apiError || 'Stopped'
            }}</span>
          </div>
        </div>
        <div class="row wrap">
          <button type="button" class="btn danger" :disabled="!stats?.totalMessages" @click="askClearInbox">
            Clear messages ({{ stats?.totalMessages ?? 0 }})
          </button>
          <button type="button" class="btn danger" :disabled="!stats?.attemptCount" @click="askClearAttempts">
            Clear attempts ({{ stats?.attemptCount ?? 0 }})
          </button>
          <button type="button" class="btn danger" @click="askDeleteProject">Delete project</button>
        </div>
        <p class="hint">
          Clearing messages keeps attempt history and checkpoint counters. Clearing attempts resets simulation counters. Deleting
          a project removes messages, attachments, attempts and settings for that project only.
        </p>
        <ul class="trouble-list">
          <li>
            If another program uses port <code>1025</code> or <code>8025</code>, stop that program or choose different ports in
            Connection setup.
          </li>
          <li>
            QuireHut binds to loopback only and never listens on <code>0.0.0.0</code>. On Linux, run containers with
            <code>--network host</code>; on macOS/Windows Docker Desktop, use <code>host.docker.internal</code> only if your
            runtime routes it to host loopback.
          </li>
          <li>Captured emails stay in local SQLite under the QuireHut configuration folder and survive restarts.</li>
          <li>No captured message is ever forwarded to a real address.</li>
        </ul>
      </div>
    </section>

    <!-- Attachment Preview Modal -->
    <ModalDialog
      v-if="attachmentLoading || attachmentPreview || attachmentError"
      wide
      :title="attachmentPreview?.filename || 'Attachment preview'"
      @close="closeAttachmentPreview"
    >
      <div v-if="attachmentLoading" class="empty-state">Loading attachment…</div>
      <template v-else-if="attachmentPreview">
        <div class="attachment-bar">
          <span class="tag">{{ attachmentPreview.detectedType }}</span>
          <span v-if="attachmentPreview.detectedType !== attachmentPreview.contentType" class="tag warn">
            Declared: {{ attachmentPreview.contentType }}
          </span>
          <span class="tag">{{ bytes(attachmentPreview.size) }}</span>
          <span v-if="attachmentPreview.width && attachmentPreview.height" class="tag">
            {{ attachmentPreview.width }} × {{ attachmentPreview.height }} px
          </span>
          <div v-if="attachmentPreview.dataUrl || pdfPageCount" class="attachment-controls">
            <template v-if="pdfPageCount > 1">
              <button
                type="button"
                class="icon-btn"
                aria-label="Previous page"
                title="Previous page"
                :disabled="pdfLoading || pdfPage <= 0"
                @click="stepPdfPage(-1)"
              >
                <AppIcon name="left" :size="17" />
              </button>
              <span aria-live="polite">Page {{ pdfPage + 1 }} of {{ pdfPageCount }}</span>
              <button
                type="button"
                class="icon-btn"
                aria-label="Next page"
                title="Next page"
                :disabled="pdfLoading || pdfPage + 1 >= pdfPageCount"
                @click="stepPdfPage(1)"
              >
                <AppIcon name="chevron" :size="17" />
              </button>
            </template>
            <input v-model.number="attachmentZoom" type="range" min="25" max="300" step="25" aria-label="Attachment zoom" />
            <span class="attachment-percent">{{ attachmentZoom }}%</span>
            <div class="attachment-fit" role="group" aria-label="Size">
              <button
                type="button"
                class="btn"
                :aria-pressed="!attachmentWide && attachmentZoom === 100"
                @click="showAttachment(false)"
              >
                Whole {{ pdfPageCount ? 'page' : 'picture' }}
              </button>
              <button
                type="button"
                class="btn"
                :aria-pressed="attachmentWide && attachmentZoom === 100"
                @click="showAttachment(true)"
              >
                Full width
              </button>
            </div>
          </div>
        </div>
        <p v-if="attachmentPreview.reason" class="note warn">{{ attachmentPreview.reason }}</p>
        <p v-if="attachmentError" class="note warn" role="alert">{{ attachmentError }}</p>

        <div
          v-if="shownPicture"
          class="attachment-stage"
          :class="{ busy: pdfLoading }"
          role="region"
          aria-label="Attachment"
          tabindex="0"
          data-testid="mail-attachment-stage"
        >
          <img :src="shownPicture.src" :alt="shownPicture.alt" :style="shownPicture.style" />
        </div>
        <div v-else-if="pdfLoading" class="empty-state">Drawing the page…</div>

        <pre
          v-else-if="
            (attachmentPreview.previewKind === 'text' ||
              attachmentPreview.previewKind === 'json' ||
              attachmentPreview.previewKind === 'csv') &&
            attachmentPreview.textPreview !== undefined
          "
          class="code-card selectable attachment-text"
          >{{ attachmentPreview.textPreview }}</pre>

        <div class="row dialog-actions attachment-actions">
          <span v-if="attachmentPreview.previewKind === 'pdf'" class="hint">Scripts and links in the PDF stay off here.</span>
          <button type="button" class="btn" @click="saveAttachment(attachmentPreview)">
            <AppIcon name="save" :size="15" />Save as…
          </button>
          <button type="button" class="btn primary" @click="closeAttachmentPreview">Close</button>
        </div>
      </template>
      <template v-else-if="attachmentError">
        <p class="note warn" role="alert">{{ attachmentError }}</p>
        <div class="row dialog-actions">
          <button type="button" class="btn primary" @click="closeAttachmentPreview">Close</button>
        </div>
      </template>
    </ModalDialog>

    <!-- Unsaved changes dialog before project switch -->
    <ModalDialog v-if="pendingProjectSwitch" title="Unsaved settings changes" @close="resolvePendingSwitch('cancel')">
      <p class="muted">Save your changes before switching projects, or discard them?</p>
      <div class="row dialog-actions">
        <button type="button" class="btn" @click="resolvePendingSwitch('cancel')">Cancel</button>
        <button type="button" class="btn danger" @click="resolvePendingSwitch('discard')">Discard</button>
        <button type="button" class="btn primary" @click="resolvePendingSwitch('save')">Save and apply</button>
      </div>
    </ModalDialog>

    <!-- Destructive confirmation dialog -->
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
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 12px;
  height: 100%;
  min-height: 0;
  overflow: hidden;
}
.email-sandbox input[type='checkbox'],
.email-sandbox input[type='range'] {
  accent-color: var(--action);
}
.email-sandbox .label {
  font-weight: 500;
}
/* Red fills are for the last question. Before that, a red word is enough. */
.email-sandbox .btn.danger {
  border-color: color-mix(in srgb, var(--danger) 32%, var(--line));
  background: var(--raised);
  color: var(--danger);
}
.email-sandbox .btn.danger:hover:not(:disabled) {
  background: var(--danger-tint);
}
.dialog-actions .btn.danger,
.dialog-actions .btn.danger:hover:not(:disabled) {
  border-color: transparent;
  background: var(--danger);
  color: var(--panel);
}
.wrap {
  flex-wrap: wrap;
}
.mail-top {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px 12px;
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
  min-width: 160px;
  max-width: 260px;
}
.status-row {
  gap: 0;
  min-height: 34px;
  padding: 0 4px;
  border: 1px solid var(--line);
  border-radius: 999px;
  background: var(--panel);
}
.status-pill,
.status-sub {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 0 11px;
  font-size: 12.5px;
  white-space: nowrap;
  color: var(--muted);
}
.status-pill {
  color: var(--ink);
}
.status-sub {
  border-left: 1px solid var(--line);
}
.status-pill::before {
  content: '';
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--line-strong);
}
.status-pill.on::before {
  background: var(--qh-mint);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--qh-mint) 28%, transparent);
}
.status-pill.conflict::before {
  background: var(--qh-amber);
}
.status-pill.conflict,
.status-sub.err {
  color: var(--warn);
}
.mail-sim-banner,
.mail-dirty-banner {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0;
}
.mail-nav {
  display: flex;
  gap: 2px;
  margin-left: auto;
  padding: 3px;
  border-radius: 11px;
  background: var(--sunken);
}
.mail-tab {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-width: 40px;
  min-height: 32px;
  padding: 0 10px;
  border-radius: 8px;
  color: var(--muted);
  transition:
    background var(--fast),
    color var(--fast);
}
.mail-tab:hover {
  color: var(--ink);
}
.mail-tab[aria-pressed='true'] {
  background: var(--raised);
  color: var(--action);
  box-shadow: var(--shadow-1);
}
.nav-count {
  min-width: 18px;
  padding: 0 5px;
  border-radius: 999px;
  background: var(--action);
  color: var(--on-action);
  font-size: 11px;
  line-height: 18px;
  text-align: center;
}
.nav-count.warn-count {
  background: var(--warn);
  color: var(--panel);
}
.mail-toast {
  position: absolute;
  bottom: 18px;
  left: 50%;
  z-index: 5;
  display: flex;
  align-items: center;
  gap: 8px;
  max-width: calc(100% - 32px);
  margin: 0;
  padding: 10px 16px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--raised);
  box-shadow: var(--shadow-3);
  font-size: 13px;
  transform: translateX(-50%);
}
.mail-toast svg {
  flex: none;
  color: var(--action);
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
  gap: 8px;
  flex: 1 1 auto;
  min-height: 0;
}
.mail-toolbar {
  gap: 8px;
  padding: 12px 12px 8px;
  border-bottom: 1px solid var(--line);
}
.mail-tools {
  gap: 2px;
}
.mail-search {
  position: relative;
  display: flex;
  align-items: center;
  min-width: 0;
}
.mail-search svg {
  position: absolute;
  left: 10px;
  color: var(--muted);
  pointer-events: none;
}
.mail-search .input {
  min-height: 36px;
  padding-left: 34px;
  border-radius: 10px;
  border-color: transparent;
  background: var(--sunken);
}
.btn.tool-icon {
  width: 34px;
  min-height: 32px;
  padding: 0;
  border-color: transparent;
  background: transparent;
  box-shadow: none;
  color: var(--muted);
}
.btn.tool-icon:hover:not(:disabled) {
  background: var(--sunken);
  color: var(--ink);
}
.btn.tool-icon[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.email-sandbox .btn.tool-icon.danger {
  background: transparent;
  border-color: transparent;
  color: var(--muted);
}
.email-sandbox .btn.tool-icon.danger:hover:not(:disabled) {
  background: var(--danger-tint);
  color: var(--danger);
}
.tools-spacer {
  flex: 1 1 auto;
}
.service-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
  gap: 10px;
}
.service-tile {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 12px 14px;
  border-radius: 12px;
  background: var(--sunken);
}
.err-text {
  color: var(--warn);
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
.destructive-section summary {
  color: var(--warn);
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
.preview-controls,
.preview-controls {
  align-items: center;
}
.device-group {
  gap: 2px;
  padding: 3px;
  border-radius: 10px;
  background: var(--sunken);
}
.device-btn {
  display: grid;
  place-items: center;
  width: 32px;
  height: 26px;
  border-radius: 7px;
  color: var(--muted);
}
.device-btn:hover {
  color: var(--ink);
}
.device-btn[aria-pressed='true'] {
  background: var(--raised);
  color: var(--action);
  box-shadow: var(--shadow-1);
}
.zoom-fit {
  min-width: 40px;
  font-size: 12.5px;
  font-variant-numeric: tabular-nums;
  text-align: right;
}
.preview-controls input[type='range'] {
  width: 84px;
}
.icon-option {
  position: relative;
  display: grid;
  place-items: center;
  width: 34px;
  height: 32px;
  border-radius: 8px;
  color: var(--muted);
  cursor: pointer;
}
.icon-option:hover {
  background: var(--sunken);
  color: var(--ink);
}
.icon-option input {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  margin: 0;
  opacity: 0;
  cursor: pointer;
}
.icon-option:has(input:checked) {
  background: var(--tint);
  color: var(--tint-ink);
}
.icon-option:has(input:focus-visible) {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}
.tag-row {
  gap: 6px;
  align-items: center;
}
.tag-field {
  color: var(--muted);
}
.add-tag-btn {
  padding: 0 10px;
}
.inbox-layout {
  display: grid;
  grid-template-columns: minmax(240px, var(--mail-list-width, 320px)) 5px minmax(0, 1fr);
  grid-template-rows: minmax(0, 1fr);
  min-height: 0;
  flex: 1 1 auto;
  overflow: hidden;
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--panel);
  box-shadow: var(--shadow-1);
}
.mail-side {
  display: flex;
  flex-direction: column;
  gap: 0;
  min-width: 0;
  min-height: 0;
  background: var(--panel);
}
.split-resizer {
  cursor: col-resize;
  border-left: 1px solid var(--line);
  background: transparent;
}
.split-resizer:hover,
.split-resizer:focus-visible {
  background: var(--line);
  outline: none;
}
.mail-list,
.message-detail {
  min-height: 0;
  border: 0;
  border-radius: 0;
  background: var(--panel);
}
.mail-list {
  flex: 1 1 auto;
  overflow: auto;
  padding: 6px;
  position: relative;
  scrollbar-width: thin;
  scrollbar-color: var(--line-strong) transparent;
}
.message-detail {
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.new-msg-pill {
  position: sticky;
  top: 2px;
  z-index: 2;
  width: 100%;
  margin: 2px 0 6px;
}
.mail-row {
  display: flex;
  gap: 8px;
  align-items: center;
  padding: 0 0 0 10px;
  border-radius: 10px;
}
.mail-row + .mail-row {
  margin-top: 2px;
}
.mail-row:hover {
  background: var(--sunken);
}
.mail-row.active {
  background: var(--tint);
}
.mail-row > input[type='checkbox'] {
  flex: none;
  width: 16px;
  height: 16px;
  margin: 0;
}
.mail-row.unread .subject,
.mail-row.unread .from {
  color: var(--ink);
  font-weight: 600;
}
.mail-row-main {
  display: flex;
  align-items: flex-start;
  gap: 11px;
  flex: 1;
  min-width: 0;
  padding: 11px 10px 11px 0;
  border-radius: 10px;
  text-align: left;
  cursor: pointer;
}
.mail-row-text {
  display: grid;
  gap: 2px;
  flex: 1;
  min-width: 0;
}
.mail-line {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.avatar {
  --tone: var(--qh-mint);
  display: grid;
  place-items: center;
  flex: none;
  width: 36px;
  height: 36px;
  border-radius: 50%;
  background: color-mix(in srgb, var(--tone) 24%, var(--panel));
  color: color-mix(in srgb, var(--tone) 34%, var(--ink));
  font-size: 14px;
  font-weight: 600;
}
.avatar.big {
  width: 42px;
  height: 42px;
  font-size: 16px;
}
.tone-1 {
  --tone: var(--qh-amber);
}
.tone-2 {
  --tone: #6d83a8;
}
.tone-3 {
  --tone: #17917c;
}
.tone-4 {
  --tone: #a9bd3f;
}
.starred {
  flex: none;
  fill: var(--qh-amber);
  color: var(--qh-amber);
}
.flag {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  flex: none;
  font-size: 11.5px;
}
.to-line .clip,
.subject,
.from {
  flex: 1;
}
.unread-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--action);
  flex: none;
}
.date {
  flex: none;
  font-size: 11.5px;
  white-space: nowrap;
  color: var(--muted);
}
.subject,
.from {
  font-size: 13.5px;
  line-height: 19px;
}
.subject {
  color: var(--muted);
}
.to-line {
  font-size: 12px;
  line-height: 17px;
  color: var(--muted);
}
.meta-line {
  gap: 4px;
  margin-top: 3px;
}
.tag {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 1px 8px;
  border-radius: 999px;
  background: var(--sunken);
  font-size: 11.5px;
  line-height: 18px;
  color: var(--muted);
}
.tag.good {
  background: var(--tint);
  color: var(--tint-ink);
}
.tag.warn,
.tag.conflict {
  background: var(--warn-tint);
  color: var(--warn);
}
.tag.clickable {
  cursor: pointer;
}
.list-foot {
  justify-content: space-between;
  padding: 12px 10px 6px;
  font-size: 12px;
}
.bulk-row {
  gap: 6px;
  padding: 10px;
  border-radius: 10px;
  background: var(--tint);
  font-size: 12.5px;
}
.bulk-row strong {
  flex: 1 0 100%;
  color: var(--tint-ink);
  font-weight: 600;
}
.email-sandbox .bulk-row .btn {
  min-height: 28px;
  padding: 0 9px;
  border-radius: 7px;
  box-shadow: none;
}
.comparison-card,
.card,
.stat-card {
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  background: var(--panel);
  padding: 16px 18px;
}
.card,
.stat-card {
  box-shadow: var(--shadow-1);
}
.stat-card .label {
  color: var(--muted);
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
  gap: 8px;
  height: 100%;
  min-height: 220px;
  padding: 28px 22px;
  text-align: center;
  color: var(--muted);
}
.empty-state p {
  max-width: 44ch;
  margin: 0;
}
.empty-state p:not(.hint) {
  color: var(--ink);
  font-size: 15px;
}
.empty-state .row {
  justify-content: center;
  margin-top: 8px;
}
.empty-icon {
  display: grid;
  place-items: center;
  width: 56px;
  height: 56px;
  margin-bottom: 6px;
  border-radius: 18px;
  background: var(--tint);
  color: var(--action);
}
.detail-head {
  display: grid;
  gap: 12px;
  padding: 16px 20px 0;
  background: var(--panel);
}
.detail-title-row {
  align-items: flex-start;
  gap: 10px;
}
.back-btn {
  display: none;
}
.detail-subject {
  overflow-wrap: anywhere;
  margin: 0;
  flex: 1;
  min-width: 160px;
  font-family: var(--display);
  font-size: 20px;
  font-weight: 600;
  line-height: 1.3;
  letter-spacing: -0.01em;
}
.detail-actions {
  gap: 2px;
  align-items: center;
  margin-left: auto;
}
.detail-actions .icon-btn {
  width: 32px;
  height: 32px;
}
.detail-actions .icon-btn[aria-pressed='true'] {
  background: transparent;
  color: var(--qh-amber);
}
.detail-actions .icon-btn[aria-pressed='true'] svg {
  fill: currentColor;
}
.detail-actions .icon-btn.danger {
  color: var(--muted);
}
.detail-actions .icon-btn.danger:hover {
  background: var(--danger-tint);
  color: var(--danger);
}
.detail-mail-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 12px;
  align-items: flex-start;
  font-size: 13px;
}
.detail-addresses {
  display: grid;
  gap: 2px;
  flex: 1 1 200px;
  min-width: 0;
  overflow-wrap: anywhere;
}
.address-line {
  display: flex;
  gap: 5px;
  flex-wrap: wrap;
  align-items: baseline;
}
.address-label {
  color: var(--muted);
}
.show-headers {
  justify-self: start;
  padding: 0;
  font-size: 12.5px;
}
.detail-extra {
  display: grid;
  gap: 6px;
  padding-top: 4px;
}
.detail-received {
  color: var(--muted);
  font-size: 12px;
  line-height: 20px;
}
.envelope-note {
  color: var(--muted);
  font-size: 12px;
}
.detail-tabs-wrap {
  display: flex;
  align-items: center;
  min-width: 0;
  margin: 0 -20px;
  padding: 0 20px;
  border-bottom: 1px solid var(--line);
}
.detail-tabs {
  width: 100%;
  gap: 0 18px;
}
.detail-tab {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 8px 0 9px;
  border-bottom: 2px solid transparent;
  color: var(--muted);
  font-size: 12.5px;
  white-space: nowrap;
  cursor: pointer;
}
.detail-tab:hover {
  color: var(--ink);
}
.detail-tab[aria-selected='true'] {
  background: none;
  color: var(--action);
  border-bottom-color: var(--action);
}
.tab-count {
  min-width: 16px;
  padding: 0 5px;
  border-radius: 999px;
  background: var(--sunken);
  color: var(--muted);
  font-size: 11px;
  line-height: 16px;
  text-align: center;
}
.detail-tab-select-wrap {
  display: none;
}
.detail-toolbar {
  align-items: center;
  gap: 6px 8px;
  padding: 0 0 12px;
}
.detail-body {
  flex: 1 1 auto;
  min-height: 0;
  padding: 14px 20px 20px;
  display: grid;
  gap: 12px;
  align-content: start;
  border-top: 0;
}
.detail-body.filled {
  display: flex;
  flex-direction: column;
  padding-top: 0;
}
.detail-body.filled > .hint {
  order: 1;
  flex: none;
  margin: 0;
  font-size: 12px;
}
.preview-pane {
  display: grid;
  flex: 1 0 300px;
  min-width: 0;
}
.preview-scroll,
.preview-compare {
  display: grid;
  grid-auto-flow: column;
  justify-content: safe center;
  gap: 14px;
  min-width: 0;
  overflow: auto;
  padding: 15px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--stage);
}
.compare-column {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  gap: 6px;
  color: var(--muted);
  font-size: 12.5px;
}
.code-card {
  margin: 0;
  padding: 14px 16px;
  border-radius: 10px;
  border: 1px solid var(--line);
  background: var(--sunken);
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  font-size: 12.5px;
  line-height: 1.55;
  white-space: pre-wrap;
  word-break: break-word;
  overflow: auto;
}
.mail-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12.5px;
}
.mail-table th {
  color: var(--muted);
  font-weight: 500;
}
.mail-table th,
.mail-table td {
  text-align: left;
  padding: 9px 10px 9px 0;
  border-bottom: 1px solid var(--line);
  vertical-align: top;
}
.mail-table.boxed {
  overflow: hidden;
  border: 1px solid var(--line);
  border-radius: 12px;
  border-spacing: 0;
  border-collapse: separate;
}
.mail-table.boxed th,
.mail-table.boxed td {
  padding: 8px 12px;
  vertical-align: middle;
}
.mail-table.boxed tbody tr:nth-child(odd) td {
  background: var(--sunken);
}
.mail-table.boxed tbody tr:last-child td {
  border-bottom: 0;
}
.mail-table.boxed td:first-child {
  width: 26%;
  color: var(--muted);
}
.mail-table.boxed td:last-child {
  width: 1%;
  text-align: right;
}
.btn.small {
  min-height: 26px;
  padding: 0 10px;
  border-radius: 7px;
  box-shadow: none;
  font-size: 12.5px;
}
.code-card mark {
  background: var(--qh-amber);
  color: #1b1b1b;
}
.other-checks {
  display: grid;
  gap: 12px;
  margin: 0;
  padding: 0;
  list-style: none;
  font-size: 13px;
}
.other-checks li {
  display: grid;
  gap: 2px;
}
.other-checks strong {
  font-weight: 600;
}
.other-checks span {
  color: var(--muted);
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
  grid-template-columns: repeat(auto-fit, minmax(190px, 1fr));
  gap: 8px 14px;
  font-size: 12.5px;
}
.info-grid > div {
  display: grid;
  gap: 2px;
  min-width: 0;
}
.mail-files {
  display: flex;
  flex: none;
  flex-wrap: wrap;
  gap: 8px;
  max-height: 124px;
  margin: 0;
  padding: 0;
  overflow: auto;
  list-style: none;
}
.mail-file {
  display: flex;
  align-items: center;
  max-width: 270px;
  padding-right: 4px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--raised);
}
.mail-file:hover {
  border-color: var(--line-strong);
}
.mail-file-open {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
  padding: 7px 6px 7px 8px;
  border-radius: 12px;
  text-align: left;
  cursor: pointer;
}
.mail-file-icon {
  display: grid;
  place-items: center;
  flex: none;
  width: 34px;
  height: 34px;
  border-radius: 9px;
  background: var(--tint);
  color: var(--action);
}
.mail-file-text {
  display: grid;
  min-width: 0;
  font-size: 13px;
  line-height: 18px;
}
.mail-file-text .hint {
  font-size: 12px;
}
.attachment-bar,
.attachment-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
.attachment-controls {
  margin-left: auto;
  color: var(--muted);
  font-size: 13px;
}
.attachment-controls input {
  width: 130px;
}
.attachment-fit {
  display: flex;
  gap: 4px;
}
.attachment-fit .btn {
  font-weight: 400;
}
.attachment-fit .btn[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.attachment-percent {
  min-width: 42px;
  text-align: right;
}
.attachment-stage {
  display: grid;
  flex: 1 1 0;
  place-items: safe center;
  min-height: 180px;
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--stage);
  container-type: size;
}
.attachment-stage.busy img {
  opacity: 0.5;
}
.attachment-stage img {
  display: block;
  height: auto;
  background: #fff;
  box-shadow: var(--shadow-1);
}
.attachment-text {
  flex: 1 1 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  min-height: 180px;
  overflow: auto;
}
.attachment-actions {
  align-items: center;
}
.attachment-actions .hint {
  margin-right: auto;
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
  gap: 14px;
  align-content: start;
  min-height: 0;
  flex: 1;
  overflow: auto;
  padding: 0 4px 12px 0;
}
.card h3 {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
}
.form-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(190px, 1fr));
  gap: 8px 10px;
}
.form-grid.four {
  grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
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
.code-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.stat-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
  gap: 12px;
}
.stat-card {
  display: grid;
  gap: 2px;
}
.stat-card strong {
  font-family: var(--display);
  font-size: 26px;
  font-weight: 600;
  line-height: 1.25;
  letter-spacing: -0.02em;
  font-variant-numeric: tabular-nums;
}
.sim-card {
  border: 1px solid var(--line);
  border-radius: 12px;
  padding: 14px;
  background: var(--sunken);
}
.dialog-actions {
  justify-content: flex-end;
  margin-top: 12px;
  gap: 8px;
}
.sr {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip: rect(0 0 0 0);
  white-space: nowrap;
}
@media (max-width: 860px) {
  .inbox-layout {
    grid-template-columns: minmax(0, 1fr);
  }
  .split-resizer {
    display: none;
  }
  .inbox-layout .message-detail {
    display: none;
  }
  .inbox-layout.show-reader .mail-side {
    display: none;
  }
  .inbox-layout.show-reader .message-detail {
    display: flex;
  }
  .back-btn {
    display: inline-flex;
  }
  .detail-tabs {
    display: none;
  }
  .detail-tab-select-wrap {
    display: block;
    width: 100%;
  }
  .detail-tab-select {
    width: 100%;
  }
}
@media (max-width: 720px) {
  .status-sub {
    display: none;
  }
  .compact-input {
    width: 120px;
  }
  .preview-compare {
    grid-auto-flow: row;
  }
}
@media (prefers-reduced-motion: reduce) {
  * {
    scroll-behavior: auto !important;
    transition: none !important;
  }
}
</style>
