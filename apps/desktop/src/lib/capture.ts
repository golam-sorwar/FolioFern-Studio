/** Screen pictures, screen recording, colours, distances and recognised text. Everything that needs no markup. */
import { reactive } from 'vue';
import type { Area } from '@/bindings/Area';
import type { OcrPage } from '@/bindings/OcrPage';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Point } from '@/bindings/Point';
import { asError, take, type NativeCaptureCapabilities } from './bridge';
import { mac } from './shortcuts';
import { explain } from './format';

/* ── What the web view offers ── */

export interface FrameOptions {
  area?: Area;
  width: number;
  height: number;
  fps: number;
  fit: 'fit' | 'fill';
  background?: string;
}

/** A shared screen whose first frame has arrived. */
export interface Screen {
  /** The frame it shows now, as a PNG. */
  png(): Promise<Uint8Array>;
  /** Width and height of that frame. */
  size(): [number, number];
  /** A picture that goes on showing only this part of the screen. */
  cut(area: Area): Part;
  /** Scales and frames the source (or an area of it) into exact output dimensions and frame rate. */
  frame?(options: FrameOptions): Part;
  close(): void;
}
/** A track that was made here, and what has to be shut down with it. */
export interface Part {
  track: MediaStreamTrack;
  close(): void;
}
export interface Host {
  devices: Partial<Pick<MediaDevices, 'getDisplayMedia' | 'getUserMedia'>> | undefined;
  Recorder: typeof MediaRecorder | undefined;
  /** WebView2, as opposed to the WebKit of macOS and Linux. They record different things. */
  chromium: boolean;
  /** Resolves once a frame of the shared screen has really arrived. */
  see(stream: MediaStream): Promise<Screen>;
  stream(tracks: MediaStreamTrack[]): MediaStream;
  /** One sound track out of several, because a recording holds only one. */
  mix(sources: MediaStream[]): Promise<Part>;
}

/** How long a shared screen may take to show its first frame, or a recorder to give its first data. */
export const PATIENCE = 15_000;

/** Waits for a frame, and draws it when asked. */
export function watchScreen(stream: MediaStream, video = document.createElement('video'), wait = PATIENCE): Promise<Screen> {
  video.muted = true;
  video.playsInline = true;
  video.srcObject = stream;
  const track = stream.getVideoTracks()[0];
  const close = () => {
    video.srcObject = null;
  };
  const screen: Screen = {
    close,
    size: () => [video.videoWidth, video.videoHeight],
    cut(area) {
      // Video encoders need even sides.
      const even = (v: number) => Math.max(2, Math.round(v) & ~1),
        x = Math.round(area.x),
        y = Math.round(area.y),
        canvas = document.createElement('canvas'),
        w = (canvas.width = even(area.w)),
        h = (canvas.height = even(area.h)),
        context = canvas.getContext('2d');
      if (!context) throw new Error('no canvas');
      const draw = () => {
        // A shared window can shrink. What it no longer covers is black, not left over from before.
        context.fillStyle = '#000';
        context.fillRect(0, 0, w, h);
        context.drawImage(video, x, y, w, h, 0, 0, w, h);
      };
      draw();
      const track = canvas.captureStream(30).getVideoTracks()[0]!;
      const ticks = new Worker(new URL('./ticks.worker.ts', import.meta.url), { type: 'module' });
      ticks.onmessage = draw;
      return {
        track,
        close() {
          ticks.terminate();
          track.stop();
        },
      };
    },
    frame(options) {
      const even = (v: number) => Math.max(2, Math.round(v) & ~1);
      const outW = even(options.width);
      const outH = even(options.height);
      const fps = Math.max(1, Math.min(60, Math.round(options.fps)));
      const bg = options.background ?? '#0f1412';
      const canvas = document.createElement('canvas');
      canvas.width = outW;
      canvas.height = outH;
      const context = canvas.getContext('2d');
      if (!context) throw new Error('no canvas');
      const draw = () => {
        const sx = options.area ? Math.round(options.area.x) : 0;
        const sy = options.area ? Math.round(options.area.y) : 0;
        const sw = Math.max(1, options.area ? Math.round(options.area.w) : video.videoWidth);
        const sh = Math.max(1, options.area ? Math.round(options.area.h) : video.videoHeight);
        context.fillStyle = bg;
        context.fillRect(0, 0, outW, outH);
        const scale = options.fit === 'fill' ? Math.max(outW / sw, outH / sh) : Math.min(outW / sw, outH / sh);
        const dw = Math.round(sw * scale);
        const dh = Math.round(sh * scale);
        const dx = Math.round((outW - dw) / 2);
        const dy = Math.round((outH - dh) / 2);
        context.drawImage(video, sx, sy, sw, sh, dx, dy, dw, dh);
      };
      draw();
      const track = canvas.captureStream(fps).getVideoTracks()[0]!;
      const interval = window.setInterval(draw, Math.max(16, Math.round(1000 / fps)));
      return {
        track,
        close() {
          clearInterval(interval);
          track.stop();
        },
      };
    },
    async png() {
      const canvas = document.createElement('canvas');
      canvas.width = video.videoWidth;
      canvas.height = video.videoHeight;
      const context = canvas.getContext('2d');
      if (!context || !canvas.width || !canvas.height) throw new Error('no frame');
      context.drawImage(video, 0, 0);
      const blob = await new Promise<Blob | null>((ok) => canvas.toBlob(ok, 'image/png'));
      if (!blob) throw new Error('no frame');
      return new Uint8Array(await blob.arrayBuffer());
    },
  };
  return new Promise((ok, no) => {
    const give = setTimeout(() => end(new DOMException('no frame arrived', 'TimeoutError')), wait);
    const gone = () => end(new DOMException('sharing stopped', 'AbortError'));
    const look = () => {
      if (video.readyState >= 2 && video.videoWidth) end();
    };
    let done = false;
    function end(failed?: unknown) {
      if (done) return;
      done = true;
      clearTimeout(give);
      video.removeEventListener('loadeddata', look);
      track?.removeEventListener('ended', gone);
      if (failed) {
        close();
        no(failed);
      } else ok(screen);
    }
    video.addEventListener('loadeddata', look);
    track?.addEventListener('ended', gone);
    void video.play().then(look, end);
  });
}

export const webview = (): Host => ({
  devices: navigator.mediaDevices,
  Recorder: typeof MediaRecorder === 'undefined' ? undefined : MediaRecorder,
  chromium: navigator.userAgent.includes('Chrome/'),
  see: watchScreen,
  stream: (tracks) => new MediaStream(tracks),
  async mix(sources) {
    const context = new AudioContext(),
      out = context.createMediaStreamDestination();
    sources.forEach((s) => context.createMediaStreamSource(s).connect(out));
    // A context that may not start never answers.
    await Promise.race([context.resume(), pause(3000)]);
    if (context.state !== 'running') {
      void context.close();
      throw new DOMException('sound cannot be mixed', 'NotSupportedError');
    }
    return { track: out.stream.getAudioTracks()[0]!, close: () => void context.close() };
  },
});

export interface Format {
  mime: string;
  made: 'webm' | 'mp4';
}
// MP4 first, because a WebM file from a web view does not say how long it is, and trimming to a size needs
// that. Chromium is asked for "avc3": the shared window can change size, which "avc1" cannot follow. WebKit
// says yes to "avc3" and then records nothing, so it is asked for plain MP4.
const webm: Format[] = [
  { mime: 'video/webm;codecs=vp9,opus', made: 'webm' },
  { mime: 'video/webm;codecs=vp8,opus', made: 'webm' },
  { mime: 'video/webm', made: 'webm' },
];
const chromiumFormats: Format[] = [
  { mime: 'video/mp4;codecs=avc3,mp4a.40.2', made: 'mp4' },
  { mime: 'video/mp4;codecs=avc3,opus', made: 'mp4' },
  ...webm,
];
const webkitFormats: Format[] = [{ mime: 'video/mp4', made: 'mp4' }, ...webm];
export const recordingFormat = (h: Host): Format | null =>
  (h.Recorder && (h.chromium ? chromiumFormats : webkitFormats).find((f) => h.Recorder!.isTypeSupported(f.mime))) || null;

/** Why something cannot be done here. Empty when it can. */
export function support(h: Host): { picture: string; record: string; microphone: string; sound: string; area: string } {
  const shares = !!h.devices?.getDisplayMedia;
  return {
    picture: shares
      ? ''
      : 'This system’s web view can’t capture the screen. Use the system’s own screenshot tool, then open the picture here.',
    record: !shares
      ? 'This system’s web view can’t capture the screen. Use the system’s own screen recorder.'
      : recordingFormat(h)
        ? ''
        : 'This system’s web view can’t record video. On Linux it needs the GStreamer plug-ins “bad” and “libav”.',
    microphone: h.devices?.getUserMedia ? '' : 'This system’s web view can’t use a microphone.',
    // WebKit asks the system for the picture only, whatever the page asks for.
    sound:
      shares && h.chromium ? '' : 'This system’s web view can’t record the computer’s sound. Only the microphone can be added.',
    area:
      shares && h.chromium
        ? ''
        : 'This system’s web view stops drawing while the window is hidden, so a recording of only an area would freeze. Choose a single window when the system asks.',
  };
}

/** Plain words for a refusal of the screen or the microphone. */
export function mediaProblem(e: unknown, what: 'screen' | 'microphone', onMac = mac): string {
  const name = typeof e === 'object' && e !== null && 'name' in e ? String(e.name) : '';
  if (onMac && (name === 'NotAllowedError' || name === 'SecurityError'))
    return what === 'screen'
      ? 'Nothing was shared. If you cancelled, try again. Otherwise check System Settings → Privacy & Security → Screen & System Audio Recording (Screen Recording on older Macs).'
      : 'The microphone was not allowed. Check System Settings → Privacy & Security → Microphone, or turn “Record the microphone” off.';
  if (name === 'NotAllowedError' || name === 'SecurityError')
    return what === 'screen'
      ? 'Nothing was shared. The request was cancelled or refused. If the system refused it, allow screen recording in its privacy settings.'
      : 'The microphone was not allowed. Allow it in the system’s privacy settings, or turn “Record the microphone” off.';
  if (name === 'NotFoundError' || name === 'OverconstrainedError')
    return what === 'screen' ? 'The system offered no screen to capture.' : 'No microphone was found.';
  if (name === 'NotReadableError')
    return `The system would not hand over the ${what}. Another program may be using it, or a permission is missing.`;
  if (name === 'TimeoutError') return 'No picture arrived from the shared screen.';
  if (name === 'AbortError' && what === 'microphone')
    return 'The microphone request stopped. Try again or turn the microphone off.';
  if (name === 'AbortError') return 'Sharing stopped before a picture arrived.';
  if (name === 'InvalidStateError') return 'The system did not take that as a request. Press the button again.';
  return what === 'screen' ? 'The screen could not be captured.' : 'The microphone could not be used.';
}

/* ── Handing bytes to the application ── */

export type TakeStatus = 'unsaved' | 'saved' | 'recoverable' | 'partial' | 'incomplete';

export interface TakeEntry {
  take: string;
  kind: 'screenshot' | 'recording';
  made: 'png' | Format['made'];
  status: TakeStatus;
  active?: boolean;
  createdAt: number;
  bytes: number;
  segments: number;
  durationMs: number;
  width: number;
  height: number;
  label: string;
  bookmarks?: number[];
  lostSegments?: number[];
  savedName?: string | null;
}

export interface CaptureStorageStatus {
  freeBytes: number | null;
  spareBytes: number;
  segmentLimit: number;
  takesCount: number;
  unsavedCount: number;
}

export interface Sink {
  start(
    made: 'png' | Format['made'],
    label?: string,
  ): Promise<{ take: string; most: number; free?: number | null; segmentLimit?: number }>;
  piece(take: string, at: number, bytes: Uint8Array, segment?: number): Promise<void>;
  /** The finished file, opened like any other. */
  keep(take: string): Promise<OpenedFile>;
  /** Saves where the person chooses. Nothing when the dialog is closed. */
  save(take: string, name?: string): Promise<OpenedFile | null>;
  /** Removes one take. `release` is required while that take is still being recorded. */
  drop(take: string, release?: boolean): Promise<void>;
  /** Optional extended broker operations for clipboard copy, metadata, listing and crash recovery. */
  copy?(take: string, file?: boolean): Promise<{ copied: boolean }>;
  list?(): Promise<TakeEntry[]>;
  recover?(take: string): Promise<{ take: string; file: OpenedFile | null; manifest?: TakeEntry | null }>;
  meta?(
    take: string,
    info: { durationMs?: number; width?: number; height?: number; label?: string; bookmarks?: number[] },
  ): Promise<void>;
  status?(): Promise<CaptureStorageStatus>;
  segment?(take: string): Promise<{ segment: number; segments: number; bytes: number }>;
}
export const application: Sink = {
  start: (made, label) => take({ step: 'start', made, ...(label ? { label } : {}) }),
  piece: (id, at, bytes, segment) => take({ step: 'piece', take: id, at, ...(segment !== undefined ? { segment } : {}) }, bytes),
  keep: (id) => take({ step: 'keep', take: id }),
  save: (id, name) => take({ step: 'save', take: id, ...(name ? { name } : {}) }),
  drop: (id, release) => take({ step: 'drop', take: id, ...(release ? { release: true } : {}) }),
  copy: (id, file = false) => take({ step: 'copy', take: id, file }),
  list: () => take({ step: 'list' }),
  recover: (id) => take({ step: 'recover', take: id }),
  meta: (id, info) => take({ step: 'meta', take: id, ...info }),
  status: () => take({ step: 'status' }),
  segment: (id) => take({ step: 'segment', take: id }),
};
const PIECE = 4 << 20;
async function handOver(sink: Sink, id: string, at: number, bytes: Uint8Array, segment?: number): Promise<void> {
  for (let from = 0; from < bytes.length; from += PIECE) {
    if (segment !== undefined && segment > 0) await sink.piece(id, at + from, bytes.subarray(from, from + PIECE), segment);
    else await sink.piece(id, at + from, bytes.subarray(from, from + PIECE));
  }
}
const stopTracks = (...streams: (MediaStream | null)[]) => streams.forEach((s) => s?.getTracks().forEach((t) => t.stop()));
/** Why the application could not take the bytes. */
function writeProblem(e: unknown): string {
  const x = explain(asError(e));
  return `${x.title}. ${x.next}`;
}

/* ── A picture of the screen ── */

export interface Shot {
  take: string;
  file: OpenedFile;
}
const pause = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
/**
 * Asks what to share, waits, and keeps one frame. Gives nothing when it was abandoned, and throws the
 * refusal otherwise. Must be called straight from a click, which the system requires before it asks.
 */
export async function takePicture(
  h: Host,
  sink: Sink,
  delay: number,
  waiting: (seconds: number) => void,
  abandoned: () => boolean,
): Promise<Shot | null> {
  const stream = await h.devices!.getDisplayMedia!({ video: true, audio: false });
  let screen: Screen | null = null;
  try {
    screen = await h.see(stream);
    for (let left = delay; left > 0 && !abandoned(); left--) {
      waiting(left);
      await pause(1000);
    }
    if (abandoned()) return null;
    if (stream.getTracks().some((t) => t.readyState === 'ended')) throw new DOMException('sharing stopped', 'AbortError');
    const bytes = await screen.png();
    const { take: id } = await sink.start('png');
    try {
      await handOver(sink, id, 0, bytes);
      return { take: id, file: await sink.keep(id) };
    } catch (e) {
      await sink.drop(id).catch(() => undefined);
      throw e;
    }
  } finally {
    screen?.close();
    stopTracks(stream);
    waiting(0);
  }
}

/* ── Recording ── */

export type Phase =
  'idle' | 'asking' | 'choosing' | 'countdown' | 'starting' | 'recording' | 'paused' | 'saving' | 'done' | 'recoverable';
/** Nothing is being recorded yet in these, so there is nothing to keep. */
const UNKEPT: Phase[] = ['asking', 'choosing', 'countdown', 'starting'];
export interface NegotiatedMedia {
  width: number;
  height: number;
  fps: number | null;
  mime: string;
}

export interface RecordingState {
  sessionId: string;
  /** Broker take id for the recording that is in progress or waiting to be published. */
  take: string;
  phase: Phase;
  elapsed: number;
  bytes: number;
  segments: number;
  countdown: number;
  micMuted: boolean;
  bookmarks: number[];
  /** What the preset asked for, before the source was measured. */
  requested: NegotiatedMedia | null;
  actual: NegotiatedMedia | null;
  /** Why it did not start, or why nothing was kept. */
  problem: string;
  /** Why it ended by itself. What was recorded before is kept. */
  note: string;
  result: Shot | null;
  made: Format['made'];
  /** What is shared or recorded now, to show on the page. */
  live: MediaStream | null;
  /** The size of the shared screen while an area of it is chosen. */
  size: [number, number] | null;
  /** Whether the computer's sound was wanted, and whether the choice really came with it. */
  computer: 'off' | 'on' | 'missing';
  microphone: boolean;
}
export function createRecorder(h: Host, sink: Sink, clock: () => number = () => performance.now()) {
  const state = reactive<RecordingState>({
    sessionId: '',
    take: '',
    phase: 'idle',
    elapsed: 0,
    bytes: 0,
    segments: 1,
    countdown: 0,
    micMuted: false,
    bookmarks: [],
    requested: null,
    actual: null,
    problem: '',
    note: '',
    result: null,
    made: 'webm',
    live: null,
    size: null,
    computer: 'off',
    microphone: false,
  }) as RecordingState;
  let round = 0,
    recorder: MediaRecorder | null = null,
    activeStream: MediaStream | null = null,
    activeFormat: Format | null = null,
    activeBitrate = 4_000_000,
    screen: MediaStream | null = null,
    voice: MediaStream | null = null,
    watched: Screen | null = null,
    cut: Part | null = null,
    mixed: Part | null = null,
    chosen: ((area: Area) => void) | null = null,
    id = '',
    most = 0,
    segmentIndex = 0,
    segmentBytes = 0,
    rolloverAt = 0,
    rolling = false,
    writes: Promise<void> = Promise.resolve(),
    broken = false,
    watchdog: ReturnType<typeof setTimeout> | undefined,
    before = 0,
    since: number | null = null,
    stopped: Promise<void> = Promise.resolve(),
    maxDurationMs = 0;

  const tick = () => {
    if (since !== null && state.phase !== 'starting') {
      state.elapsed = before + clock() - since;
      if (maxDurationMs > 0 && state.phase === 'recording' && state.elapsed >= maxDurationMs) {
        maxDurationMs = 0;
        void finish('Timed stop reached.');
      }
    }
  };
  const hold = () => {
    if (since !== null) before += clock() - since;
    since = null;
    state.elapsed = before;
  };
  function release() {
    clearTimeout(watchdog);
    cut?.close();
    mixed?.close();
    watched?.close();
    stopTracks(screen, voice);
    watched = screen = voice = cut = mixed = chosen = null;
    state.live = state.size = null;
  }
  const halt = () => {
    try {
      if (recorder && recorder.state !== 'inactive') recorder.stop();
    } catch {
      // A recorder that has failed cannot be stopped again, and there is nothing to lose by that.
    }
  };
  /** Forgets what ran or is shown. A finished file stays where it is. */
  function reset(): void {
    round++;
    halt();
    recorder = null;
    activeStream = null;
    activeFormat = null;
    release();
    id = '';
    segmentIndex = 0;
    segmentBytes = 0;
    rolloverAt = 0;
    rolling = false;
    writes = Promise.resolve();
    Object.assign(state, {
      sessionId: '',
      take: '',
      phase: 'idle',
      elapsed: 0,
      bytes: 0,
      segments: 1,
      countdown: 0,
      micMuted: false,
      bookmarks: [],
      requested: null,
      actual: null,
      problem: '',
      note: '',
      result: null,
    });
    Object.assign(state, { computer: 'off', microphone: false });
    before = 0;
    since = null;
    maxDurationMs = 0;
  }
  /** Gives up and removes what was recorded. A live take is released on purpose. */
  async function cancel(): Promise<void> {
    const drop = id || state.result?.take;
    const live =
      !!id &&
      (state.phase === 'recording' ||
        state.phase === 'paused' ||
        state.phase === 'saving' ||
        state.phase === 'starting' ||
        state.phase === 'countdown' ||
        state.phase === 'asking' ||
        state.phase === 'choosing');
    const pending = writes;
    reset();
    await pending.catch(() => undefined);
    if (drop) await sink.drop(drop, live).catch(() => undefined);
  }
  function fail(problem: string): void {
    // Nothing was stored, so the empty attempt can be removed.
    void cancel();
    state.problem = problem;
  }
  /** Stops the devices and keeps the bytes when publishing them failed. */
  function keepOnDisk(problem: string): void {
    halt();
    release();
    recorder = null;
    state.problem = problem;
    state.note = problem;
    state.phase = 'recoverable';
    state.take = id;
  }
  /** Ends the recording and keeps what there is. */
  async function finish(note = ''): Promise<void> {
    if (state.phase !== 'recording' && state.phase !== 'paused') return;
    const mine = round;
    hold();
    state.phase = 'saving';
    if (note) state.note = note;
    halt();
    const ended = await Promise.race([stopped.then(() => true), pause(PATIENCE).then(() => false)]);
    if (mine !== round) return;
    if (recorder) recorder.ondataavailable = null;
    if (!ended)
      state.note = [state.note, 'The recorder did not finish in time. The recording may be incomplete.']
        .filter(Boolean)
        .join(' ');
    release();
    await writes;
    if (mine !== round) return;
    recorder = null;
    try {
      if (!state.bytes) throw new Error('empty');
      const file = await sink.keep(id);
      if (mine !== round) return;
      state.result = { take: id, file };
      state.take = id;
      state.phase = 'done';
    } catch (e) {
      if (mine !== round) return;
      const why = [state.note, state.bytes ? writeProblem(e) : 'Nothing was recorded.'].filter(Boolean).join(' ');
      if (state.bytes && id) keepOnDisk(why);
      else fail(why);
    }
  }
  async function retry(): Promise<void> {
    if (state.phase !== 'recoverable' || !id) return;
    const mine = round;
    state.phase = 'saving';
    state.problem = '';
    try {
      const file = await sink.keep(id);
      if (mine !== round) return;
      state.result = { take: id, file };
      state.take = id;
      state.phase = 'done';
    } catch (e) {
      if (mine !== round) return;
      keepOnDisk(writeProblem(e));
    }
  }
  async function rollover(mine: number): Promise<void> {
    if (mine !== round || broken || rolling || !sink.segment || !activeStream || !activeFormat) return;
    if (state.phase !== 'recording') return;
    rolling = true;
    try {
      const prev = recorder;
      const done = stopped;
      if (prev && prev.state !== 'inactive') prev.stop();
      await Promise.race([done, pause(PATIENCE)]);
      if (mine !== round || broken || state.phase !== 'recording') return;
      if (prev) prev.ondataavailable = null;
      await writes;
      if (mine !== round || broken || state.phase !== 'recording') return;
      const next = await sink.segment(id);
      if (mine !== round || broken || state.phase !== 'recording') return;
      segmentIndex = next.segment;
      segmentBytes = 0;
      state.segments = next.segments;
      spawnRecorder(activeStream, activeFormat, activeBitrate, mine);
    } catch (e) {
      if (mine === round) void finish(`Could not start the next segment. ${writeProblem(e)}`);
    } finally {
      rolling = false;
    }
  }
  function write(data: Blob, mine: number, segIdx: number): void {
    writes = writes.then(async () => {
      if (mine !== round || broken) return;
      try {
        const bytes = new Uint8Array(await data.arrayBuffer());
        if (mine !== round) return;
        if (state.bytes + bytes.length > most) {
          broken = true;
          void finish(`The recording reached ${Math.round(most / 2 ** 30)} GB, the most one recording can hold.`);
          return;
        }
        await handOver(sink, id, segmentBytes, bytes, segIdx);
        if (mine !== round) return;
        segmentBytes += bytes.length;
        state.bytes += bytes.length;
        if (rolloverAt > 0 && segmentBytes >= rolloverAt && sink.segment && !rolling && state.phase === 'recording') {
          void rollover(mine);
        }
      } catch (e) {
        if (mine !== round) return;
        broken = true;
        const why = `The recording stopped because it could not be written. ${writeProblem(e)}`;
        if (state.phase === 'starting') fail(why);
        else if (state.phase === 'saving') state.note = why;
        else void finish(why);
      }
    });
  }
  function spawnRecorder(recorded: MediaStream, format: Format, videoBitsPerSecond: number, mine: number): void {
    const segIdx = segmentIndex;
    const r = new h.Recorder!(recorded, { mimeType: format.mime, videoBitsPerSecond });
    recorder = r;
    stopped = new Promise((ok) => {
      r.onstop = () => {
        ok();
        // A planned segment rollover stops the old recorder intentionally; never treat it as an unexpected end.
        if (rolling) return;
        // It stopped without being asked. A track that ended says why, and is heard first.
        setTimeout(() => {
          if (mine !== round || rolling || recorder !== r) return;
          if (state.phase === 'starting') fail('The recorder stopped before anything was recorded.');
          else void finish('The system stopped the recording.');
        });
      };
    });
    r.ondataavailable = (e) => {
      if (mine !== round || !e.data.size) return;
      // Only now is something really being recorded.
      if (state.phase === 'starting') {
        clearTimeout(watchdog);
        state.phase = 'recording';
        state.live = recorded;
        tick();
      }
      write(e.data, mine, segIdx);
    };
    r.onerror = () => {
      if (mine !== round) return;
      if (state.phase === 'starting') fail('The recorder could not start.');
      else void finish('The recorder stopped with an error.');
    };
    r.start(1000);
  }

  /** Must be called straight from a click, which the system requires before it asks what to share. */
  async function start(options: {
    microphone: boolean;
    computer?: boolean;
    area?: boolean;
    countdownSeconds?: number;
    videoBitsPerSecond?: number;
    maxDurationSeconds?: number;
    preset?: RecordingPreset;
    fit?: 'fit' | 'fill';
    segmentLimitBytes?: number;
    label?: string;
  }): Promise<void> {
    if (state.phase !== 'idle' && state.phase !== 'done') return;
    const format = recordingFormat(h);
    if (!format || !h.devices?.getDisplayMedia) return;
    const videoAsk: boolean | MediaTrackConstraints = options.preset ? { frameRate: { ideal: options.preset.fps } } : true;
    // Voice processing would spoil music and the sound of a video.
    const asked = h.devices.getDisplayMedia(
      options.computer
        ? ({
            video: videoAsk,
            audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false },
            systemAudio: 'include',
          } as DisplayMediaStreamOptions)
        : { video: videoAsk, audio: false },
    );
    reset();
    const mine = round;
    state.sessionId = `rec-${mine}-${Date.now()}`;
    maxDurationMs = (options.maxDurationSeconds ?? 0) > 0 ? (options.maxDurationSeconds ?? 0) * 1000 : 0;
    state.phase = 'asking';
    state.made = format.made;
    broken = false;
    let what: 'screen' | 'microphone' = 'screen';
    try {
      const shared = await asked;
      if (mine !== round) return stopTracks(shared);
      screen = shared;
      const picture = shared.getVideoTracks()[0]!,
        speakers = options.computer ? shared.getAudioTracks()[0] : undefined;
      state.computer = !options.computer ? 'off' : speakers ? 'on' : 'missing';
      const watchEnd = (t: MediaStreamTrack, why: string) =>
        t.addEventListener('ended', () => {
          if (mine !== round) return;
          // Sound that came with the screen ends with it.
          const said = picture.readyState === 'ended' ? 'Screen sharing ended.' : why;
          if (UNKEPT.includes(state.phase)) fail(`${said} Nothing was recorded.`);
          else void finish(said);
        });
      watchEnd(picture, 'Screen sharing ended.');
      if (speakers) watchEnd(speakers, 'The computer’s sound stopped.');
      if (options.microphone) {
        what = 'microphone';
        const mic = await h.devices.getUserMedia!({ audio: true });
        if (mine !== round) return stopTracks(mic);
        voice = mic;
        state.microphone = true;
        mic.getAudioTracks().forEach((t) => watchEnd(t, 'The microphone was disconnected or its permission taken back.'));
        what = 'screen';
      }
      state.phase = 'starting';
      const seen = await h.see(shared);
      if (mine !== round) return seen.close();
      watched = seen;
      let chosenArea: Area | undefined;
      if (options.area) {
        state.size = seen.size();
        state.live = shared;
        state.phase = 'choosing';
        // Never answered when the choice is given up, and nothing more happens then.
        chosenArea = await new Promise<Area>((ok) => (chosen = ok));
        if (mine !== round) return;
        chosen = null;
        state.phase = 'starting';
        state.live = state.size = null;
      }
      const [srcW, srcH] = seen.size();
      if (options.preset) {
        const plan = negotiateRecording(srcW || 2, srcH || 2, options.preset, options.fit ?? options.preset.fit, chosenArea);
        state.requested = {
          width: options.preset.width,
          height: options.preset.height,
          fps: options.preset.fps,
          mime: format.mime,
        };
        const fit = options.fit ?? options.preset.fit;
        if (plan.composite && seen.frame && h.chromium) {
          cut = seen.frame({ area: chosenArea, width: plan.width, height: plan.height, fps: plan.fps, fit });
          state.actual = { width: plan.width, height: plan.height, fps: plan.fps, mime: format.mime };
        } else if (plan.composite) {
          if (chosenArea) cut = seen.cut(chosenArea);
          state.note =
            'This system records the shared picture as it is. The preset’s size and frame rate could not be applied here.';
        } else if (chosenArea) {
          cut = seen.cut(chosenArea);
          state.actual = { width: plan.width, height: plan.height, fps: plan.fps, mime: format.mime };
        } else {
          state.actual = { width: plan.width, height: plan.height, fps: plan.fps, mime: format.mime };
        }
        if (plan.limited && !state.note) {
          state.note = `Requested ${options.preset.width} × ${options.preset.height}. The recording stays ${plan.width} × ${plan.height} so the picture is not enlarged.`;
        }
      } else if (chosenArea) {
        cut = seen.cut(chosenArea);
        state.actual = {
          width: Math.max(2, Math.round(chosenArea.w) & ~1),
          height: Math.max(2, Math.round(chosenArea.h) & ~1),
          fps: 30,
          mime: format.mime,
        };
      }
      if (!state.actual) {
        const settings = typeof picture.getSettings === 'function' ? picture.getSettings() : {};
        state.actual = {
          width: settings.width ?? srcW,
          height: settings.height ?? srcH,
          fps: typeof settings.frameRate === 'number' ? Math.round(settings.frameRate) : null,
          mime: format.mime,
        };
      }
      let sound = speakers ?? voice?.getAudioTracks()[0];
      if (speakers && voice) {
        let both: Part;
        try {
          both = await h.mix([shared, voice]);
        } catch {
          if (mine === round) fail('The computer’s sound and the microphone could not be mixed. Turn one of them off.');
          return;
        }
        if (mine !== round) return both.close();
        mixed = both;
        sound = both.track;
      }
      const waitSecs = Math.max(0, Math.min(10, Math.floor(options.countdownSeconds ?? 0)));
      if (waitSecs > 0) {
        state.phase = 'countdown';
        state.live = shared;
        for (let left = waitSecs; left > 0; left--) {
          if (mine !== round) return;
          state.countdown = left;
          await pause(1000);
        }
        if (mine !== round) return;
        state.countdown = 0;
        state.phase = 'starting';
      }
      const opened = await sink.start(format.made, options.label);
      if (mine !== round) return void sink.drop(opened.take).catch(() => undefined);
      id = opened.take;
      state.take = id;
      most = opened.most;
      rolloverAt = options.segmentLimitBytes ?? opened.segmentLimit ?? 0;
      segmentIndex = 0;
      segmentBytes = 0;
      state.segments = 1;

      const recorded = h.stream([cut?.track ?? picture, ...(sound ? [sound] : [])]);
      activeStream = recorded;
      activeFormat = format;
      activeBitrate = options.videoBitsPerSecond ?? options.preset?.videoBitsPerSecond ?? 4_000_000;
      since = clock();
      before = 0;
      spawnRecorder(recorded, format, activeBitrate, mine);
      watchdog = setTimeout(() => {
        if (mine === round && state.phase === 'starting') fail('The recorder gave nothing. Nothing was recorded.');
      }, PATIENCE);
    } catch (e) {
      if (mine !== round) return;
      // What the application refuses has a code; a refusal of the system only has a name.
      const ours = typeof e === 'object' && e !== null && 'info' in e;
      fail(ours ? writeProblem(e) : mediaProblem(e, what));
    }
  }

  return {
    state,
    start,
    tick,
    reset,
    cancel,
    retry,
    stop: () => (UNKEPT.includes(state.phase) ? cancel() : finish()),
    /** The area to record, in pixels of the shared screen. */
    choose(area: Area) {
      if (state.phase === 'choosing') chosen?.(area);
    },
    pause() {
      if (state.phase !== 'recording' || !recorder) return;
      recorder.pause();
      hold();
      state.phase = 'paused';
    },
    resume() {
      if (state.phase !== 'paused' || !recorder) return;
      recorder.resume();
      since = clock();
      state.phase = 'recording';
    },
    toggleMicMute() {
      if (!voice) return;
      state.micMuted = !state.micMuted;
      voice.getAudioTracks().forEach((t) => {
        t.enabled = !state.micMuted;
      });
    },
    addBookmark() {
      if (state.phase !== 'recording' && state.phase !== 'paused') return;
      tick();
      state.bookmarks.push(Math.round(state.elapsed));
    },
  };
}
export function duration(ms: number): string {
  const all = Math.max(0, Math.floor(ms / 1000)),
    two = (n: number) => String(n).padStart(2, '0'),
    hours = Math.floor(all / 3600),
    rest = `${two(Math.floor((all % 3600) / 60))}:${two(all % 60)}`;
  return hours ? `${two(hours)}:${rest}` : rest;
}

/* ── Colours and distances in picture pixels ── */

export interface Colour {
  hex: string;
  rgb: string;
  hsl: string;
}
/** The colour of one pixel of RGBA data. Nothing outside the picture. */
export function colourAt(data: Uint8ClampedArray, width: number, x: number, y: number): Colour | null {
  if (x < 0 || y < 0 || x >= width || y >= data.length / 4 / width) return null;
  const i = (Math.floor(y) * width + Math.floor(x)) * 4,
    [r, g, b, a] = [data[i]!, data[i + 1]!, data[i + 2]!, data[i + 3]!];
  const max = Math.max(r, g, b) / 255,
    min = Math.min(r, g, b) / 255,
    delta = max - min,
    light = (max + min) / 2,
    saturation = delta ? delta / (1 - Math.abs(2 * light - 1)) : 0;
  let hue = 0;
  if (delta) {
    if (max === r / 255) hue = ((g - b) / 255 / delta) % 6;
    else if (max === g / 255) hue = (b - r) / 255 / delta + 2;
    else hue = (r - g) / 255 / delta + 4;
  }
  const h = (Math.round(hue * 60) + 360) % 360,
    s = Math.round(saturation * 100),
    l = Math.round(light * 100),
    two = (v: number) => v.toString(16).toUpperCase().padStart(2, '0'),
    alpha = (a / 255).toFixed(2);
  return a === 255
    ? { hex: `#${two(r)}${two(g)}${two(b)}`, rgb: `rgb(${r}, ${g}, ${b})`, hsl: `hsl(${h}, ${s}%, ${l}%)` }
    : {
        hex: `#${two(r)}${two(g)}${two(b)}${two(a)}`,
        rgb: `rgba(${r}, ${g}, ${b}, ${alpha})`,
        hsl: `hsla(${h}, ${s}%, ${l}%, ${alpha})`,
      };
}
export function distance(a: Point, b: Point): { dx: number; dy: number; length: number } {
  const dx = Math.abs(b.x - a.x),
    dy = Math.abs(b.y - a.y);
  return { dx, dy, length: Math.round(Math.hypot(dx, dy) * 10) / 10 };
}

/* ── Recognised text ── */

/** The words of a page as lines, with a gap between blocks. Scripts written without spaces stay joined. */
export function textOf(page: OcrPage): string {
  let out = '',
    last: OcrPage['words'][number] | undefined;
  for (const w of page.words) {
    if (!w.text.trim()) continue;
    if (last) out += w.block !== last.block ? '\n\n' : w.line !== last.line ? '\n' : last.space ? ' ' : '';
    out += w.text;
    last = w;
  }
  return out;
}

/* ── Presets, framing, storage estimates and capability disclosure ── */

export type RecordingPresetId = 'everyday' | 'tutorial' | 'smooth' | 'vertical' | 'square';

export interface RecordingPreset {
  id: RecordingPresetId;
  name: string;
  summary: string;
  aspect: string;
  width: number;
  height: number;
  fps: number;
  videoBitsPerSecond: number;
  fit: 'fit' | 'fill';
}

export const RECORDING_PRESETS: readonly RecordingPreset[] = [
  {
    id: 'everyday',
    name: 'Everyday',
    summary: '1080p · 30 fps · balanced size',
    aspect: '16:9',
    width: 1920,
    height: 1080,
    fps: 30,
    videoBitsPerSecond: 4_000_000,
    fit: 'fit',
  },
  {
    id: 'tutorial',
    name: 'Tutorial',
    summary: '16:9 · 30 fps · crisp text',
    aspect: '16:9',
    width: 1920,
    height: 1080,
    fps: 30,
    videoBitsPerSecond: 6_000_000,
    fit: 'fit',
  },
  {
    id: 'smooth',
    name: 'Smooth demo',
    summary: '1080p · 60 fps · fluid motion',
    aspect: '16:9',
    width: 1920,
    height: 1080,
    fps: 60,
    videoBitsPerSecond: 8_000_000,
    fit: 'fit',
  },
  {
    id: 'vertical',
    name: 'Vertical',
    summary: '9:16 · 30 fps · mobile & reels',
    aspect: '9:16',
    width: 1080,
    height: 1920,
    fps: 30,
    videoBitsPerSecond: 5_000_000,
    fit: 'fit',
  },
  {
    id: 'square',
    name: 'Square',
    summary: '1:1 · 30 fps · social posts',
    aspect: '1:1',
    width: 1080,
    height: 1080,
    fps: 30,
    videoBitsPerSecond: 4_500_000,
    fit: 'fit',
  },
];

export const presetById = (id: RecordingPresetId): RecordingPreset =>
  RECORDING_PRESETS.find((p) => p.id === id) ?? RECORDING_PRESETS[0]!;

function evenDim(value: number): number {
  const n = Math.round(Number.isFinite(value) ? value : 2);
  const even = n - (Math.abs(n) % 2);
  return Math.max(2, even);
}

/**
 * Output size for a preset. A smaller source is not enlarged. A larger source is scaled down
 * into the preset box. `limited` means the picture stays smaller than the preset asked for.
 */
export function negotiateRecording(
  srcW: number,
  srcH: number,
  preset: RecordingPreset,
  fit: 'fit' | 'fill',
  area?: { w: number; h: number },
): { width: number; height: number; fps: number; composite: boolean; limited: boolean } {
  const sw = Math.max(1, area?.w ?? srcW);
  const sh = Math.max(1, area?.h ?? srcH);
  const sourceFits = sw <= preset.width && sh <= preset.height;
  const width = sourceFits ? evenDim(sw) : evenDim(preset.width);
  const height = sourceFits ? evenDim(sh) : evenDim(preset.height);
  const composite = !!area || width !== evenDim(sw) || height !== evenDim(sh) || preset.fps !== 30 || fit === 'fill';
  return {
    width,
    height,
    fps: preset.fps,
    composite,
    limited: sourceFits && (width !== preset.width || height !== preset.height),
  };
}

/** A finite, non-negative duration as a whole number of milliseconds. */
export function wholeMilliseconds(value: number): number {
  if (!Number.isFinite(value) || value < 0) return 0;
  return Math.round(value);
}

/** Estimated megabytes per minute for a given video bitrate and audio configuration. */
export function estimatedMbPerMinute(videoBitsPerSecond: number, audioTracks = 0): number {
  const totalBitsPerSec = videoBitsPerSecond + audioTracks * 128_000;
  return Math.max(1, Math.round(((totalBitsPerSec / 8) * 60) / (1024 * 1024)));
}

export interface CapabilityNote {
  id: string;
  label: string;
  status: 'available' | 'unsupported' | 'permission-required' | 'unavailable-for-source';
  reason: string;
  alternative?: string;
}

/** Builds a plain-language capability list so unavailable items live in one honest disclosure. */
export function describeCapabilities(h: Host, nativeCaps: NativeCaptureCapabilities | null = null): CapabilityNote[] {
  const s = support(h);
  const notes: CapabilityNote[] = [];
  if (nativeCaps?.nativeAreaScreenshot) {
    notes.push({
      id: 'native-shot',
      label: 'Live desktop screenshot (Area, Window, Display)',
      status: 'available',
      reason: 'Uses the system capture tool over other apps, with optional pointer and window shadow.',
    });
  } else if (s.picture) {
    notes.push({
      id: 'screen-shot',
      label: 'Screen picture',
      status: 'unsupported',
      reason: s.picture,
    });
  }
  if (s.record) {
    notes.push({
      id: 'screen-record',
      label: 'Screen recording',
      status: 'unsupported',
      reason: s.record,
    });
  }
  if (s.area) {
    notes.push({
      id: 'area-record',
      label: 'Record only an area',
      status: 'unsupported',
      reason: s.area,
      alternative: 'Share a single window in the system chooser, or crop afterward in Convert or trim.',
    });
  }
  if (s.sound) {
    notes.push({
      id: 'computer-sound',
      label: 'Computer audio',
      status: 'unsupported',
      reason: s.sound,
      alternative: 'Record narration with your microphone instead.',
    });
  }
  if (s.microphone) {
    notes.push({
      id: 'microphone',
      label: 'Microphone',
      status: 'unsupported',
      reason: s.microphone,
    });
  }
  if (!nativeCaps?.nativePointerOption) {
    notes.push({
      id: 'pointer',
      label: 'Hide pointer in capture',
      status: 'unsupported',
      reason: 'The system chooser decides whether the pointer appears in the capture.',
    });
  }
  notes.push({
    id: 'global-shortcut',
    label: 'Global shortcut from other apps',
    status: 'unsupported',
    reason: 'Use the Capture menu or set a 3–10 second delay to switch to another app before capture.',
  });
  return notes;
}

/* ── Single authoritative capture action dispatcher ── */

type CaptureActionHandler = (action: string) => void;
interface CaptureOwner {
  id: string;
  handle: CaptureActionHandler;
  session: () => string;
  live: () => boolean;
  visible: () => boolean;
}
const owners: CaptureOwner[] = [];
let pendingAction: string | null = null;
const SETUP_ACTIONS = new Set(['take-screenshot', 'capture-area', 'start-recording', 'show-main']);

/** Registers a mounted Capture view. Setup commands use the visible tab. Live commands use its session. */
export function registerCaptureOwner(
  id: string,
  handle: CaptureActionHandler,
  bind?: { session?: () => string; live?: () => boolean; visible?: () => boolean },
): () => void {
  const existing = owners.findIndex((o) => o.id === id);
  if (existing >= 0) owners.splice(existing, 1);
  const entry: CaptureOwner = {
    id,
    handle,
    session: bind?.session ?? (() => ''),
    live: bind?.live ?? (() => false),
    visible: bind?.visible ?? (() => true),
  };
  owners.push(entry);
  if (pendingAction && SETUP_ACTIONS.has(pendingAction)) {
    const queued = pendingAction;
    pendingAction = null;
    queueMicrotask(() => handle(queued));
  }
  return () => {
    const idx = owners.indexOf(entry);
    if (idx >= 0) owners.splice(idx, 1);
  };
}

/** Clears registered owners and queued actions (used in tests and teardown). */
export function clearCaptureOwners(): void {
  owners.splice(0);
  pendingAction = null;
}

/**
 * Routes a capture command. A session id must match that recording’s owner.
 * Pause, stop and the other live commands never fall through to an idle view.
 * Setup commands go to the visible tab, or wait until one is open.
 */
export function dispatchCaptureAction(action: string, sessionId?: string): boolean {
  let owner: CaptureOwner | undefined;
  if (sessionId) {
    owner = owners.find((item) => item.session() === sessionId);
    if (!owner) return false;
  } else if (SETUP_ACTIONS.has(action)) {
    owner = [...owners].reverse().find((item) => item.visible()) ?? owners.at(-1);
  } else {
    owner = [...owners].reverse().find((item) => item.live());
  }
  if (!owner) {
    if (SETUP_ACTIONS.has(action)) pendingAction = action;
    return false;
  }
  owner.handle(action);
  return true;
}
