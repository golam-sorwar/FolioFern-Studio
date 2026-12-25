/** Pure helpers and data models for offline local file operations (F01–F05) and transfer manifests (X01). */
import type { RenameCase } from '@/bindings/RenameCase';
import type { RenamePreviewItem } from '@/bindings/RenamePreviewItem';
import type { RenameRule } from '@/bindings/RenameRule';
import type { RenameUndoEntry } from '@/bindings/RenameUndoEntry';
import type { RenameUndoManifest } from '@/bindings/RenameUndoManifest';
import type { IconName } from './icons';

export type { RenameCase, RenamePreviewItem, RenameRule, RenameUndoEntry, RenameUndoManifest };

export type LocalOpsTab = 'rename' | 'compare-folders' | 'sync' | 'archives' | 'transfer-manifest';

export interface LocalOpsTabMeta {
  id: LocalOpsTab;
  label: string;
  icon: IconName;
  summary: string;
}

export const LOCAL_OPS_TABS: readonly LocalOpsTabMeta[] = [
  {
    id: 'rename',
    label: 'Batch Rename',
    icon: 'pen',
    summary: 'Preview every new name before touching files, and undo safely with identity checks.',
  },
  {
    id: 'compare-folders',
    label: 'Compare Folders',
    icon: 'compare',
    summary: 'Compare two folders offline with content verification and duplicate checks.',
  },
  {
    id: 'sync',
    label: 'Sync Folders',
    icon: 'convert',
    summary: 'Review every copy and conflict before syncing. Deletions stay off unless confirmed.',
  },
  {
    id: 'archives',
    label: 'Archives',
    icon: 'layers',
    summary: 'Inspect, selectively extract, or create archives locally without keeping passwords.',
  },
  {
    id: 'transfer-manifest',
    label: 'Device Manifest',
    icon: 'checklist',
    summary: 'Review offline transfer manifests, changed inputs, and destination conflicts before copying.',
  },
];

// ---- F01: Batch Rename ----

export type RenameRuleKind = RenameRule['kind'];

export interface RenameRuleMeta {
  kind: RenameRuleKind;
  label: string;
}

export const RENAME_RULE_KINDS: readonly RenameRuleMeta[] = [
  { kind: 'prefix', label: 'Add prefix' },
  { kind: 'suffix', label: 'Add suffix' },
  { kind: 'number', label: 'Number sequence' },
  { kind: 'replace', label: 'Find & replace' },
  { kind: 'case', label: 'Change case' },
  { kind: 'pattern', label: 'Pattern template' },
  { kind: 'date-prefix', label: 'Date prefix' },
  { kind: 'mapping', label: 'CSV name mapping' },
];

export function createRenameRule(kind: RenameRuleKind): RenameRule {
  switch (kind) {
    case 'prefix':
      return { kind: 'prefix', text: '' };
    case 'suffix':
      return { kind: 'suffix', text: '' };
    case 'number':
      return { kind: 'number', start: 1, pad: 3, separator: '_', atStart: true };
    case 'replace':
      return { kind: 'replace', find: '', replace: '', caseSensitive: false, regex: false };
    case 'case':
      return { kind: 'case', mode: 'lower' };
    case 'pattern':
      return { kind: 'pattern', template: '{stem}_{n}.{ext}' };
    case 'date-prefix':
      return { kind: 'date-prefix', format: '%Y-%m-%d_' };
    case 'mapping':
      return { kind: 'mapping', pairs: {} };
  }
}

export function describeRenameRule(rule: RenameRule): string {
  switch (rule.kind) {
    case 'prefix':
      return rule.text ? `Prefix "${rule.text}"` : 'Prefix (empty)';
    case 'suffix':
      return rule.text ? `Suffix "${rule.text}"` : 'Suffix (empty)';
    case 'number':
      return `Number from ${rule.start} (pad ${rule.pad}, ${rule.atStart ? 'start' : 'end'})`;
    case 'replace':
      return rule.find ? `Replace "${rule.find}" with "${rule.replace}"` : 'Find & replace (empty)';
    case 'case':
      return `Case: ${rule.mode}`;
    case 'pattern':
      return `Pattern: ${rule.template || '(empty)'}`;
    case 'date-prefix':
      return `Date prefix: ${rule.format || '%Y-%m-%d_'}`;
    case 'mapping': {
      const count = Object.keys(rule.pairs).length;
      return `CSV mapping (${count} ${count === 1 ? 'pair' : 'pairs'})`;
    }
  }
}

export function hasPreviewErrors(items: readonly RenamePreviewItem[]): boolean {
  return items.some((item) => item.error !== null && item.error.trim().length > 0);
}

export function countChanges(items: readonly RenamePreviewItem[]): number {
  return items.filter((item) => item.changed && !item.error).length;
}

export function canApplyRename(items: readonly RenamePreviewItem[]): boolean {
  return items.length > 0 && !hasPreviewErrors(items) && countChanges(items) > 0;
}

/** The preview on screen is the rule that would be written. */
export function previewMatches(shown: string, rule: RenameRule): boolean {
  return shown !== '' && shown === JSON.stringify(rule);
}

export interface CsvMappingResult {
  pairs: Record<string, string>;
  errors: string[];
}

function parseCsvLine(line: string, delimiter: ',' | '\t'): string[] {
  const fields: string[] = [];
  let current = '';
  let inQuotes = false;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i] ?? '';
    if (inQuotes) {
      if (ch === '"') {
        if (line[i + 1] === '"') {
          current += '"';
          i++;
        } else {
          inQuotes = false;
        }
      } else {
        current += ch;
      }
    } else if (ch === '"') {
      inQuotes = true;
    } else if (ch === delimiter) {
      fields.push(current.trim());
      current = '';
    } else {
      current += ch;
    }
  }
  fields.push(current.trim());
  return fields;
}

function hasUnsafeFilenameChars(name: string): boolean {
  return (
    name.includes('/') ||
    name.includes('\\') ||
    name === '.' ||
    name === '..' ||
    name.includes('..') ||
    /[\u0000-\u001f]/.test(name)
  );
}

const HEADER_LEFT = new Set(['from', 'old', 'original', 'original_name', 'source', 'current']);
const HEADER_RIGHT = new Set(['to', 'new', 'proposed', 'proposed_name', 'target', 'renamed']);

/** Parses a two-column CSV or TSV rename mapping while rejecting path traversal or duplicate sources. */
export function parseCsvMapping(text: string): CsvMappingResult {
  const pairs: Record<string, string> = {};
  const errors: string[] = [];
  const rawLines = text.replace(/\r\n?/g, '\n').split('\n');
  let sawContentRow = false;

  for (let index = 0; index < rawLines.length; index++) {
    const line = (rawLines[index] ?? '').trim();
    if (!line) continue;

    const delimiter: ',' | '\t' = line.includes('\t') && !line.includes(',') ? '\t' : ',';
    const cells = parseCsvLine(line, delimiter);
    const lineNo = index + 1;

    if (cells.length < 2) {
      errors.push(`Line ${lineNo}: expected two columns (original, proposed).`);
      continue;
    }

    const from = (cells[0] ?? '').trim();
    const to = (cells[1] ?? '').trim();

    if (!sawContentRow && HEADER_LEFT.has(from.toLowerCase()) && HEADER_RIGHT.has(to.toLowerCase())) {
      sawContentRow = true;
      continue;
    }
    sawContentRow = true;

    if (!from || !to) {
      errors.push(`Line ${lineNo}: both original and proposed names are required.`);
      continue;
    }
    if (hasUnsafeFilenameChars(from) || hasUnsafeFilenameChars(to)) {
      errors.push(`Line ${lineNo}: file names cannot contain folder separators or traversal segments.`);
      continue;
    }
    if (Object.prototype.hasOwnProperty.call(pairs, from)) {
      errors.push(`Line ${lineNo}: duplicate source name "${from}".`);
      continue;
    }

    pairs[from] = to;
  }

  return { pairs, errors };
}

export interface RenameUndoHolder {
  manifest: RenameUndoManifest | null;
  lastRestored: number | null;
  feedback: string | null;
}

export function createUndoHolder(): RenameUndoHolder {
  return { manifest: null, lastRestored: null, feedback: null };
}

export function holdUndoManifest(manifest: RenameUndoManifest): RenameUndoHolder {
  const count = manifest.entries.length;
  return {
    manifest,
    lastRestored: null,
    feedback: `Renamed ${count} ${count === 1 ? 'file' : 'files'}. Undo is ready with file identity verification.`,
  };
}

export function clearUndo(): RenameUndoHolder {
  return { manifest: null, lastRestored: null, feedback: null };
}

export function formatUndoFeedback(restoredCount: number, manifest: RenameUndoManifest): string {
  const total = manifest.entries.length;
  if (restoredCount === total) {
    return `Restored ${restoredCount} of ${total} ${total === 1 ? 'file' : 'files'} after verifying file size and timestamp.`;
  }
  const skipped = Math.max(0, total - restoredCount);
  return `Restored ${restoredCount} of ${total} files. ${skipped} ${skipped === 1 ? 'file was' : 'files were'} left untouched because content or metadata changed after renaming.`;
}

// ---- F02: Folder Compare ----

export type FolderSide = 'left' | 'right';
export type FolderDiffStatus = 'identical' | 'changed' | 'left-only' | 'right-only' | 'probable-duplicate';

export const FOLDER_DIFF_STATUSES: ReadonlyArray<{ value: FolderDiffStatus; label: string }> = [
  { value: 'identical', label: 'Identical' },
  { value: 'changed', label: 'Changed' },
  { value: 'left-only', label: 'Left only' },
  { value: 'right-only', label: 'Right only' },
  { value: 'probable-duplicate', label: 'Probable duplicate' },
];

export interface SidePath {
  side: FolderSide;
  relativePath: string;
}

export interface FolderDiffEntry {
  relativePath: string;
  status: FolderDiffStatus;
  leftSize: number | null;
  rightSize: number | null;
  leftSha256?: string | null;
  rightSha256?: string | null;
  contentCompared: boolean;
  duplicateCounterparts?: string[];
}

export interface DuplicateGroup {
  size: number;
  sha256: string | null;
  contentVerified: boolean;
  deletionSuggested?: boolean;
  paths: SidePath[];
}

export interface InaccessiblePath {
  side: FolderSide;
  relativePath: string;
  reason: string;
}

export interface FolderCompareSummary {
  identical: number;
  changed: number;
  leftOnly: number;
  rightOnly: number;
  probableDuplicate: number;
  leftFiles: number;
  rightFiles: number;
  leftBytes: number;
  rightBytes: number;
  excludedCount: number;
  skippedSymlinks: number;
  inaccessibleCount: number;
  hardLinkGroups: number;
}

export interface FolderCompareReport {
  entries: FolderDiffEntry[];
  probableDuplicates: DuplicateGroup[];
  inaccessible: InaccessiblePath[];
  warnings: string[];
  summary: FolderCompareSummary;
}

export function normalizeFolderStatus(raw: string): FolderDiffStatus {
  switch (raw) {
    case 'identical':
      return 'identical';
    case 'changed':
      return 'changed';
    case 'left-only':
    case 'leftOnly':
      return 'left-only';
    case 'right-only':
    case 'rightOnly':
      return 'right-only';
    case 'probable-duplicate':
    case 'probableDuplicate':
      return 'probable-duplicate';
    default:
      return 'changed';
  }
}

export function normalizeCompareReport(raw: unknown): FolderCompareReport {
  const data = (raw && typeof raw === 'object' ? raw : {}) as Partial<FolderCompareReport>;
  const entries: FolderDiffEntry[] = Array.isArray(data.entries)
    ? data.entries.map((entry) => ({
        relativePath: String(entry.relativePath ?? ''),
        status: normalizeFolderStatus(String(entry.status ?? 'changed')),
        leftSize: typeof entry.leftSize === 'number' ? entry.leftSize : null,
        rightSize: typeof entry.rightSize === 'number' ? entry.rightSize : null,
        leftSha256: typeof entry.leftSha256 === 'string' ? entry.leftSha256 : null,
        rightSha256: typeof entry.rightSha256 === 'string' ? entry.rightSha256 : null,
        contentCompared: Boolean(entry.contentCompared),
        duplicateCounterparts: Array.isArray(entry.duplicateCounterparts) ? entry.duplicateCounterparts.map(String) : [],
      }))
    : [];

  const probableDuplicates: DuplicateGroup[] = Array.isArray(data.probableDuplicates)
    ? data.probableDuplicates.map((group) => ({
        size: Number(group.size ?? 0),
        sha256: typeof group.sha256 === 'string' ? group.sha256 : null,
        contentVerified: group.contentVerified === true,
        deletionSuggested: group.contentVerified === true && group.deletionSuggested === true,
        paths: Array.isArray(group.paths)
          ? group.paths.map((p) => ({
              side: p.side === 'right' ? 'right' : 'left',
              relativePath: String(p.relativePath ?? ''),
            }))
          : [],
      }))
    : [];

  const inaccessible: InaccessiblePath[] = Array.isArray(data.inaccessible)
    ? data.inaccessible.map((item) => ({
        side: item.side === 'right' ? 'right' : 'left',
        relativePath: String(item.relativePath ?? ''),
        reason: String(item.reason ?? 'Unreadable'),
      }))
    : [];

  const summary = data.summary ?? {
    identical: entries.filter((e) => e.status === 'identical').length,
    changed: entries.filter((e) => e.status === 'changed').length,
    leftOnly: entries.filter((e) => e.status === 'left-only').length,
    rightOnly: entries.filter((e) => e.status === 'right-only').length,
    probableDuplicate: entries.filter((e) => e.status === 'probable-duplicate').length,
    leftFiles: entries.filter((e) => e.leftSize !== null).length,
    rightFiles: entries.filter((e) => e.rightSize !== null).length,
    leftBytes: 0,
    rightBytes: 0,
    excludedCount: 0,
    skippedSymlinks: 0,
    inaccessibleCount: inaccessible.length,
    hardLinkGroups: 0,
  };

  return {
    entries,
    probableDuplicates,
    inaccessible,
    warnings: Array.isArray(data.warnings) ? data.warnings.map(String) : [],
    summary,
  };
}

export function filterCompareEntries(
  entries: readonly FolderDiffEntry[],
  statuses: readonly FolderDiffStatus[],
  query = '',
): FolderDiffEntry[] {
  const allowed = new Set(statuses);
  const needle = query.trim().toLowerCase();
  return entries.filter((entry) => {
    if (allowed.size > 0 && !allowed.has(entry.status)) return false;
    if (needle && !entry.relativePath.toLowerCase().includes(needle)) return false;
    return true;
  });
}

/** Duplicate deletion may only be suggested after SHA-256 content verification succeeds. */
export function canSuggestDuplicateDelete(group: Pick<DuplicateGroup, 'contentVerified'>): boolean {
  return group.contentVerified === true;
}

export interface InaccessibleSummary {
  total: number;
  leftCount: number;
  rightCount: number;
  byReason: Array<{ reason: string; count: number }>;
}

export function summarizeInaccessiblePaths(items: readonly InaccessiblePath[]): InaccessibleSummary {
  let leftCount = 0;
  let rightCount = 0;
  const counts = new Map<string, number>();

  for (const item of items) {
    if (item.side === 'left') leftCount++;
    else rightCount++;
    const key = item.reason.trim() || 'Unreadable';
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }

  const byReason = [...counts.entries()]
    .map(([reason, count]) => ({ reason, count }))
    .sort((a, b) => b.count - a.count || a.reason.localeCompare(b.reason));

  return {
    total: items.length,
    leftCount,
    rightCount,
    byReason,
  };
}

// ---- F03: Reviewed Sync ----

export type SyncDirection = 'one-way-update' | 'two-way-reviewed';
export type SyncConflictPolicy = 'preview' | 'keep-both' | 'prefer-left' | 'prefer-right' | 'skip';
export type SyncActionKind =
  'copy-left-to-right' | 'copy-right-to-left' | 'keep-both' | 'delete-left' | 'delete-right' | 'conflict' | 'skip';

export interface SyncConflictPolicyOption {
  value: SyncConflictPolicy;
  label: string;
  hint: string;
}

export const SYNC_CONFLICT_POLICIES: readonly SyncConflictPolicyOption[] = [
  { value: 'preview', label: 'Preview only', hint: 'Flag conflicting files for review without changing either side.' },
  { value: 'keep-both', label: 'Keep both', hint: 'Save a non-destructive conflict copy so neither version is lost.' },
  { value: 'prefer-left', label: 'Prefer left', hint: 'Replace conflicting right files with the left version.' },
  { value: 'prefer-right', label: 'Prefer right', hint: 'Replace conflicting left files with the right version.' },
  { value: 'skip', label: 'Skip conflicts', hint: 'Leave both sides untouched whenever a file changed on both sides.' },
];

export interface SyncPlanItem {
  relativePath: string;
  action: SyncActionKind;
  reason: string;
  bytesToTransfer: number;
  requiresDeleteConfirmation: boolean;
  conflictCopyPath: string | null;
}

export interface SyncPlan {
  planId: string;
  direction: SyncDirection;
  conflictPolicy: SyncConflictPolicy;
  items: SyncPlanItem[];
  totalBytesToCopy: number;
  copyCount: number;
  conflictCount: number;
  keepBothCount: number;
  deleteCount: number;
  largeDelete: boolean;
  pendingDeleteCount: number;
  skippedCount: number;
  deleteConfirmationRequired: boolean;
  deletesConfirmed: boolean;
  inaccessible: InaccessiblePath[];
  warnings: string[];
}

export interface SyncCheckpointSummary {
  planId: string;
  completedCount: number;
  totalCount: number;
  completedBytes: number;
  canResume: boolean;
}

export interface SyncResumeBanner {
  visible: boolean;
  title: string;
  detail: string;
  remainingCount: number;
}

export interface SyncExecutionReport {
  planId: string;
  copiedCount: number;
  keptBothCount: number;
  deletedCount: number;
  resumedFromCheckpoint: number;
  skippedCount: number;
  conflictCount: number;
  failedCount: number;
  remainingCount: number;
  bytesCopied: number;
}

function normalizeSyncDirection(raw: string): SyncDirection {
  return raw === 'two-way-reviewed' || raw === 'twoWayReviewed' ? 'two-way-reviewed' : 'one-way-update';
}

function normalizeConflictPolicy(raw: string): SyncConflictPolicy {
  switch (raw) {
    case 'keep-both':
    case 'keepBoth':
      return 'keep-both';
    case 'prefer-left':
    case 'preferLeft':
      return 'prefer-left';
    case 'prefer-right':
    case 'preferRight':
      return 'prefer-right';
    case 'skip':
      return 'skip';
    default:
      return 'preview';
  }
}

function normalizeSyncAction(raw: string): SyncActionKind {
  switch (raw) {
    case 'copy-left-to-right':
    case 'copyLeftToRight':
      return 'copy-left-to-right';
    case 'copy-right-to-left':
    case 'copyRightToLeft':
      return 'copy-right-to-left';
    case 'keep-both':
    case 'keepBoth':
      return 'keep-both';
    case 'delete-left':
    case 'deleteLeft':
      return 'delete-left';
    case 'delete-right':
    case 'deleteRight':
      return 'delete-right';
    case 'conflict':
      return 'conflict';
    default:
      return 'skip';
  }
}

/** Strips any host filesystem root fields from backend sync plans so only relative names stay in UI state. */
export function normalizeSyncPlan(raw: unknown): SyncPlan {
  const data = (raw && typeof raw === 'object' ? raw : {}) as Partial<SyncPlan>;
  const items: SyncPlanItem[] = Array.isArray(data.items)
    ? data.items.map((item) => ({
        relativePath: String(item.relativePath ?? ''),
        action: normalizeSyncAction(String(item.action ?? 'skip')),
        reason: String(item.reason ?? ''),
        bytesToTransfer: Number(item.bytesToTransfer ?? 0),
        requiresDeleteConfirmation: Boolean(item.requiresDeleteConfirmation),
        conflictCopyPath: typeof item.conflictCopyPath === 'string' ? item.conflictCopyPath : null,
      }))
    : [];

  return {
    planId: String(data.planId ?? ''),
    direction: normalizeSyncDirection(String(data.direction ?? 'one-way-update')),
    conflictPolicy: normalizeConflictPolicy(String(data.conflictPolicy ?? 'preview')),
    items,
    totalBytesToCopy: Number(data.totalBytesToCopy ?? 0),
    copyCount: Number(data.copyCount ?? 0),
    conflictCount: Number(data.conflictCount ?? 0),
    keepBothCount: Number(data.keepBothCount ?? 0),
    deleteCount: Number(data.deleteCount ?? 0),
    largeDelete: Boolean(data.largeDelete),
    pendingDeleteCount: Number(data.pendingDeleteCount ?? 0),
    skippedCount: Number(data.skippedCount ?? 0),
    deleteConfirmationRequired: Boolean(data.deleteConfirmationRequired),
    deletesConfirmed: Boolean(data.deletesConfirmed),
    inaccessible: Array.isArray(data.inaccessible) ? data.inaccessible : [],
    warnings: Array.isArray(data.warnings) ? data.warnings.map(String) : [],
  };
}

/** Blocks sync execution whenever deletions are planned or pending without explicit user confirmation. */
export function canExecuteSync(
  plan: Pick<SyncPlan, 'deleteConfirmationRequired' | 'deleteCount' | 'pendingDeleteCount'> | null,
  confirmedDeletes: boolean,
): boolean {
  if (!plan) return false;
  if (plan.deleteConfirmationRequired && !confirmedDeletes) return false;
  if ((plan.deleteCount > 0 || plan.pendingDeleteCount > 0) && !confirmedDeletes) return false;
  return true;
}

export function buildResumeBanner(checkpoint: SyncCheckpointSummary | null): SyncResumeBanner {
  if (!checkpoint || !checkpoint.canResume) {
    return { visible: false, title: '', detail: '', remainingCount: 0 };
  }
  const remainingCount = Math.max(0, checkpoint.totalCount - checkpoint.completedCount);
  if (remainingCount === 0) {
    return { visible: false, title: '', detail: '', remainingCount: 0 };
  }
  return {
    visible: true,
    title: 'Interrupted sync checkpoint found',
    detail: `${checkpoint.completedCount} of ${checkpoint.totalCount} verified files are already done. ${remainingCount} ${remainingCount === 1 ? 'file remains' : 'files remain'}.`,
    remainingCount,
  };
}

// ---- F04–F05: Archive Workspace ----

export type ArchiveFormatId = 'zip' | 'tar' | 'tar.gz' | 'gzip' | '7z';

export interface ArchiveFormatCapability {
  id: ArchiveFormatId;
  label: string;
  extensions: readonly string[];
  multiEntry: boolean;
  canInspect: boolean;
  canExtract: boolean;
  canCreate: boolean;
  supportsPassword: boolean;
  note: string;
}

export const ARCHIVE_FORMAT_MATRIX: readonly ArchiveFormatCapability[] = [
  {
    id: 'zip',
    label: 'ZIP',
    extensions: ['.zip'],
    multiEntry: true,
    canInspect: true,
    canExtract: true,
    canCreate: true,
    supportsPassword: true,
    note: 'Multi-entry archive with selective extraction and optional password encryption.',
  },
  {
    id: 'tar',
    label: 'TAR',
    extensions: ['.tar'],
    multiEntry: true,
    canInspect: true,
    canExtract: true,
    canCreate: true,
    supportsPassword: false,
    note: 'Uncompressed multi-entry archive preserving folder structure.',
  },
  {
    id: 'tar.gz',
    label: 'TAR.GZ',
    extensions: ['.tar.gz', '.tgz'],
    multiEntry: true,
    canInspect: true,
    canExtract: true,
    canCreate: true,
    supportsPassword: false,
    note: 'Multi-entry TAR archive compressed with GZIP.',
  },
  {
    id: 'gzip',
    label: 'GZIP (single stream)',
    extensions: ['.gz'],
    multiEntry: false,
    canInspect: true,
    canExtract: true,
    canCreate: false,
    supportsPassword: false,
    note: 'A single compressed file, not an archive of several. Pack a set of files as TAR.GZ.',
  },
  {
    id: '7z',
    label: '7Z',
    extensions: ['.7z'],
    multiEntry: true,
    canInspect: false,
    canExtract: false,
    canCreate: false,
    supportsPassword: false,
    note: 'Not supported on this computer yet. Extract it with another program.',
  },
];

export function getArchiveFormatInfo(id: ArchiveFormatId): ArchiveFormatCapability {
  return ARCHIVE_FORMAT_MATRIX.find((item) => item.id === id) ?? ARCHIVE_FORMAT_MATRIX[0]!;
}

export function isSingleStreamFormat(id: ArchiveFormatId): boolean {
  return !getArchiveFormatInfo(id).multiEntry;
}

export interface ArchiveEntry {
  path: string;
  isDir: boolean;
  size: number;
  compressedSize: number | null;
  encrypted: boolean;
  unsafePath?: boolean;
}

export interface ArchiveInspection {
  format: ArchiveFormatId;
  multiEntry: boolean;
  encrypted: boolean;
  entries: ArchiveEntry[];
  warnings: string[];
}

export function filterArchiveEntries(entries: readonly ArchiveEntry[], query: string, filesOnly = false): ArchiveEntry[] {
  const needle = query.trim().toLowerCase();
  return entries.filter((entry) => {
    if (filesOnly && entry.isDir) return false;
    if (needle && !entry.path.toLowerCase().includes(needle)) return false;
    return true;
  });
}

export function toggleArchiveSelection(selected: ReadonlySet<string>, entryPath: string): Set<string> {
  const next = new Set(selected);
  if (next.has(entryPath)) next.delete(entryPath);
  else next.add(entryPath);
  return next;
}

export function selectAllSafeEntries(entries: readonly ArchiveEntry[]): Set<string> {
  const selected = new Set<string>();
  for (const entry of entries) {
    if (!entry.isDir && !entry.unsafePath) {
      selected.add(entry.path);
    }
  }
  return selected;
}

export function summarizeArchiveSelection(
  entries: readonly ArchiveEntry[],
  selected: ReadonlySet<string>,
): { count: number; totalBytes: number; encryptedCount: number } {
  let count = 0;
  let totalBytes = 0;
  let encryptedCount = 0;
  for (const entry of entries) {
    if (!selected.has(entry.path)) continue;
    count++;
    totalBytes += entry.size;
    if (entry.encrypted) encryptedCount++;
  }
  return { count, totalBytes, encryptedCount };
}

/**
 * Reads a transient archive password, clears the reactive field immediately, and guarantees it stays cleared
 * even when the operation rejects (such as on a wrong password).
 */
export async function clearPasswordAfterCall<T>(
  getPassword: () => string,
  setPassword: (value: string) => void,
  work: (password: string) => Promise<T>,
): Promise<T> {
  const secret = getPassword();
  setPassword('');
  try {
    return await work(secret);
  } finally {
    setPassword('');
  }
}

// ---- X01: Offline Transfer Manifest ----

export type ManifestRowStatus =
  'ready' | 'verified' | 'copied' | 'skipped' | 'input-changed-review' | 'destination-conflict' | 'failed';

export interface TransferManifestRow {
  id: string;
  relativePath: string;
  size: number;
  sha256: string | null;
  status: ManifestRowStatus;
  detail?: string | null;
  copiedBytes?: number;
}

export interface TransferManifest {
  manifestId: string;
  createdAt?: string;
  sourceLabel: string;
  destinationLabel: string;
  rows: TransferManifestRow[];
}

export interface TransferManifestTotals {
  totalFiles: number;
  totalBytes: number;
  completedFiles: number;
  completedBytes: number;
  readyCount: number;
  verifiedCount: number;
  skippedCount: number;
  inputChangedCount: number;
  conflictCount: number;
  failedCount: number;
  needsReviewCount: number;
  progressPercent: number;
}

export function isManifestReviewRow(row: Pick<TransferManifestRow, 'status'>): boolean {
  return row.status === 'input-changed-review' || row.status === 'destination-conflict';
}

export function manifestRowsNeedingReview(rows: readonly TransferManifestRow[]): TransferManifestRow[] {
  return rows.filter(isManifestReviewRow);
}

export function summarizeTransferManifest(manifest: TransferManifest): TransferManifestTotals {
  let totalBytes = 0;
  let completedFiles = 0;
  let completedBytes = 0;
  let readyCount = 0;
  let verifiedCount = 0;
  let skippedCount = 0;
  let inputChangedCount = 0;
  let conflictCount = 0;
  let failedCount = 0;

  for (const row of manifest.rows) {
    totalBytes += row.size;
    switch (row.status) {
      case 'verified':
        verifiedCount++;
        completedFiles++;
        completedBytes += row.size;
        break;
      case 'copied':
        completedFiles++;
        completedBytes += row.copiedBytes ?? row.size;
        break;
      case 'ready':
        readyCount++;
        break;
      case 'skipped':
        skippedCount++;
        break;
      case 'input-changed-review':
        inputChangedCount++;
        break;
      case 'destination-conflict':
        conflictCount++;
        break;
      case 'failed':
        failedCount++;
        break;
    }
  }

  const totalFiles = manifest.rows.length;
  const needsReviewCount = inputChangedCount + conflictCount;
  const progressPercent =
    totalBytes > 0
      ? Math.min(100, Math.round((completedBytes / totalBytes) * 100))
      : totalFiles > 0
        ? Math.min(100, Math.round((completedFiles / totalFiles) * 100))
        : 0;

  return {
    totalFiles,
    totalBytes,
    completedFiles,
    completedBytes,
    readyCount,
    verifiedCount,
    skippedCount,
    inputChangedCount,
    conflictCount,
    failedCount,
    needsReviewCount,
    progressPercent,
  };
}

export function manifestStatusLabel(status: ManifestRowStatus): string {
  switch (status) {
    case 'ready':
      return 'Ready';
    case 'verified':
      return 'Verified';
    case 'copied':
      return 'Copied';
    case 'skipped':
      return 'Skipped';
    case 'input-changed-review':
      return 'Input changed — review';
    case 'destination-conflict':
      return 'Destination conflict';
    case 'failed':
      return 'Failed';
  }
}

export function manifestStatusTone(status: ManifestRowStatus): 'good' | 'warn' | 'bad' | 'neutral' {
  switch (status) {
    case 'verified':
    case 'copied':
      return 'good';
    case 'input-changed-review':
    case 'destination-conflict':
      return 'warn';
    case 'failed':
      return 'bad';
    default:
      return 'neutral';
  }
}
