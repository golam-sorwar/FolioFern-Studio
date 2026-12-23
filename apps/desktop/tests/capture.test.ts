import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';
import {
  addAnnotation,
  canRedoAnnotation,
  canUndoAnnotation,
  clampRectToDisplay,
  commitPermanentRemoval,
  createAnnotationHistory,
  createRecordingState,
  discardInterruptedSegments,
  extractTableFromOcrRows,
  finishStoppingRecording,
  formatRecordingTimer,
  handleRecordingInterruption,
  isAutomatedRecipeAllowed,
  isDestructiveTool,
  logicalToPhysicalRect,
  measureSpan,
  ocrTableToDataTable,
  pauseRecording,
  physicalToLogicalRect,
  recordSegment,
  recoverInterruptedSegments,
  redoAnnotation,
  resolveCapturePermission,
  resumeRecording,
  rgbaToHex,
  rgbaToHsl,
  rgbaToRgb,
  startRecording,
  stopRecording,
  tickRecording,
  toggleAudioSource,
  undoAnnotation,
  validateShortcut,
  type DisplayInfo,
} from '@/lib/capture';
import CaptureView from '@/views/CaptureView.vue';

describe('S01 screen capture helpers', () => {
  it('scales logical and physical rectangles accurately across mixed DPI displays', () => {
    const rect = { x: 100, y: 50, width: 320, height: 180 };
    const retina = logicalToPhysicalRect(rect, 2);
    expect(retina).toEqual({ x: 200, y: 100, width: 640, height: 360 });
    expect(physicalToLogicalRect(retina, 2)).toEqual(rect);

    const frac = logicalToPhysicalRect(rect, 1.5);
    expect(frac).toEqual({ x: 150, y: 75, width: 480, height: 270 });
    expect(physicalToLogicalRect(frac, 1.5)).toEqual(rect);

    const display: DisplayInfo = {
      id: 'd2',
      name: 'External',
      x: 1512,
      y: 0,
      width: 1920,
      height: 1080,
      scaleFactor: 1.5,
      primary: false,
    };
    expect(clampRectToDisplay({ x: 1400, y: -20, width: 500, height: 2000 }, display)).toEqual({
      x: 1512,
      y: 0,
      width: 388,
      height: 1080,
    });
  });

  it('never saves pixels when permission is denied, cancelled, or unsupported', () => {
    const sampleRect = { x: 0, y: 0, width: 800, height: 600 };
    for (const state of ['denied', 'cancelled', 'unsupported'] as const) {
      const outcome = resolveCapturePermission(state, 'temp-asset-99', sampleRect);
      expect(outcome.status).toBe(state);
      expect(outcome.savedPixels).toBe(false);
      expect(outcome.assetId).toBeNull();
      expect(outcome.rect).toBeNull();
    }

    const ok = resolveCapturePermission('granted', 'asset-1', sampleRect);
    expect(ok.savedPixels).toBe(true);
    expect(ok.assetId).toBe('asset-1');
    expect(ok.rect).toEqual(sampleRect);
  });

  it('validates configurable shortcuts and rejects unattended recipe execution', () => {
    expect(validateShortcut('shift + ctrl + s')).toEqual({
      valid: true,
      normalized: 'Ctrl+Shift+S',
      reason: null,
    });
    expect(validateShortcut('S').valid).toBe(false);
    expect(validateShortcut('Ctrl+Shift').valid).toBe(false);
    expect(isAutomatedRecipeAllowed('region')).toBe(false);
    expect(isAutomatedRecipeAllowed('display')).toBe(false);
    expect(isAutomatedRecipeAllowed('window')).toBe(false);
    expect(isAutomatedRecipeAllowed('scroll')).toBe(false);
  });
});

describe('S02 annotation and permanent removal separation', () => {
  it('separates reversible undo/redo from irreversible permanent removal', () => {
    expect(isDestructiveTool('permanent-remove')).toBe(true);
    expect(isDestructiveTool('blur')).toBe(false);
    expect(isDestructiveTool('pixelate')).toBe(false);

    let history = createAnnotationHistory();
    history = addAnnotation(history, {
      id: 'a1',
      tool: 'arrow',
      rect: { x: 10, y: 10, width: 80, height: 30 },
      colour: '#0D5C36',
      strokeWidth: 2,
    });
    history = addAnnotation(history, {
      id: 'a2',
      tool: 'step',
      rect: { x: 50, y: 40, width: 28, height: 28 },
      colour: '#0D5C36',
      strokeWidth: 2,
    });
    expect(history.present[1]?.stepNumber).toBe(1);

    history = commitPermanentRemoval(history, 'p1', { x: 100, y: 100, width: 120, height: 40 }, '#1D1D1F', 1000);
    expect(history.permanentRemovals).toHaveLength(1);
    expect(history.metadataStripped).toBe(true);
    expect(history.layersFlattened).toBe(true);

    // Undoing reversible annotations removes them but NEVER removes committed permanent removals.
    expect(canUndoAnnotation(history)).toBe(true);
    history = undoAnnotation(history);
    expect(history.present).toHaveLength(1);
    expect(history.permanentRemovals).toHaveLength(1);

    history = undoAnnotation(history);
    expect(history.present).toHaveLength(0);
    expect(history.permanentRemovals).toHaveLength(1);

    expect(canRedoAnnotation(history)).toBe(true);
    history = redoAnnotation(history);
    expect(history.present).toHaveLength(1);
    expect(history.permanentRemovals).toHaveLength(1);
  });
});

describe('S03 colour conversion, pixel ruler, and OCR table extraction', () => {
  it('converts RGBA to HEX, RGB, and HSL accurately', () => {
    expect(rgbaToHex(255, 0, 0)).toBe('#FF0000');
    expect(rgbaToRgb(255, 0, 0)).toBe('rgb(255, 0, 0)');
    expect(rgbaToHsl(255, 0, 0)).toBe('hsl(0, 100%, 50%)');

    expect(rgbaToHex(13, 92, 54)).toBe('#0D5C36');
    expect(rgbaToRgb(13, 92, 54)).toBe('rgb(13, 92, 54)');
    expect(rgbaToHsl(13, 92, 54)).toBe('hsl(151, 75%, 21%)');

    expect(rgbaToHex(255, 255, 255, 128)).toBe('#FFFFFF80');
    expect(rgbaToRgb(255, 255, 255, 128)).toBe('rgba(255, 255, 255, 0.50)');
    expect(rgbaToHsl(255, 255, 255, 128)).toBe('hsla(0, 0%, 100%, 0.50)');
  });

  it('computes physical pixel and logical DIP ruler measurements across scales', () => {
    const m1 = measureSpan(10, 20, 40, 60, 1);
    expect(m1.dx).toBe(30);
    expect(m1.dy).toBe(40);
    expect(m1.physicalPx).toBeCloseTo(50, 4);
    expect(m1.logicalDip).toBeCloseTo(50, 4);
    expect(m1.angleDeg).toBeCloseTo(53.13, 1);

    const m2 = measureSpan(10, 20, 40, 60, 2);
    expect(m2.physicalPx).toBeCloseTo(50, 4);
    expect(m2.logicalDip).toBeCloseTo(25, 4);

    const m15 = measureSpan(0, 0, 150, 0, 1.5);
    expect(m15.logicalDip).toBeCloseTo(100, 4);
    expect(m15.angleDeg).toBe(0);
  });

  it('extracts OCR rows into a Data Studio D06 DataTable with doubtful cell tracking', () => {
    const extracted = extractTableFromOcrRows([
      'Invoice | Amount | Currency',
      '--------+--------+---------',
      '000101  | 120.00 | EUR',
      '000102  | [?]    | USD',
      '000103  | 45.50',
    ]);

    expect(extracted.headers).toEqual(['Invoice', 'Amount', 'Currency']);
    expect(extracted.rows).toEqual([
      ['000101', '120.00', 'EUR'],
      ['000102', '[?]', 'USD'],
      ['000103', '45.50', ''],
    ]);
    expect(extracted.doubtfulCells).toEqual([
      [1, 1],
      [2, 2],
    ]);

    const table = ocrTableToDataTable(extracted, 'Captured invoice table');
    expect(table.sourceKind).toBe('ocr-table');
    expect(table.headers).toEqual(['Invoice', 'Amount', 'Currency']);
    expect(table.columns[0]?.hasLeadingZeros).toBe(true);
    expect(table.rows[1]?.doubtful).toEqual([1]);
    expect(table.rows[2]?.doubtful).toEqual([2]);
    expect(table.warnings[0]?.code).toBe('ocr-doubtful-cells');
  });
});

describe('S04 recording state machine', () => {
  it('never auto-starts and excludes paused intervals from elapsed time', () => {
    const initial = createRecordingState();
    expect(initial.phase).toBe('idle');
    expect(initial.autoStartBlocked).toBe(true);
    expect(initial.indicatorVisible).toBe(false);

    // Non-explicit trigger must never start recording.
    const blocked = startRecording(initial, 1000, false, 'granted');
    expect(blocked.phase).toBe('idle');
    expect(blocked.indicatorVisible).toBe(false);

    let state = startRecording(initial, 1000, true, 'granted');
    expect(state.phase).toBe('recording');
    expect(state.indicatorVisible).toBe(true);

    state = tickRecording(state, 6000);
    expect(state.elapsedMs).toBe(5000);
    expect(formatRecordingTimer(state.elapsedMs)).toBe('00:05');

    // Pause for 10 seconds; timer stays frozen and paused duration is excluded after resume.
    state = pauseRecording(state, 6000);
    expect(state.phase).toBe('paused');
    state = tickRecording(state, 16000);
    expect(state.elapsedMs).toBe(5000);

    state = resumeRecording(state, 16000);
    expect(state.phase).toBe('recording');
    state = tickRecording(state, 21000);
    expect(state.elapsedMs).toBe(10000);
    expect(formatRecordingTimer(state.elapsedMs)).toBe('00:10');

    state = stopRecording(state, 21000);
    expect(state.phase).toBe('stopping');
    expect(state.indicatorVisible).toBe(false);
    state = finishStoppingRecording(state);
    expect(state.phase).toBe('idle');
  });

  it('recovers interrupted segments on disk-full and stops cleanly on permission revocation', () => {
    let state = createRecordingState([
      { id: 'mic-1', label: 'Built-in Mic', kind: 'microphone', supported: true, enabled: false },
      { id: 'sys-1', label: 'System Audio', kind: 'system', supported: false, enabled: false },
    ]);
    state = toggleAudioSource(state, 'mic-1');
    state = toggleAudioSource(state, 'sys-1');
    expect(state.audioSources[0]?.enabled).toBe(true);
    expect(state.audioSources[1]?.enabled).toBe(false);

    state = startRecording(state, 1000, true, 'granted');
    state = recordSegment(state, { id: 'seg-0', durationMs: 4000, sizeBytes: 512_000, complete: true });
    state = recordSegment(state, { id: 'seg-1', durationMs: 4000, sizeBytes: 498_000, complete: true });

    const diskFull = handleRecordingInterruption(state, 'disk-full', 9000);
    expect(diskFull.phase).toBe('recovering');
    expect(diskFull.indicatorVisible).toBe(false);
    expect(diskFull.error?.kind).toBe('disk-full');
    expect(diskFull.error?.recoverableSegments).toBe(2);

    const { state: afterRecover, recovered } = recoverInterruptedSegments(diskFull);
    expect(recovered).toHaveLength(2);
    expect(afterRecover.phase).toBe('idle');
    expect(afterRecover.segments).toHaveLength(0);

    // Permission revocation with zero saved segments stops cleanly back to idle with clear error.
    let revoked = startRecording(createRecordingState(), 1000, true, 'granted');
    revoked = handleRecordingInterruption(revoked, 'permission-revoked', 3000);
    expect(revoked.phase).toBe('idle');
    expect(revoked.indicatorVisible).toBe(false);
    expect(revoked.error?.kind).toBe('permission-revoked');

    expect(discardInterruptedSegments(diskFull).phase).toBe('idle');
  });
});

describe('CaptureView.vue', () => {
  it('renders all 4 tabs, enforces permission denial with zero saved pixels, and separates permanent removal', async () => {
    const wrapper = mount(CaptureView, {
      props: { permissionState: 'denied' },
    });

    // S01: denied capture shows alert banner and emits savedPixels=false.
    await wrapper.get('[data-testid="start-capture-btn"]').trigger('click');
    expect(wrapper.get('[data-testid="capture-permission-banner"]').text()).toContain('No pixels were saved');
    const captureEvents = wrapper.emitted('capture');
    expect(captureEvents?.[0]?.[0]).toMatchObject({ outcome: { status: 'denied', savedPixels: false, assetId: null } });

    // S02: reversible annotation + distinct permanent removal tool.
    await wrapper.get('#capture-tab-annotate').trigger('click');
    await wrapper.get('[data-testid="add-annotation-btn"]').trigger('click');
    await wrapper.get('[data-tool="permanent-remove"]').trigger('click');
    await wrapper.get('[data-testid="apply-permanent-removal-btn"]').trigger('click');
    expect(wrapper.get('[data-testid="metadata-stripped-note"]').text()).toContain('strips EXIF');

    // Undo removes the reversible annotation but keeps the committed permanent removal.
    await wrapper.get('[data-testid="undo-annotation-btn"]').trigger('click');
    expect(wrapper.text()).toContain('Reversible items (0)');
    expect(wrapper.text()).toContain('Committed permanent removals (1)');

    // S03: pixel ruler toggle and Send to Data Studio handoff.
    await wrapper.get('#capture-tab-extract').trigger('click');
    await wrapper.get('[data-testid="ruler-toggle-btn"]').trigger('click');
    expect(wrapper.get('[data-testid="ruler-readout"]').text()).toContain('physical');
    await wrapper.get('[data-testid="send-to-data-studio-btn"]').trigger('click');
    const tableEvents = wrapper.emitted('send-to-data-studio');
    expect(tableEvents?.[0]?.[0]).toMatchObject({ sourceKind: 'ocr-table', headers: ['Item', 'Qty', 'Unit Price', 'Total'] });
  });

  it('never auto-starts recording, displays unmistakable indicator on start, and recovers interrupted segments', async () => {
    const wrapper = mount(CaptureView, {
      props: { initialTab: 'record', permissionState: 'granted' },
    });

    expect(wrapper.find('[data-testid="recording-indicator"]').exists()).toBe(false);

    await wrapper.get('[data-testid="record-start-btn"]').trigger('click');
    expect(wrapper.get('[data-testid="recording-indicator"]').text()).toContain('Recording');
    expect(wrapper.get('[data-testid="recording-timer"]').text()).toBe('00:00');

    await wrapper.get('[data-testid="record-pause-btn"]').trigger('click');
    expect(wrapper.get('[data-testid="recording-indicator"]').text()).toContain('Paused');

    await wrapper.get('[data-testid="record-resume-btn"]').trigger('click');
    expect(wrapper.get('[data-testid="recording-indicator"]').text()).toContain('Recording');

    await wrapper.get('[data-testid="record-stop-btn"]').trigger('click');
    expect(wrapper.find('[data-testid="recording-indicator"]').exists()).toBe(false);

    // Mount in interrupted recovering state to verify recovery banner.
    let interrupted = startRecording(createRecordingState(), 1000, true, 'granted');
    interrupted = recordSegment(interrupted, { id: 'seg-a', durationMs: 3000, sizeBytes: 256_000, complete: true });
    interrupted = handleRecordingInterruption(interrupted, 'disk-full', 4000);

    const recoveringWrapper = mount(CaptureView, {
      props: { initialTab: 'record', initialRecordingState: interrupted },
    });
    expect(recoveringWrapper.get('[data-testid="recording-recovery-banner"]').text()).toContain('free space');
    await recoveringWrapper.get('[data-testid="recover-segments-btn"]').trigger('click');
    expect(recoveringWrapper.emitted('recover-segments')?.[0]?.[0]).toHaveLength(1);
  });
});
