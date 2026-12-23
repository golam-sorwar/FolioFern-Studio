/** Pure types and helpers for Screen Capture (S01), Annotate & Conceal (S02), Extract & Measure (S03), and Recording (S04). */
import type { DataColumnMeta, DataRow, DataTable } from '@/lib/data';

/* ─────────────────────────── S01: Screen Capture ─────────────────────────── */

export type CaptureMode = 'region' | 'display' | 'window' | 'scroll';
export type PermissionState = 'granted' | 'denied' | 'cancelled' | 'unsupported';

export interface DisplayInfo {
  id: string;
  name: string;
  x: number;
  y: number;
  width: number;
  height: number;
  scaleFactor: number;
  primary: boolean;
}

export interface CaptureRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface CaptureOptions {
  mode: CaptureMode;
  delaySeconds: number;
  includeCursor: boolean;
  displayId: string | null;
  shortcut: string;
}

export interface CaptureOutcome {
  status: PermissionState;
  assetId: string | null;
  rect: CaptureRect | null;
  savedPixels: boolean;
  message: string;
}

export interface ShortcutValidation {
  valid: boolean;
  normalized: string;
  reason: string | null;
}

const MODIFIER_MAP: Record<string, string> = {
  ctrl: 'Ctrl',
  control: 'Ctrl',
  cmd: 'Cmd',
  command: 'Cmd',
  meta: 'Cmd',
  super: 'Cmd',
  alt: 'Alt',
  option: 'Alt',
  shift: 'Shift',
};

const ALLOWED_KEYS = new Set([
  ...'ABCDEFGHIJKLMNOPQRSTUVWXYZ'.split(''),
  ...'0123456789'.split(''),
  'F1',
  'F2',
  'F3',
  'F4',
  'F5',
  'F6',
  'F7',
  'F8',
  'F9',
  'F10',
  'F11',
  'F12',
  'PRINTSCREEN',
  'SPACE',
  'TAB',
  'ENTER',
  'ESCAPE',
]);

export function defaultCaptureOptions(displayId: string | null = null): CaptureOptions {
  return {
    mode: 'region',
    delaySeconds: 0,
    includeCursor: false,
    displayId,
    shortcut: 'Ctrl+Shift+S',
  };
}

/** Interactive screen capture and recording can never run as unattended recipe steps. */
export function isAutomatedRecipeAllowed(_mode: CaptureMode): false {
  return false;
}

export function validateShortcut(raw: string): ShortcutValidation {
  const parts = raw
    .split('+')
    .map((p) => p.trim())
    .filter(Boolean);

  if (parts.length < 2) {
    return { valid: false, normalized: '', reason: 'Include at least one modifier and a key (for example Ctrl+Shift+S).' };
  }

  const modifiers: string[] = [];
  const keys: string[] = [];

  for (const part of parts) {
    const mod = MODIFIER_MAP[part.toLowerCase()];
    if (mod) {
      if (!modifiers.includes(mod)) modifiers.push(mod);
    } else {
      const upper = part.toUpperCase();
      if (!ALLOWED_KEYS.has(upper)) {
        return { valid: false, normalized: '', reason: `Unsupported shortcut key "${part}".` };
      }
      keys.push(upper);
    }
  }

  if (modifiers.length === 0) {
    return { valid: false, normalized: '', reason: 'Shortcut must include Ctrl, Cmd, Alt, or Shift.' };
  }
  if (keys.length !== 1) {
    return { valid: false, normalized: '', reason: 'Shortcut must specify exactly one primary key.' };
  }

  const order = ['Ctrl', 'Cmd', 'Alt', 'Shift'];
  modifiers.sort((a, b) => order.indexOf(a) - order.indexOf(b));
  const key = keys[0] ?? '';
  return {
    valid: true,
    normalized: [...modifiers, key].join('+'),
    reason: null,
  };
}

function safeScale(scaleFactor: number): number {
  return Number.isFinite(scaleFactor) && scaleFactor > 0 ? scaleFactor : 1;
}

export function logicalToPhysicalRect(rect: CaptureRect, scaleFactor: number): CaptureRect {
  const scale = safeScale(scaleFactor);
  return {
    x: Math.round(rect.x * scale),
    y: Math.round(rect.y * scale),
    width: Math.max(0, Math.round(rect.width * scale)),
    height: Math.max(0, Math.round(rect.height * scale)),
  };
}

export function physicalToLogicalRect(rect: CaptureRect, scaleFactor: number): CaptureRect {
  const scale = safeScale(scaleFactor);
  return {
    x: Math.round((rect.x / scale) * 100) / 100,
    y: Math.round((rect.y / scale) * 100) / 100,
    width: Math.max(0, Math.round((rect.width / scale) * 100) / 100),
    height: Math.max(0, Math.round((rect.height / scale) * 100) / 100),
  };
}

export function clampRectToDisplay(rect: CaptureRect, display: DisplayInfo): CaptureRect {
  const x0 = Math.max(display.x, Math.min(rect.x, display.x + display.width));
  const y0 = Math.max(display.y, Math.min(rect.y, display.y + display.height));
  const x1 = Math.max(x0, Math.min(rect.x + Math.max(0, rect.width), display.x + display.width));
  const y1 = Math.max(y0, Math.min(rect.y + Math.max(0, rect.height), display.y + display.height));
  return { x: x0, y: y0, width: x1 - x0, height: y1 - y0 };
}

/**
 * Resolves a capture permission result.
 * Denied, cancelled, or unsupported states NEVER retain or save pixels.
 */
export function resolveCapturePermission(
  state: PermissionState,
  candidateAssetId: string | null,
  rect: CaptureRect | null,
): CaptureOutcome {
  if (state === 'denied') {
    return {
      status: 'denied',
      assetId: null,
      rect: null,
      savedPixels: false,
      message: 'Screen capture permission was denied. No pixels were saved. Grant access in system settings and try again.',
    };
  }
  if (state === 'cancelled') {
    return {
      status: 'cancelled',
      assetId: null,
      rect: null,
      savedPixels: false,
      message: 'Capture cancelled. No pixels were saved.',
    };
  }
  if (state === 'unsupported') {
    return {
      status: 'unsupported',
      assetId: null,
      rect: null,
      savedPixels: false,
      message: 'This capture mode is not supported in the current desktop session. No pixels were saved.',
    };
  }
  if (!candidateAssetId) {
    return {
      status: 'cancelled',
      assetId: null,
      rect: null,
      savedPixels: false,
      message: 'No capture image was produced.',
    };
  }
  return {
    status: 'granted',
    assetId: candidateAssetId,
    rect,
    savedPixels: true,
    message: 'Capture ready for annotation or export.',
  };
}

/* ─────────────────────────── S02: Annotate & Conceal ─────────────────────────── */

export type ReversibleTool = 'arrow' | 'step' | 'highlight' | 'box' | 'text' | 'crop' | 'blur' | 'pixelate';
export type DestructiveTool = 'permanent-remove';
export type AnnotationTool = ReversibleTool | DestructiveTool;
export type CaptureExportFormat = 'png' | 'jpeg' | 'webp' | 'pdf' | 'clipboard';

export interface AnnotationItem {
  id: string;
  tool: ReversibleTool;
  rect: CaptureRect;
  colour: string;
  strokeWidth: number;
  text?: string;
  stepNumber?: number;
}

export interface PermanentRemovalRegion {
  id: string;
  rect: CaptureRect;
  fillColour: string;
  appliedAt: number;
  irreversible: true;
}

export interface AnnotationHistory {
  past: AnnotationItem[][];
  present: AnnotationItem[];
  future: AnnotationItem[][];
  /** Permanent removals are stored outside reversible history so undo never resurrects removed content. */
  permanentRemovals: PermanentRemovalRegion[];
  metadataStripped: boolean;
  layersFlattened: boolean;
}

export function isDestructiveTool(tool: AnnotationTool): tool is DestructiveTool {
  return tool === 'permanent-remove';
}

export function createAnnotationHistory(): AnnotationHistory {
  return {
    past: [],
    present: [],
    future: [],
    permanentRemovals: [],
    metadataStripped: false,
    layersFlattened: false,
  };
}

export function nextStepNumber(items: AnnotationItem[]): number {
  let max = 0;
  for (const item of items) {
    if (item.tool === 'step' && typeof item.stepNumber === 'number' && item.stepNumber > max) {
      max = item.stepNumber;
    }
  }
  return max + 1;
}

export function addAnnotation(history: AnnotationHistory, item: AnnotationItem): AnnotationHistory {
  const nextItem: AnnotationItem =
    item.tool === 'step' && item.stepNumber === undefined
      ? { ...item, stepNumber: nextStepNumber(history.present) }
      : { ...item };
  return {
    ...history,
    past: [...history.past.slice(-99), history.present],
    present: [...history.present, nextItem],
    future: [],
  };
}

export function removeAnnotation(history: AnnotationHistory, id: string): AnnotationHistory {
  const next = history.present.filter((item) => item.id !== id);
  if (next.length === history.present.length) return history;
  return {
    ...history,
    past: [...history.past.slice(-99), history.present],
    present: next,
    future: [],
  };
}

export function canUndoAnnotation(history: AnnotationHistory): boolean {
  return history.past.length > 0;
}

export function canRedoAnnotation(history: AnnotationHistory): boolean {
  return history.future.length > 0;
}

export function undoAnnotation(history: AnnotationHistory): AnnotationHistory {
  const previous = history.past[history.past.length - 1];
  if (!previous) return history;
  return {
    ...history,
    past: history.past.slice(0, -1),
    present: previous,
    future: [history.present, ...history.future],
  };
}

export function redoAnnotation(history: AnnotationHistory): AnnotationHistory {
  const next = history.future[0];
  if (!next) return history;
  return {
    ...history,
    past: [...history.past, history.present],
    present: next,
    future: history.future.slice(1),
  };
}

/**
 * Commits a destructive permanent removal region.
 * Explicitly clears reversible undo restore of removed pixels, forces metadata stripping, and marks layers flattened.
 */
export function commitPermanentRemoval(
  history: AnnotationHistory,
  id: string,
  rect: CaptureRect,
  fillColour = '#1D1D1F',
  appliedAt = Date.now(),
): AnnotationHistory {
  const region: PermanentRemovalRegion = {
    id,
    rect: {
      x: Math.round(rect.x),
      y: Math.round(rect.y),
      width: Math.max(1, Math.round(rect.width)),
      height: Math.max(1, Math.round(rect.height)),
    },
    fillColour,
    appliedAt,
    irreversible: true,
  };
  return {
    ...history,
    permanentRemovals: [...history.permanentRemovals, region],
    metadataStripped: true,
    layersFlattened: true,
  };
}

/* ─────────────────────────── S03: Extract & Measure ─────────────────────────── */

export type OcrCaptureMode = 'plain-text' | 'code-indent' | 'table';

export interface SampledColourInfo {
  r: number;
  g: number;
  b: number;
  a: number;
  hex: string;
  rgb: string;
  hsl: string;
}

export interface RulerSpan {
  dx: number;
  dy: number;
  physicalPx: number;
  logicalDip: number;
  scaleFactor: number;
  angleDeg: number;
}

export interface ScrollStitchSeam {
  frameIndex: number;
  overlapRows: number;
  confidence: number;
  uncertain: boolean;
}

export interface OcrTableExtraction {
  headers: string[];
  rows: string[][];
  doubtfulCells: [number, number][];
}

function clampByte(n: number): number {
  if (!Number.isFinite(n)) return 0;
  return Math.max(0, Math.min(255, Math.round(n)));
}

export function rgbaToHex(r: number, g: number, b: number, a = 255): string {
  const rb = clampByte(r);
  const gb = clampByte(g);
  const bb = clampByte(b);
  const ab = clampByte(a);
  const hex2 = (v: number) => v.toString(16).toUpperCase().padStart(2, '0');
  return ab === 255 ? `#${hex2(rb)}${hex2(gb)}${hex2(bb)}` : `#${hex2(rb)}${hex2(gb)}${hex2(bb)}${hex2(ab)}`;
}

export function rgbaToRgb(r: number, g: number, b: number, a = 255): string {
  const rb = clampByte(r);
  const gb = clampByte(g);
  const bb = clampByte(b);
  const ab = clampByte(a);
  return ab === 255 ? `rgb(${rb}, ${gb}, ${bb})` : `rgba(${rb}, ${gb}, ${bb}, ${(ab / 255).toFixed(2)})`;
}

export function rgbaToHsl(r: number, g: number, b: number, a = 255): string {
  const rb = clampByte(r) / 255;
  const gb = clampByte(g) / 255;
  const bb = clampByte(b) / 255;
  const ab = clampByte(a);

  const max = Math.max(rb, gb, bb);
  const min = Math.min(rb, gb, bb);
  const delta = max - min;
  const l = (max + min) / 2;
  const s = delta === 0 ? 0 : delta / (1 - Math.abs(2 * l - 1));

  let h = 0;
  if (delta !== 0) {
    if (max === rb) {
      h = 60 * (((gb - bb) / delta) % 6);
    } else if (max === gb) {
      h = 60 * ((bb - rb) / delta + 2);
    } else {
      h = 60 * ((rb - gb) / delta + 4);
    }
  }
  const hDeg = ((Math.round(h) % 360) + 360) % 360;
  const sPct = Math.round(s * 100);
  const lPct = Math.round(l * 100);

  return ab === 255 ? `hsl(${hDeg}, ${sPct}%, ${lPct}%)` : `hsla(${hDeg}, ${sPct}%, ${lPct}%, ${(ab / 255).toFixed(2)})`;
}

export function sampleRgba(r: number, g: number, b: number, a = 255): SampledColourInfo {
  const rb = clampByte(r);
  const gb = clampByte(g);
  const bb = clampByte(b);
  const ab = clampByte(a);
  return {
    r: rb,
    g: gb,
    b: bb,
    a: ab,
    hex: rgbaToHex(rb, gb, bb, ab),
    rgb: rgbaToRgb(rb, gb, bb, ab),
    hsl: rgbaToHsl(rb, gb, bb, ab),
  };
}

export function measureSpan(x1: number, y1: number, x2: number, y2: number, scaleFactor = 1): RulerSpan {
  const sx1 = Number.isFinite(x1) ? x1 : 0;
  const sy1 = Number.isFinite(y1) ? y1 : 0;
  const sx2 = Number.isFinite(x2) ? x2 : 0;
  const sy2 = Number.isFinite(y2) ? y2 : 0;
  const scale = safeScale(scaleFactor);
  const dx = sx2 - sx1;
  const dy = sy2 - sy1;
  const physicalPx = Math.hypot(dx, dy);
  const logicalDip = physicalPx / scale;
  const angleDeg = dx === 0 && dy === 0 ? 0 : (Math.atan2(dy, dx) * 180) / Math.PI;
  return { dx, dy, physicalPx, logicalDip, scaleFactor: scale, angleDeg };
}

function splitOcrRow(line: string): string[] {
  const trimmed = line.trim();
  if (trimmed.includes('\t')) {
    return trimmed.split('\t').map((cell) => cell.trim());
  }
  if (trimmed.includes('|')) {
    const raw = trimmed.replace(/^\|/, '').replace(/\|$/, '');
    return raw.split('|').map((cell) => cell.trim());
  }
  return trimmed.split(/\s{2,}/).map((cell) => cell.trim());
}

function isSeparatorLine(line: string): boolean {
  const stripped = line.replace(/[\s|+\-=:]/g, '');
  return stripped.length === 0;
}

const DOUBTFUL_CELL_RE = /(\[\?\]|\?{2,}|\uFFFD|□)/;

/**
 * Extracts structured headers, rows, and doubtful cell coordinates from OCR text lines
 * for review and handoff into Data Studio (D06).
 */
export function extractTableFromOcrRows(lines: string[]): OcrTableExtraction {
  const nonEmpty = lines.map((line) => line.trimEnd()).filter((line) => line.trim().length > 0 && !isSeparatorLine(line));
  if (nonEmpty.length === 0) {
    return { headers: [], rows: [], doubtfulCells: [] };
  }

  const parsed = nonEmpty.map(splitOcrRow);
  const firstRow = parsed[0] ?? [];
  const colCount = Math.max(firstRow.length, ...parsed.map((r) => r.length));

  const headers = Array.from({ length: colCount }, (_, idx) => {
    const value = firstRow[idx]?.trim() ?? '';
    return value.length > 0 ? value : `Column ${idx + 1}`;
  });

  const rows: string[][] = [];
  const doubtfulCells: [number, number][] = [];

  for (let rowIdx = 1; rowIdx < parsed.length; rowIdx++) {
    const rawCells = parsed[rowIdx] ?? [];
    const normalized: string[] = [];
    const rowOutIndex = rows.length;

    for (let colIdx = 0; colIdx < colCount; colIdx++) {
      const value = rawCells[colIdx] ?? '';
      normalized.push(value);
      const missingCell = colIdx >= rawCells.length || value.length === 0;
      const ambiguousCell = DOUBTFUL_CELL_RE.test(value);
      if (missingCell || ambiguousCell) {
        doubtfulCells.push([rowOutIndex, colIdx]);
      }
    }
    rows.push(normalized);
  }

  return { headers, rows, doubtfulCells };
}

/** Converts a reviewed S03 OCR table directly into a Data Studio (D06) DataTable payload. */
export function ocrTableToDataTable(extracted: OcrTableExtraction, sourceName = 'Screen capture table'): DataTable {
  const doubtfulByRow = new Map<number, number[]>();
  for (const [r, c] of extracted.doubtfulCells) {
    const existing = doubtfulByRow.get(r) ?? [];
    if (!existing.includes(c)) existing.push(c);
    doubtfulByRow.set(r, existing);
  }

  const columns: DataColumnMeta[] = extracted.headers.map((name, index) => {
    let emptyCount = 0;
    let numericCount = 0;
    let nonEmptyCount = 0;
    let hasLeadingZeros = false;
    let hasLongDigits = false;

    for (const row of extracted.rows) {
      const cell = (row[index] ?? '').trim();
      if (cell.length === 0) {
        emptyCount++;
        continue;
      }
      nonEmptyCount++;
      if (/^-?\d+(\.\d+)?$/.test(cell)) numericCount++;
      if (/^0\d+$/.test(cell)) hasLeadingZeros = true;
      if (/^\d{15,}$/.test(cell)) hasLongDigits = true;
    }

    const inferred =
      nonEmptyCount === 0
        ? 'empty'
        : numericCount === nonEmptyCount
          ? extracted.rows.some((r) => (r[index] ?? '').includes('.'))
            ? 'decimal'
            : 'number'
          : 'text';

    return {
      index,
      name,
      inferred,
      emptyCount,
      hasLeadingZeros,
      hasLongDigits,
    };
  });

  const rows: DataRow[] = extracted.rows.map((cells, idx) => ({
    sourceRow: idx + 2,
    cells: [...cells],
    doubtful: doubtfulByRow.get(idx) ?? [],
  }));

  return {
    sourceName,
    sourceKind: 'ocr-table',
    sheetName: null,
    availableSheets: [],
    delimiter: null,
    encoding: 'UTF-8',
    dateConvention: 'ISO',
    headers: [...extracted.headers],
    columns,
    rows,
    warnings:
      extracted.doubtfulCells.length > 0
        ? [
            {
              code: 'ocr-doubtful-cells',
              detail: `${extracted.doubtfulCells.length} cell(s) flagged for review before export.`,
            },
          ]
        : [],
  };
}

/* ─────────────────────────── S04: Screen Recording ─────────────────────────── */

export type RecordingPhase = 'idle' | 'recording' | 'paused' | 'stopping' | 'recovering';
export type RecordingFormat = 'mp4' | 'webm' | 'gif';
export type RecordingErrorKind = 'permission-revoked' | 'disk-full' | 'device-lost' | 'encoder-failed';

export interface AudioSourceOption {
  id: string;
  label: string;
  kind: 'microphone' | 'system';
  supported: boolean;
  enabled: boolean;
}

export interface RecordingSegment {
  id: string;
  index: number;
  durationMs: number;
  sizeBytes: number;
  complete: boolean;
}

export interface RecordingError {
  kind: RecordingErrorKind;
  message: string;
  recoveryAction: string;
  recoverableSegments: number;
}

export interface RecordingState {
  phase: RecordingPhase;
  /** Screen recording must never start automatically or silently. */
  autoStartBlocked: true;
  startedAtMs: number | null;
  pausedAtMs: number | null;
  accumulatedPausedMs: number;
  elapsedMs: number;
  format: RecordingFormat;
  includeCursor: boolean;
  audioSources: AudioSourceOption[];
  segments: RecordingSegment[];
  error: RecordingError | null;
  indicatorVisible: boolean;
}

export function defaultAudioSources(): AudioSourceOption[] {
  return [
    { id: 'mic-default', label: 'Default microphone', kind: 'microphone', supported: true, enabled: false },
    { id: 'sys-default', label: 'System audio', kind: 'system', supported: true, enabled: false },
  ];
}

export function createRecordingState(audioSources: AudioSourceOption[] = defaultAudioSources()): RecordingState {
  return {
    phase: 'idle',
    autoStartBlocked: true,
    startedAtMs: null,
    pausedAtMs: null,
    accumulatedPausedMs: 0,
    elapsedMs: 0,
    format: 'mp4',
    includeCursor: true,
    audioSources: audioSources.map((s) => ({ ...s })),
    segments: [],
    error: null,
    indicatorVisible: false,
  };
}

export function startRecording(
  state: RecordingState,
  nowMs: number,
  explicitUserTrigger: boolean,
  permission: PermissionState = 'granted',
): RecordingState {
  if (!explicitUserTrigger) {
    return state;
  }
  if (state.phase !== 'idle') {
    return state;
  }
  if (permission !== 'granted') {
    return {
      ...state,
      phase: 'idle',
      indicatorVisible: false,
      error: {
        kind: 'permission-revoked',
        message: 'Screen recording permission was not granted. Recording did not start.',
        recoveryAction: 'Grant screen recording permission in system settings and press Start again.',
        recoverableSegments: state.segments.length,
      },
    };
  }

  return {
    ...state,
    phase: 'recording',
    startedAtMs: nowMs,
    pausedAtMs: null,
    accumulatedPausedMs: 0,
    elapsedMs: 0,
    segments: [],
    error: null,
    indicatorVisible: true,
  };
}

export function tickRecording(state: RecordingState, nowMs: number): RecordingState {
  if (state.phase !== 'recording' || state.startedAtMs === null) {
    return state;
  }
  const elapsedMs = Math.max(0, nowMs - state.startedAtMs - state.accumulatedPausedMs);
  return { ...state, elapsedMs };
}

export function pauseRecording(state: RecordingState, nowMs: number): RecordingState {
  if (state.phase !== 'recording' || state.startedAtMs === null) {
    return state;
  }
  const elapsedMs = Math.max(0, nowMs - state.startedAtMs - state.accumulatedPausedMs);
  return {
    ...state,
    phase: 'paused',
    pausedAtMs: nowMs,
    elapsedMs,
    indicatorVisible: true,
  };
}

export function resumeRecording(state: RecordingState, nowMs: number): RecordingState {
  if (state.phase !== 'paused' || state.pausedAtMs === null) {
    return state;
  }
  const pausedDelta = Math.max(0, nowMs - state.pausedAtMs);
  return {
    ...state,
    phase: 'recording',
    pausedAtMs: null,
    accumulatedPausedMs: state.accumulatedPausedMs + pausedDelta,
    indicatorVisible: true,
  };
}

export function recordSegment(state: RecordingState, segment: Omit<RecordingSegment, 'index'>): RecordingState {
  if (state.phase !== 'recording' && state.phase !== 'paused' && state.phase !== 'stopping') {
    return state;
  }
  const next: RecordingSegment = {
    ...segment,
    index: state.segments.length,
  };
  return {
    ...state,
    segments: [...state.segments, next],
  };
}

export function stopRecording(state: RecordingState, nowMs: number): RecordingState {
  if (state.phase !== 'recording' && state.phase !== 'paused') {
    return state;
  }
  const elapsedMs =
    state.phase === 'recording' && state.startedAtMs !== null
      ? Math.max(0, nowMs - state.startedAtMs - state.accumulatedPausedMs)
      : state.elapsedMs;

  return {
    ...state,
    phase: 'stopping',
    pausedAtMs: null,
    elapsedMs,
    indicatorVisible: false,
  };
}

export function finishStoppingRecording(state: RecordingState): RecordingState {
  if (state.phase !== 'stopping') return state;
  return {
    ...state,
    phase: 'idle',
    startedAtMs: null,
    pausedAtMs: null,
    accumulatedPausedMs: 0,
    indicatorVisible: false,
  };
}

export function handleRecordingInterruption(state: RecordingState, kind: RecordingErrorKind, nowMs: number): RecordingState {
  const elapsedMs =
    state.phase === 'recording' && state.startedAtMs !== null
      ? Math.max(0, nowMs - state.startedAtMs - state.accumulatedPausedMs)
      : state.elapsedMs;

  const recoverableSegments = state.segments.length;
  const copy: Record<RecordingErrorKind, { message: string; recoveryAction: string }> = {
    'permission-revoked': {
      message: 'Screen recording permission was revoked while recording. Capture stopped immediately.',
      recoveryAction:
        recoverableSegments > 0
          ? 'Recover saved segments below or re-grant screen recording permission in system settings.'
          : 'Re-grant screen recording permission in system settings before starting a new recording.',
    },
    'disk-full': {
      message: 'Recording stopped because the destination disk ran out of free space.',
      recoveryAction:
        recoverableSegments > 0
          ? 'Free disk space, then recover and export the saved segments below.'
          : 'Free disk space or choose another folder before recording again.',
    },
    'device-lost': {
      message: 'An audio or display input disconnected during recording.',
      recoveryAction: 'Check connected devices and recover any saved segments below.',
    },
    'encoder-failed': {
      message: 'The local media encoder stopped unexpectedly.',
      recoveryAction: 'Recover saved segments below or switch the output format.',
    },
  };

  return {
    ...state,
    phase: recoverableSegments > 0 ? 'recovering' : 'idle',
    pausedAtMs: null,
    elapsedMs,
    indicatorVisible: false,
    error: {
      kind,
      message: copy[kind].message,
      recoveryAction: copy[kind].recoveryAction,
      recoverableSegments,
    },
  };
}

export function recoverInterruptedSegments(state: RecordingState): {
  state: RecordingState;
  recovered: RecordingSegment[];
} {
  if (state.phase !== 'recovering' || state.segments.length === 0) {
    return { state, recovered: [] };
  }
  const recovered = state.segments.map((s) => ({ ...s }));
  return {
    recovered,
    state: {
      ...state,
      phase: 'idle',
      startedAtMs: null,
      pausedAtMs: null,
      accumulatedPausedMs: 0,
      segments: [],
      error: null,
      indicatorVisible: false,
    },
  };
}

export function discardInterruptedSegments(state: RecordingState): RecordingState {
  return {
    ...state,
    phase: 'idle',
    startedAtMs: null,
    pausedAtMs: null,
    accumulatedPausedMs: 0,
    elapsedMs: 0,
    segments: [],
    error: null,
    indicatorVisible: false,
  };
}

export function toggleAudioSource(state: RecordingState, id: string): RecordingState {
  return {
    ...state,
    audioSources: state.audioSources.map((src) => (src.id === id && src.supported ? { ...src, enabled: !src.enabled } : src)),
  };
}

export function formatRecordingTimer(ms: number): string {
  const totalSeconds = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  const pad = (n: number) => String(n).padStart(2, '0');
  return hours > 0 ? `${pad(hours)}:${pad(minutes)}:${pad(seconds)}` : `${pad(minutes)}:${pad(seconds)}`;
}
