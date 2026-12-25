<script setup lang="ts">
import AppIcon from '@/components/AppIcon.vue';
/** Rename, compare, sync, archives and offline transfer. The page keeps grants, never places. */
import { computed, ref, shallowRef, watch } from 'vue';
import type { Grant } from '@/bindings/Grant';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { RenameCase } from '@/bindings/RenameCase';
import type { RenamePreviewItem } from '@/bindings/RenamePreviewItem';
import type { RenameRule } from '@/bindings/RenameRule';
import type { RenameUndoManifest } from '@/bindings/RenameUndoManifest';
import { call } from '@/lib/bridge';
import {
  ARCHIVE_FORMAT_MATRIX,
  canApplyRename,
  canExecuteSync,
  previewMatches,
  clearPasswordAfterCall,
  countChanges,
  filterCompareEntries,
  LOCAL_OPS_TABS,
  normalizeCompareReport,
  normalizeSyncPlan,
  parseCsvMapping,
  RENAME_RULE_KINDS,
  type ArchiveEntry,
  type SyncExecutionReport,
  type LocalOpsTab,
  type RenameRuleKind,
} from '@/lib/local_ops';
import { keepDraft } from '@/lib/navigate';
import { notify, report, running } from '@/lib/store';
import { underway } from '@/lib/updates';

const props = defineProps<{ id?: string; section?: string; routeSerial?: number; incoming?: OpenedFile[] }>();
const tab = ref<LocalOpsTab>('rename');
watch(
  [() => props.section, () => props.routeSerial],
  ([section]) => {
    if (
      section === 'rename' ||
      section === 'compare-folders' ||
      section === 'sync' ||
      section === 'archives' ||
      section === 'transfer-manifest'
    )
      tab.value = section;
  },
  { immediate: true },
);
const working = ref(false);
/** While something runs here, the app is not restarted for an update. */
const busy = computed({
  get: () => working.value,
  set: (now) => {
    if (now !== working.value) underway.value += now ? 1 : -1;
    working.value = now;
  },
});

if (props.id) running.set(props.id, () => working.value);

const files = ref<OpenedFile[]>(keepDraft([], props.incoming));
watch(
  () => props.incoming,
  (next) => {
    const kept = keepDraft(files.value, next);
    if (kept !== files.value) files.value = kept;
  },
);
const kind = ref<RenameRuleKind>('prefix');
const text = ref('');
const find = ref('');
const replace = ref('');
const useRegex = ref(false);
const caseMode = ref<RenameCase>('lower');
const pattern = ref('{stem}_{n}.{ext}');
const dateFormat = ref('%Y-%m-%d_');
const mappingText = ref('');
const start = ref(1);
const pad = ref(3);
const preview = ref<RenamePreviewItem[]>([]);
const previewed = ref('');
const manifest = ref<RenameUndoManifest | null>(null);
const ready = computed(() => canApplyRename(preview.value) && previewMatches(previewed.value, currentRule()));

const leftFolder = ref<Grant | null>(null);
const rightFolder = ref<Grant | null>(null);
const compareContent = ref(true);
const folderSummary = ref('');
const folderRows = ref<{ path: string; status: string }[]>([]);
/** How many lines of a long list are drawn at a time. */
const PAGE = 200;
const compareLimit = ref(PAGE);
const syncLimit = ref(PAGE);
const unreadable = ref<string[]>([]);
let comparisonRevision = 0;
function clearComparison() {
  comparisonRevision++;
  folderRows.value = [];
  unreadable.value = [];
  folderSummary.value = '';
}
watch([leftFolder, rightFolder, compareContent], clearComparison, { flush: 'sync' });

const syncDirection = ref<'oneWayUpdate' | 'twoWayReviewed'>('oneWayUpdate');
const syncPolicy = ref<'preview' | 'keepBoth' | 'preferLeft' | 'preferRight' | 'skip'>('preview');
const allowDeletes = ref(false);
const confirmDeletes = ref(false);
const syncPlan = ref<ReturnType<typeof normalizeSyncPlan> | null>(null);
const reviewedLargeDelete = ref(false);
watch(syncPlan, () => (reviewedLargeDelete.value = false), { flush: 'sync' });
const canSync = computed(() => {
  const plan = syncPlan.value;
  return (
    !!plan &&
    (!plan.largeDelete || reviewedLargeDelete.value) &&
    canExecuteSync(plan, confirmDeletes.value) &&
    plan.copyCount + plan.keepBothCount + plan.deleteCount > 0
  );
});
/** Everything a preview of a sync was made from. A plan only holds while this stays the same. */
const syncInputs = computed(() =>
  JSON.stringify([
    leftFolder.value?.grant,
    rightFolder.value?.grant,
    syncDirection.value,
    syncPolicy.value,
    allowDeletes.value,
    confirmDeletes.value,
  ]),
);
watch(syncInputs, () => (syncPlan.value = null), { flush: 'sync' });
/** Deletions and conflicts come first and are all listed, however long the plan is. */
const syncShown = computed(() => {
  const items = syncPlan.value?.items ?? [];
  const risky = (i: (typeof items)[number]) =>
    i.requiresDeleteConfirmation || i.action.startsWith('delete') || i.action === 'conflict';
  return [...items.filter(risky), ...items.filter((i) => !risky(i)).slice(0, syncLimit.value)];
});

type SyncResult = SyncExecutionReport & {
  items: { relativePath: string; status: string }[];
  cancelled: boolean;
};
type Issue = { name: string; reason: string };
const syncOutcome = shallowRef<{ summary: string; issues: Issue[] } | null>(null);
const issueLimit = ref(PAGE);
let pairRevision = 0;
watch(
  [leftFolder, rightFolder],
  () => {
    pairRevision++;
    syncOutcome.value = null;
    confirmDeletes.value = false;
  },
  { flush: 'sync' },
);
watch(
  [syncDirection, syncPolicy, allowDeletes],
  () => {
    confirmDeletes.value = false;
  },
  { flush: 'sync' },
);

function syncIssues(items: SyncResult['items']): Issue[] {
  const issues: Issue[] = [];
  for (const { relativePath, status } of items) {
    if (status !== 'failed' && status !== 'skipped' && status !== 'conflict') continue;
    // Error details and saved paths can contain private folder names.
    const name = /^(?:[a-z]:|[\\/])|(?:^|[\\/])\.\.(?:[\\/]|$)/i.test(relativePath) ? 'File' : relativePath;
    const reason =
      status === 'failed'
        ? 'Failed. Check access and available space.'
        : status === 'conflict'
          ? 'Conflict. Compare the files before trying again.'
          : 'Skipped';
    issues.push({ name, reason });
  }
  return issues;
}

function compareAgain() {
  tab.value = 'compare-folders';
  return compareFolders();
}

const archiveFile = ref<OpenedFile | null>(null);
const archivePassword = ref('');
const archiveRows = ref<ArchiveEntry[]>([]);
const archiveFormats = 'ZIP, TAR and TAR.GZ can be listed and packed here. 7z is not available yet.';
const archiveNote = ref(archiveFormats);
const selectedEntries = ref<string[]>([]);
const extractFolder = ref<Grant | null>(null);
const packFiles = ref<OpenedFile[]>([]);
const packFormat = ref<'zip' | 'tar' | 'tar-gz'>('zip');

const sourceFolder = ref<Grant | null>(null);
const destFolder = ref<Grant | null>(null);
const transfer = shallowRef<{
  sessionId: string;
  totalFiles: number;
  totalBytes: number;
  entries: { relativePath: string; bytes: number }[];
} | null>(null);
const transferPolicy = ref('review');
const transferNote = ref('');
type TransferItem = {
  relativePath: string;
  state: string;
  detail?: string;
  destinationPath?: string;
  savedRelativePath?: string;
};
type TransferPlan = {
  pendingFiles: number;
  alreadyVerifiedFiles: number;
  reviewRequiredFiles: number;
  conflictFiles: number;
  items: TransferItem[];
  replacements: Record<string, string>;
};
const review = shallowRef<TransferPlan | null>(null);
const transferRows = shallowRef<TransferItem[]>([]);
const transferLimit = ref(PAGE);
const confirmed = ref(false);
const replacementNames = computed(() => Object.keys(review.value?.replacements ?? {}));
const copyAllowed = computed(() =>
  Boolean(
    transfer.value?.totalFiles &&
    sourceFolder.value &&
    destFolder.value &&
    (transferPolicy.value !== 'replace' || (review.value && (!replacementNames.value.length || confirmed.value))),
  ),
);
let revision = 0;
const copying = ref(false);
const stop = ref(false);
watch(
  [sourceFolder, destFolder, transferPolicy, transfer],
  () => {
    revision++;
    confirmed.value = false;
    review.value = null;
    transferRows.value = [];
    transferLimit.value = PAGE;
    const list = transfer.value;
    transferNote.value = list ? `${list.totalFiles} files, ${list.totalBytes} bytes. Review the destination before copying.` : '';
  },
  { flush: 'sync' },
);

function currentRule(): RenameRule {
  if (kind.value === 'suffix') return { kind: 'suffix', text: text.value };
  if (kind.value === 'number') return { kind: 'number', start: start.value, pad: pad.value, separator: '_', atStart: true };
  if (kind.value === 'replace')
    return { kind: 'replace', find: find.value, replace: replace.value, caseSensitive: false, regex: useRegex.value };
  if (kind.value === 'case') return { kind: 'case', mode: caseMode.value };
  if (kind.value === 'pattern') return { kind: 'pattern', template: pattern.value };
  if (kind.value === 'date-prefix') return { kind: 'date-prefix', format: dateFormat.value };
  if (kind.value === 'mapping') return { kind: 'mapping', pairs: parseCsvMapping(mappingText.value).pairs };
  return { kind: 'prefix', text: text.value };
}

async function chooseFiles() {
  try {
    const picked = await call('pickFiles', { many: true, kinds: ['file'], any: true });
    if (!picked.length) return;
    files.value = picked.filter((f) => f.handle);
    preview.value = [];
    previewed.value = '';
  } catch (e) {
    report(e);
  }
}

async function look() {
  if (!files.value.length || busy.value) return;
  const mapped = kind.value === 'mapping' ? parseCsvMapping(mappingText.value) : null;
  if (mapped?.errors.length) {
    notify('Check the mapping', mapped.errors[0] ?? 'Each line needs an original name and a new name.');
    return;
  }
  busy.value = true;
  const rule = currentRule();
  try {
    preview.value = await call('previewRename', { handles: files.value.map((f) => f.handle), rules: [rule] });
    previewed.value = JSON.stringify(rule);
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}

async function applyRename() {
  const rule = currentRule();
  if (!ready.value || busy.value || !previewMatches(previewed.value, rule)) return;
  busy.value = true;
  try {
    manifest.value = await call('applyRename', { handles: files.value.map((f) => f.handle), rules: [rule] });
    const n = countChanges(preview.value);
    files.value = [];
    preview.value = [];
    previewed.value = '';
    notify('Names updated', `${n} ${n === 1 ? 'file' : 'files'}. Undo is available until a file changes again.`);
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}

async function undoRename() {
  if (!manifest.value || busy.value) return;
  busy.value = true;
  try {
    const n = await call('undoRename', { manifest: manifest.value });
    manifest.value = null;
    notify('Names restored', `${n} ${n === 1 ? 'file' : 'files'}.`);
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}

async function chooseFolder(which: 'left' | 'right' | 'extract' | 'source' | 'dest') {
  const transferFolder = which === 'source' || which === 'dest';
  if (transferFolder && busy.value) return;
  if (transferFolder) busy.value = true;
  try {
    const grant = await call('pickFolder');
    if (!grant) return;
    if (which === 'left') leftFolder.value = grant;
    else if (which === 'right') rightFolder.value = grant;
    else if (which === 'extract') extractFolder.value = grant;
    else if (which === 'source') sourceFolder.value = grant;
    else destFolder.value = grant;
  } catch (e) {
    report(e);
  } finally {
    if (transferFolder) busy.value = false;
  }
}

async function compareFolders() {
  if (!leftFolder.value || !rightFolder.value || busy.value) return;
  busy.value = true;
  try {
    const requested = comparisonRevision;
    const report = normalizeCompareReport(
      await call('compareFolders', {
        left: leftFolder.value.grant,
        right: rightFolder.value.grant,
        options: { compareContent: compareContent.value, verifyDuplicates: compareContent.value, includeHidden: true },
      }),
    );
    if (requested !== comparisonRevision) return;
    const s = report.summary;
    folderSummary.value = `${s.identical} identical, ${s.changed} changed, ${s.leftOnly} only on the left, ${s.rightOnly} only on the right.`;
    compareLimit.value = PAGE;
    folderRows.value = filterCompareEntries(report.entries, ['changed', 'left-only', 'right-only'], '').map((row) => ({
      path: row.relativePath,
      status: row.status,
    }));
    unreadable.value = report.inaccessible.map((item) => `${item.relativePath}: ${item.reason}`);
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}

async function previewSync() {
  if (!leftFolder.value || !rightFolder.value || busy.value) return;
  busy.value = true;
  syncPlan.value = null;
  const asked = syncInputs.value;
  try {
    const plan = normalizeSyncPlan(
      await call('planSync', {
        left: leftFolder.value.grant,
        right: rightFolder.value.grant,
        options: {
          direction: syncDirection.value,
          conflictPolicy: syncPolicy.value,
          compareContent: true,
          allowDeletes: allowDeletes.value,
          confirmDeletes: confirmDeletes.value && allowDeletes.value,
          includeHidden: true,
          exclude: [],
        },
      }),
    );
    // A choice may have changed while the folders were read.
    if (asked !== syncInputs.value) return;
    syncLimit.value = PAGE;
    syncPlan.value = plan;
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}

async function applySync() {
  if (!syncPlan.value || !canSync.value || busy.value) return;
  busy.value = true;
  const { planId } = syncPlan.value;
  const pair = pairRevision;
  // A failed sync may already have changed files.
  clearComparison();
  syncOutcome.value = null;
  syncPlan.value = null;
  confirmDeletes.value = false;
  issueLimit.value = PAGE;
  try {
    const result = (await call('applySync', { planId })) as SyncResult;
    if (pair !== pairRevision) return;
    const {
      copiedCount,
      keptBothCount,
      resumedFromCheckpoint,
      deletedCount,
      skippedCount,
      conflictCount,
      failedCount,
      remainingCount,
      cancelled,
    } = result;
    if (
      ![
        copiedCount,
        keptBothCount,
        resumedFromCheckpoint,
        deletedCount,
        skippedCount,
        conflictCount,
        failedCount,
        remainingCount,
      ].every((n) => Number.isSafeInteger(n) && n >= 0)
    )
      throw new Error('Incomplete sync report');
    const problem = failedCount || conflictCount || remainingCount || cancelled;
    const summary = `${copiedCount} copied, ${keptBothCount} kept both, ${resumedFromCheckpoint} already done, ${deletedCount} deleted, ${skippedCount} skipped, ${conflictCount} in conflict, ${failedCount} failed, ${remainingCount} remaining.`;
    syncOutcome.value = { summary, issues: syncIssues(result.items ?? []) };
    notify(problem || skippedCount ? 'Folders need attention' : 'Folders updated', summary, problem ? 'error' : 'info');
  } catch {
    if (pair !== pairRevision) return;
    const summary = 'Some files may have changed. Preview again before syncing.';
    syncOutcome.value = { summary, issues: [] };
    notify('Sync could not finish', summary, 'error');
  } finally {
    busy.value = false;
  }
}

async function chooseArchive() {
  try {
    const picked = await call('pickFiles', { many: false, kinds: ['file'] });
    const file = picked.find((item) => item.handle);
    if (!file) return;
    archiveFile.value = file;
    archiveNote.value = archiveFormats;
    archiveRows.value = [];
    selectedEntries.value = [];
  } catch (e) {
    report(e);
  }
}

async function listArchive() {
  if (!archiveFile.value || busy.value) return;
  busy.value = true;
  try {
    const listing = await clearPasswordAfterCall(
      () => archivePassword.value,
      (value) => {
        archivePassword.value = value;
      },
      (password) =>
        call('listArchive', {
          handle: archiveFile.value!.handle,
          ...(password ? { password } : {}),
        }) as Promise<{
          format?: string;
          singleStream?: boolean;
          entries?: { path: string; isDir: boolean; size: number; encrypted: boolean }[];
          warnings?: { message?: string }[];
        }>,
    );
    archiveRows.value = (listing.entries ?? []).map((entry) => ({
      path: entry.path,
      isDir: entry.isDir,
      size: entry.size,
      compressedSize: null,
      encrypted: entry.encrypted,
    }));
    archiveNote.value = listing.singleStream
      ? 'This gzip file holds one stream, not a set of files.'
      : `${listing.entries?.length ?? 0} entries.`;
    if (listing.warnings?.length) archiveNote.value += ` ${listing.warnings.length} warnings.`;
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}

function toggleEntry(path: string) {
  selectedEntries.value = selectedEntries.value.includes(path)
    ? selectedEntries.value.filter((item) => item !== path)
    : [...selectedEntries.value, path];
}

async function extractArchive() {
  if (!archiveFile.value || !extractFolder.value || busy.value) return;
  busy.value = true;
  try {
    const report = await clearPasswordAfterCall(
      () => archivePassword.value,
      (value) => {
        archivePassword.value = value;
      },
      (password) =>
        call('extractArchive', {
          handle: archiveFile.value!.handle,
          destination: extractFolder.value!.grant,
          selected: selectedEntries.value,
          ...(password ? { password } : {}),
        }) as Promise<{ extractedFiles?: number }>,
    );
    notify('Archive extracted', `${report.extractedFiles ?? 0} files.`);
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}

async function choosePackFiles() {
  try {
    const picked = await call('pickFiles', { many: true, kinds: ['file'], any: true });
    packFiles.value = picked.filter((file) => file.handle);
  } catch (e) {
    report(e);
  }
}

async function createArchive() {
  if (!packFiles.value.length || busy.value) return;
  busy.value = true;
  try {
    const grant = await call('pickSave', {
      name: packFormat.value === 'tar' ? 'files.tar' : packFormat.value === 'tar-gz' ? 'files.tar.gz' : 'files.zip',
    });
    if (!grant) return;
    const made = await clearPasswordAfterCall(
      () => archivePassword.value,
      (value) => {
        archivePassword.value = value;
      },
      (password) =>
        call('createArchive', {
          handles: packFiles.value.map((file) => file.handle),
          destination: grant.grant,
          format: packFormat.value,
          ...(password ? { password } : {}),
        }),
    );
    notify('Archive saved', `${made.files} ${made.files === 1 ? 'file' : 'files'}.`);
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}

async function buildManifest() {
  if (!sourceFolder.value || busy.value) return;
  busy.value = true;
  try {
    const made = await call('buildTransferManifest', { folder: sourceFolder.value.grant });
    transfer.value = made;
    transferNote.value = `${made.totalFiles} files, ${made.totalBytes} bytes. Review the destination before copying.`;
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}

async function openManifest() {
  if (busy.value) return;
  busy.value = true;
  try {
    const picked = await call('pickFiles', { many: false, kinds: ['file'] });
    const file = picked.find((item) => item.handle);
    if (!file) return;
    const list = await call('openTransferManifest', { handle: file.handle });
    transfer.value = list;
    transferNote.value = `${list.totalFiles} files, ${list.totalBytes} bytes, listed in ${file.name}. Choose the folder the files are in and the destination, then review.`;
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}

async function saveManifest() {
  if (!transfer.value || busy.value) return;
  busy.value = true;
  try {
    const grant = await call('pickSave', { name: 'transfer-manifest.json' });
    if (!grant) return;
    await call('saveTransferManifest', { destination: grant.grant, manifest: transfer.value });
    notify('Manifest saved', 'The file lists names and checksums only.');
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}

async function reviewOrCopy(apply: boolean) {
  if (!transfer.value || !sourceFolder.value || !destFolder.value || busy.value) return;
  if (apply && !copyAllowed.value) return;
  const asked = revision;
  const list = transfer.value;
  const args = { source: sourceFolder.value.grant, destination: destFolder.value.grant, policy: transferPolicy.value };
  const approved = review.value?.replacements ?? {};
  busy.value = true;
  copying.value = apply;
  stop.value = false;
  confirmed.value = false;
  review.value = null;
  transferLimit.value = PAGE;
  transferRows.value = [];
  transferNote.value = apply ? 'Checking files before copying…' : 'Checking both folders…';
  let processed = 0;
  try {
    if (!apply) {
      const plan = (await call('reviewTransfer', { ...args, manifest: list })) as TransferPlan;
      if (asked !== revision) return;
      review.value = plan;
      transferRows.value = plan.items ?? [];
      const failed = transferRows.value.filter((item) => item.state === 'failed').length;
      transferNote.value = `${plan.pendingFiles ?? 0} ready, ${plan.alreadyVerifiedFiles ?? 0} already verified, ${plan.reviewRequiredFiles ?? 0} changed since the manifest, ${plan.conflictFiles ?? 0} already at the destination, ${failed} can’t be copied.`;
      return;
    }
    const rows: TransferItem[] = [];
    let copied = 0,
      verified = 0,
      changed = 0,
      conflicts = 0,
      skipped = 0,
      failed = 0;
    // Keep the session id so every completed copy can be found after a stop or a restart.
    const group = 16;
    do {
      const entries = list.entries.slice(processed, processed + group);
      const manifest =
        list.entries.length <= group
          ? list
          : { ...list, entries, totalFiles: entries.length, totalBytes: entries.reduce((n, item) => n + item.bytes, 0) };
      const replacements = Object.fromEntries(
        entries
          .filter((item) => Object.hasOwn(approved, item.relativePath))
          .map((item) => [item.relativePath, approved[item.relativePath]!]),
      );
      const result = (await call('receiveTransfer', { ...args, manifest, replacements })) as {
        copiedFiles: number;
        alreadyVerifiedFiles: number;
        reviewRequiredFiles: number;
        conflictFiles: number;
        skippedFiles: number;
        failedFiles: number;
        items: TransferItem[];
      };
      if (asked !== revision) return;
      copied += result.copiedFiles ?? 0;
      verified += result.alreadyVerifiedFiles ?? 0;
      changed += result.reviewRequiredFiles ?? 0;
      conflicts += result.conflictFiles ?? 0;
      skipped += result.skippedFiles ?? 0;
      failed += result.failedFiles ?? 0;
      for (const row of result.items ?? []) rows.push(row);
      processed += entries.length;
      transferNote.value = `${processed} of ${list.totalFiles} checked. ${copied} copied, ${verified} already verified, ${conflicts} in conflict (${skipped} skipped), ${failed} failed, ${changed} still need review.`;
    } while (processed < list.entries.length && !stop.value);
    transferRows.value = rows;
    const stopped = processed < list.entries.length;
    if (stopped) transferNote.value += ' Stopped. Review again to resume. Completed copies will be checked.';
    const issues = changed || conflicts || failed;
    notify(
      stopped ? 'Transfer stopped' : issues ? 'Some files were not copied' : 'Transfer updated',
      transferNote.value,
      issues ? 'error' : 'info',
    );
  } catch (e) {
    if (asked === revision)
      transferNote.value = apply
        ? 'Copy interrupted. Review again to check completed copies and resume.'
        : 'Could not check the folders. Review again.';
    report(e);
  } finally {
    copying.value = false;
    busy.value = false;
  }
}
</script>
<template>
  <section class="files scroll" aria-label="Files">
    <header>
      <h1>Files</h1>
      <p class="muted">Preview first. Originals stay until you confirm, and a changed file is left alone.</p>
    </header>
    <div class="fit-760">
      <div class="seg tasks" role="tablist" aria-label="File tasks">
        <button
          v-for="item in LOCAL_OPS_TABS"
          :key="item.id"
          type="button"
          role="tab"
          :aria-label="item.label"
          :title="item.label"
          :aria-selected="tab === item.id"
          @click="tab = item.id"
        >
          <AppIcon :name="item.icon" :size="18" /><span class="bar-word">{{ item.label }}</span>
        </button>
      </div>
    </div>

    <template v-if="tab === 'rename'">
      <div class="row">
        <button type="button" class="btn" @click="chooseFiles">Choose files</button>
        <span class="muted">{{ files.length ? `${files.length} chosen` : 'No files chosen' }}</span>
      </div>
      <fieldset>
        <legend>How to rename</legend>
        <label class="field"
          >Rule
          <select v-model="kind" class="select" aria-label="How to rename">
            <option v-for="item in RENAME_RULE_KINDS" :key="item.kind" :value="item.kind">{{ item.label }}</option>
          </select>
        </label>
        <label v-if="kind === 'prefix' || kind === 'suffix'" class="field"
          >{{ kind === 'prefix' ? 'Prefix' : 'Suffix' }}
          <input v-model="text" class="input" type="text" :aria-label="kind === 'prefix' ? 'Prefix' : 'Suffix'" />
        </label>
        <div v-else-if="kind === 'number'" class="row">
          <label class="field"
            >Start at <input v-model.number="start" class="input" type="number" min="0" aria-label="Start at"
          /></label>
          <label class="field"
            >Digits <input v-model.number="pad" class="input" type="number" min="1" max="8" aria-label="Digits"
          /></label>
        </div>
        <div v-else-if="kind === 'replace'" class="row">
          <label class="field">Find <input v-model="find" class="input" type="text" aria-label="Find" /></label>
          <label class="field">Replace <input v-model="replace" class="input" type="text" aria-label="Replace" /></label>
          <label><input v-model="useRegex" type="checkbox" /> Pattern</label>
        </div>
        <label v-else-if="kind === 'case'" class="field"
          >Case
          <select v-model="caseMode" class="select" aria-label="Case">
            <option value="lower">lower</option>
            <option value="upper">UPPER</option>
            <option value="title">Title</option>
            <option value="slug">slug</option>
          </select>
        </label>
        <label v-else-if="kind === 'pattern'" class="field"
          >Pattern <input v-model="pattern" class="input" type="text" aria-label="Name pattern" />
        </label>
        <label v-else-if="kind === 'date-prefix'" class="field"
          >Date format <input v-model="dateFormat" class="input" type="text" aria-label="Date format" />
        </label>
        <label v-else class="field"
          >Mapping, one original and new name per line
          <textarea v-model="mappingText" class="input" rows="4" aria-label="Name mapping" />
        </label>
      </fieldset>
      <div class="row">
        <button type="button" class="btn" :disabled="!files.length || busy" @click="look">Preview</button>
        <button type="button" class="btn primary" :disabled="!ready || busy" @click="applyRename">Rename</button>
        <button type="button" class="btn" :disabled="!manifest || busy" @click="undoRename">Undo last rename</button>
      </div>
      <ul v-if="preview.length" class="names">
        <li v-for="item in preview" :key="item.originalName">
          <span>{{ item.originalName }}</span>
          <span aria-hidden="true">→</span>
          <span>{{ item.proposedName }}</span>
          <span v-if="item.error" class="bad">{{ item.error }}</span>
        </li>
      </ul>
    </template>

    <template v-else-if="tab === 'compare-folders'">
      <div class="row">
        <button type="button" class="btn" @click="chooseFolder('left')">Left folder</button>
        <span class="muted">{{ leftFolder?.name ?? 'Not chosen' }}</span>
        <button type="button" class="btn" @click="chooseFolder('right')">Right folder</button>
        <span class="muted">{{ rightFolder?.name ?? 'Not chosen' }}</span>
      </div>
      <label><input v-model="compareContent" type="checkbox" /> Compare file contents, not only size</label>
      <button type="button" class="btn primary" :disabled="!leftFolder || !rightFolder || busy" @click="compareFolders">
        Compare
      </button>
      <p>{{ folderSummary || 'Nothing to show yet.' }}</p>
      <ul v-if="folderRows.length" class="names">
        <li v-for="row in folderRows.slice(0, compareLimit)" :key="row.path">
          <span>{{ row.path }}</span> <span class="muted">{{ row.status }}</span>
        </li>
      </ul>
      <div v-if="folderRows.length > compareLimit" class="row">
        <span class="muted">Showing {{ compareLimit }} of {{ folderRows.length }}.</span>
        <button type="button" class="btn" @click="compareLimit += PAGE">Show more</button>
      </div>
      <p v-for="line in unreadable" :key="line" class="bad">{{ line }}</p>
    </template>

    <template v-else-if="tab === 'sync'">
      <div class="row">
        <button type="button" class="btn" @click="chooseFolder('left')">From</button>
        <span class="muted">{{ leftFolder?.name ?? 'Not chosen' }}</span>
        <button type="button" class="btn" @click="chooseFolder('right')">To</button>
        <span class="muted">{{ rightFolder?.name ?? 'Not chosen' }}</span>
      </div>
      <div class="row">
        <label class="field"
          >Direction
          <select v-model="syncDirection" class="select" aria-label="Sync direction">
            <option value="oneWayUpdate">Update the second folder</option>
            <option value="twoWayReviewed">Review both ways</option>
          </select>
        </label>
        <label class="field"
          >Conflicts
          <select v-model="syncPolicy" class="select" aria-label="Conflict choice">
            <option value="preview">Leave conflicts for review</option>
            <option value="keepBoth">Keep both</option>
            <option value="preferLeft">Prefer the first folder</option>
            <option value="preferRight">Prefer the second folder</option>
            <option value="skip">Skip conflicts</option>
          </select>
        </label>
      </div>
      <label><input v-model="allowDeletes" type="checkbox" /> Include deletions in the preview</label>
      <label><input v-model="confirmDeletes" type="checkbox" :disabled="!allowDeletes" /> I confirm those deletions</label>
      <div class="row">
        <button type="button" class="btn" :disabled="!leftFolder || !rightFolder || busy" @click="previewSync">Preview</button>
        <button type="button" class="btn primary" :disabled="!canSync || busy" @click="applySync">Sync</button>
      </div>
      <p v-if="syncPlan" class="muted">
        {{ syncPlan.copyCount }} to copy, {{ syncPlan.keepBothCount }} to keep both, {{ syncPlan.conflictCount }} conflicts,
        {{ syncPlan.deleteCount }} deletions<template v-if="syncPlan.pendingDeleteCount"
          >, {{ syncPlan.pendingDeleteCount }} deletions not confirmed</template
        >.
      </p>
      <p v-if="syncPlan?.warnings.length" role="status">
        {{ syncPlan.warnings[0] }} <span v-if="syncPlan.warnings.length > 1">({{ syncPlan.warnings.length }} warnings)</span>
      </p>
      <label v-if="syncPlan?.largeDelete"
        ><input v-model="reviewedLargeDelete" type="checkbox" /> I checked the source and approve deleting
        {{ syncPlan.deleteCount }} files, more than half of a folder.</label
      >
      <ul v-if="syncPlan" class="names">
        <li v-for="item in syncShown" :key="item.relativePath">
          <span>{{ item.relativePath }}</span>
          <span class="muted"
            >{{ item.requiresDeleteConfirmation ? 'deletion not confirmed' : item.action }} — {{ item.reason }}</span
          >
        </li>
      </ul>
      <div v-if="syncPlan && syncPlan.items.length > syncShown.length" class="row">
        <span class="muted"
          >Showing {{ syncShown.length }} of {{ syncPlan.items.length }}. Every deletion and conflict is listed.</span
        >
        <button type="button" class="btn" @click="syncLimit += PAGE">Show more</button>
      </div>
      <section v-if="syncOutcome" class="stack" aria-label="Last sync">
        <h2>Last sync</h2>
        <p role="status">{{ syncOutcome.summary }}</p>
        <button type="button" class="btn" :disabled="busy" @click="compareAgain">Compare again</button>
        <ul v-if="syncOutcome.issues.length" class="names">
          <li v-for="(issue, index) in syncOutcome.issues.slice(0, issueLimit)" :key="index">
            <span>{{ issue.name }}</span><span>{{ issue.reason }}</span>
          </li>
        </ul>
        <button type="button" v-if="syncOutcome.issues.length > issueLimit" class="btn" @click="issueLimit += PAGE">
          Show more
        </button>
      </section>
    </template>

    <template v-else-if="tab === 'archives'">
      <p class="muted">{{ archiveNote }}</p>
      <ul class="names">
        <li v-for="item in ARCHIVE_FORMAT_MATRIX" :key="item.id">
          <span>{{ item.label }}</span> <span class="muted">{{ item.note }}</span>
        </li>
      </ul>
      <div class="row">
        <button type="button" class="btn" :disabled="busy" @click="chooseArchive">Choose an archive</button>
        <span class="muted">{{ archiveFile?.name ?? 'None' }}</span>
        <label class="field"
          >Password, if it has one
          <input v-model="archivePassword" class="input" type="password" autocomplete="off" aria-label="Archive password" />
        </label>
        <button type="button" class="btn" :disabled="!archiveFile || busy" @click="listArchive">List</button>
      </div>
      <p class="hint">Choosing a folder includes its contents. With no entries checked, the entire archive is extracted.</p>
      <ul v-if="archiveRows.length" class="names">
        <li v-for="entry in archiveRows" :key="entry.path">
          <label
            ><input type="checkbox" :checked="selectedEntries.includes(entry.path)" @change="toggleEntry(entry.path)" />
            {{ entry.path }}</label
          >
        </li>
      </ul>
      <div class="row">
        <button type="button" class="btn" @click="chooseFolder('extract')">Extract into</button>
        <span class="muted">{{ extractFolder?.name ?? 'Not chosen' }}</span>
        <button type="button" class="btn primary" :disabled="!archiveFile || !extractFolder || busy" @click="extractArchive">
          {{ selectedEntries.length ? `Extract selected (${selectedEntries.length})` : 'Extract all' }}
        </button>
      </div>
      <div class="row">
        <button type="button" class="btn" @click="choosePackFiles">Files to pack</button>
        <span class="muted">{{ packFiles.length ? `${packFiles.length} chosen` : 'None' }}</span>
        <label class="field"
          >Format
          <select v-model="packFormat" class="select" aria-label="Archive format">
            <option value="zip">ZIP</option>
            <option value="tar">TAR</option>
            <option value="tar-gz">TAR.GZ</option>
          </select>
        </label>
        <button type="button" class="btn primary" :disabled="!packFiles.length || busy" @click="createArchive">
          Create archive
        </button>
      </div>
    </template>

    <template v-else>
      <div class="row">
        <button type="button" class="btn" :disabled="busy" @click="chooseFolder('source')">Source folder</button>
        <span class="muted">{{ sourceFolder?.name ?? 'Not chosen' }}</span>
        <button type="button" class="btn" :disabled="busy" @click="chooseFolder('dest')">Destination folder</button>
        <span class="muted">{{ destFolder?.name ?? 'Not chosen' }}</span>
      </div>
      <div class="row">
        <button type="button" class="btn" :disabled="!sourceFolder || busy" @click="buildManifest">Build manifest</button>
        <button type="button" class="btn" :disabled="busy" @click="openManifest">Open a saved list</button>
        <button type="button" class="btn" :disabled="!transfer || busy" @click="saveManifest">Save manifest</button>
        <label class="field"
          >When a file is already there
          <select v-model="transferPolicy" :disabled="copying" class="select" aria-label="Destination conflict">
            <option value="review">Ask by leaving it</option>
            <option value="skip">Skip it</option>
            <option value="keepBoth">Keep both</option>
            <option value="replace">Replace it</option>
          </select>
        </label>
      </div>
      <div class="row">
        <button
          type="button"
          class="btn"
          :disabled="!transfer || !sourceFolder || !destFolder || busy"
          @click="reviewOrCopy(false)"
        >
          Review
        </button>
        <button type="button" class="btn primary" :disabled="!copyAllowed || busy" @click="reviewOrCopy(true)">
          Copy verified files
        </button>
      </div>
      <button v-if="copying" type="button" class="btn" :disabled="stop" @click="stop = true">
        {{ stop ? 'Stopping…' : 'Stop after this group' }}
      </button>
      <p v-if="transferPolicy === 'replace' && !review && !busy" class="hint">Review both folders before replacing files.</p>
      <p class="muted" role="status">
        {{ transferNote || 'A manifest records names and checksums. Copying stays on this computer.' }}
      </p>
      <template v-if="replacementNames.length">
        <ul class="names">
          <li v-for="name in replacementNames" :key="name">{{ name }}</li>
        </ul>
        <label
          ><input v-model="confirmed" type="checkbox" /> Replace the {{ replacementNames.length }} listed
          {{ replacementNames.length === 1 ? 'file' : 'files' }} in {{ destFolder?.name }}. This cannot be undone.</label
        >
      </template>
      <ul v-if="transferRows.length" class="names">
        <li v-for="item in transferRows.slice(0, transferLimit)" :key="item.relativePath">
          <span>{{ item.relativePath }}</span>
          <span
            v-if="
              (item.savedRelativePath || item.destinationPath) &&
              (item.savedRelativePath || item.destinationPath) !== item.relativePath
            "
            >→ {{ item.savedRelativePath || item.destinationPath }}</span
          >
          <span class="muted">{{ item.detail || (item.state === 'verifiedCopied' ? 'Copied and verified' : 'Ready') }}</span>
        </li>
      </ul>
      <button v-if="transferRows.length > transferLimit" type="button" class="btn" @click="transferLimit += PAGE">
        Show more ({{ transferRows.length - transferLimit }} remaining)
      </button>
    </template>
  </section>
</template>
<style scoped>
.files {
  height: 100%;
  padding: 20px 24px 32px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.tasks {
  width: fit-content;
  max-width: 100%;
  flex-wrap: wrap;
}
.tasks button {
  display: flex;
  align-items: center;
  gap: 7px;
}
fieldset {
  border: 1px solid var(--line);
  border-radius: 10px;
  padding: 12px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
}
.field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 0.85rem;
}
.input,
.select {
  min-width: 8rem;
}
.names {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.names li {
  overflow-wrap: anywhere;
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.bad {
  color: var(--danger, #9b2c2c);
}
textarea.input {
  min-height: 5rem;
  width: min(100%, 36rem);
}
</style>
