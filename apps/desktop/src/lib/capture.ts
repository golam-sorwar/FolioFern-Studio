/** Screen pictures, screen recording, colours, distances and recognised text. Everything that needs no markup. */
import { reactive } from 'vue';
import type { Area } from '@/bindings/Area';
import type { OcrPage } from '@/bindings/OcrPage';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Point } from '@/bindings/Point';
import { asError, take } from './bridge';
import { mac } from './shortcuts';
import { explain } from './format';

/* ── What the web view offers ── */

/** A shared screen whose first frame has arrived. */
export interface Screen {
  /** The frame it shows now, as a PNG. */
  png(): Promise<Uint8Array>;
  /** Width and height of that frame. */
  size(): [number, number];
  /** A picture that goes on showing only this part of the screen. */
  cut(area: Area): Part;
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

export interface Sink {
  start(made: 'png' | Format['made']): Promise<{ take: string; most: number }>;
  piece(take: string, at: number, bytes: Uint8Array): Promise<void>;
  /** The finished file, opened like any other. */
  keep(take: string): Promise<OpenedFile>;
  /** Saves where the person chooses. Nothing when the dialog is closed. */
  save(take: string): Promise<OpenedFile | null>;
  drop(take: string): Promise<void>;
}
export const application: Sink = {
  start: (made) => take({ step: 'start', made }),
  piece: (id, at, bytes) => take({ step: 'piece', take: id, at }, bytes),
  keep: (id) => take({ step: 'keep', take: id }),
  save: (id) => take({ step: 'save', take: id }),
  drop: (id) => take({ step: 'drop', take: id }),
};
const PIECE = 4 << 20;
async function handOver(sink: Sink, id: string, at: number, bytes: Uint8Array): Promise<void> {
  for (let from = 0; from < bytes.length; from += PIECE) await sink.piece(id, at + from, bytes.subarray(from, from + PIECE));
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

export type Phase = 'idle' | 'asking' | 'choosing' | 'starting' | 'recording' | 'paused' | 'saving' | 'done';
/** Nothing is being recorded yet in these, so there is nothing to keep. */
const UNKEPT: Phase[] = ['asking', 'choosing', 'starting'];
export interface RecordingState {
  phase: Phase;
  elapsed: number;
  bytes: number;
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
    phase: 'idle',
    elapsed: 0,
    bytes: 0,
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
    screen: MediaStream | null = null,
    voice: MediaStream | null = null,
    watched: Screen | null = null,
    cut: Part | null = null,
    mixed: Part | null = null,
    chosen: ((area: Area) => void) | null = null,
    id = '',
    most = 0,
    writes: Promise<void> = Promise.resolve(),
    broken = false,
    watchdog: ReturnType<typeof setTimeout> | undefined,
    before = 0,
    since: number | null = null,
    stopped: Promise<void> = Promise.resolve();

  const tick = () => {
    if (since !== null && state.phase !== 'starting') state.elapsed = before + clock() - since;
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
    release();
    id = '';
    writes = Promise.resolve();
    Object.assign(state, { phase: 'idle', elapsed: 0, bytes: 0, problem: '', note: '', result: null });
    Object.assign(state, { computer: 'off', microphone: false });
    before = 0;
    since = null;
  }
  /** Gives up and removes what was recorded. */
  async function cancel(): Promise<void> {
    const drop = id || state.result?.take,
      pending = writes;
    reset();
    await pending.catch(() => undefined);
    if (drop) await sink.drop(drop).catch(() => undefined);
  }
  function fail(problem: string): void {
    void cancel();
    state.problem = problem;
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
      state.phase = 'done';
    } catch (e) {
      if (mine !== round) return;
      const why = state.note;
      fail([why, state.bytes ? writeProblem(e) : 'Nothing was recorded.'].filter(Boolean).join(' '));
    }
  }
  function write(data: Blob, mine: number): void {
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
        await handOver(sink, id, state.bytes, bytes);
        if (mine !== round) return;
        state.bytes += bytes.length;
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

  /** Must be called straight from a click, which the system requires before it asks what to share. */
  async function start(options: { microphone: boolean; computer?: boolean; area?: boolean }): Promise<void> {
    if (state.phase !== 'idle' && state.phase !== 'done') return;
    const format = recordingFormat(h);
    if (!format || !h.devices?.getDisplayMedia) return;
    // Voice processing would spoil music and the sound of a video.
    const asked = h.devices.getDisplayMedia(
      options.computer
        ? ({
            video: true,
            audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false },
            systemAudio: 'include',
          } as DisplayMediaStreamOptions)
        : { video: true, audio: false },
    );
    reset();
    const mine = round;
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
      if (options.area) {
        state.size = seen.size();
        state.live = shared;
        state.phase = 'choosing';
        // Never answered when the choice is given up, and nothing more happens then.
        const area = await new Promise<Area>((ok) => (chosen = ok));
        if (mine !== round) return;
        chosen = null;
        state.phase = 'starting';
        state.live = state.size = null;
        cut = seen.cut(area);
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
      const opened = await sink.start(format.made);
      if (mine !== round) return void sink.drop(opened.take).catch(() => undefined);
      id = opened.take;
      most = opened.most;

      const recorded = h.stream([cut?.track ?? picture, ...(sound ? [sound] : [])]);
      const r = new h.Recorder!(recorded, { mimeType: format.mime, videoBitsPerSecond: 4_000_000 });
      recorder = r;
      stopped = new Promise((ok) => {
        r.onstop = () => {
          ok();
          // It stopped without being asked. A track that ended says why, and is heard first.
          setTimeout(() => {
            if (mine !== round) return;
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
        write(e.data, mine);
      };
      r.onerror = () => {
        if (mine !== round) return;
        if (state.phase === 'starting') fail('The recorder could not start.');
        else void finish('The recorder stopped with an error.');
      };
      since = clock();
      before = 0;
      r.start(1000);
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
