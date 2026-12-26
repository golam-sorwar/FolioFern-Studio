import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  clearCaptureOwners,
  colourAt,
  describeCapabilities,
  dispatchCaptureAction,
  estimatedMbPerMinute,
  mediaProblem,
  negotiateRecording,
  createRecorder,
  PATIENCE,
  wholeMilliseconds,
  distance,
  duration,
  presetById,
  RECORDING_PRESETS,
  recordingFormat,
  registerCaptureOwner,
  support,
  takePicture,
  textOf,
  watchScreen,
  webview,
  type Host,
  type Screen,
  type Sink,
  type TakeEntry,
} from '@/lib/capture';
import { createStitchStream, stitchFrames, stitchFramesSplit, type Frame } from '@/lib/stitch';
import { AppError } from '@/lib/bridge';
import { notices, settings, tabs, unsaved } from '@/lib/store';
import { findTools } from '@/lib/tools';
import CaptureView from '@/views/CaptureView.vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { OcrPage } from '@/bindings/OcrPage';

const bridge = vi.hoisted(() => ({
  call: vi.fn(),
  draw: vi.fn(),
}));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: bridge.call,
  draw: bridge.draw,
}));

/* ── Stand-ins for what a web view offers ── */

class Track extends EventTarget {
  readyState: 'live' | 'ended' = 'live';
  constructor(readonly kind: 'video' | 'audio') {
    super();
  }
  stop() {
    this.readyState = 'ended';
  }
  /** The system took it away. */
  end() {
    this.readyState = 'ended';
    this.dispatchEvent(new Event('ended'));
  }
}
class Stream {
  constructor(readonly tracks: Track[]) {}
  getTracks = () => this.tracks;
  getVideoTracks = () => this.tracks.filter((t) => t.kind === 'video');
  getAudioTracks = () => this.tracks.filter((t) => t.kind === 'audio');
  addTrack = (t: Track) => void this.tracks.push(t);
  get live() {
    return this.tracks.some((t) => t.readyState === 'live');
  }
}
class Recorder {
  static made: Recorder[] = [];
  static types = ['video/webm'];
  static isTypeSupported = (t: string) => Recorder.types.includes(t);
  state: 'inactive' | 'recording' | 'paused' = 'inactive';
  ondataavailable: ((e: { data: Blob }) => void) | null = null;
  onstop: (() => void) | null = null;
  onerror: (() => void) | null = null;
  timeslice = 0;
  constructor(
    readonly stream: Stream,
    readonly options: { mimeType: string },
  ) {
    Recorder.made.push(this);
  }
  start(timeslice: number) {
    this.state = 'recording';
    this.timeslice = timeslice;
  }
  pause() {
    this.state = 'paused';
  }
  resume() {
    this.state = 'recording';
  }
  stop() {
    this.state = 'inactive';
    queueMicrotask(() => this.onstop?.());
  }
  give(...bytes: number[]) {
    this.ondataavailable?.({ data: new Blob([new Uint8Array(bytes)]) });
  }
}
const PNG = new Uint8Array([137, 80, 78, 71]);
/** A screen of 400 by 200 pixels, shared with sound when `sound` is set. */
function world(sound = false) {
  const video = new Track('video'),
    speakers = new Track('audio'),
    shared = new Stream(sound ? [video, speakers] : [video]),
    mouth = new Track('audio'),
    voice = new Stream([mouth]),
    devices = {
      getDisplayMedia: vi.fn(async (_?: DisplayMediaStreamOptions) => shared as unknown as MediaStream),
      getUserMedia: vi.fn(async () => voice as unknown as MediaStream),
    },
    part = new Track('video'),
    cut = { track: part as unknown as MediaStreamTrack, close: vi.fn() },
    screen: Screen = { png: vi.fn(async () => PNG), size: () => [400, 200], cut: vi.fn(() => cut), close: vi.fn() },
    both = new Track('audio'),
    mixed = { track: both as unknown as MediaStreamTrack, close: vi.fn() },
    host: Host = {
      devices,
      Recorder: Recorder as unknown as typeof MediaRecorder,
      chromium: true,
      see: vi.fn(async () => screen),
      stream: (tracks) => new Stream(tracks as unknown as Track[]) as unknown as MediaStream,
      mix: vi.fn(async () => mixed),
    };
  return { shared, voice, video, speakers, mouth, part, cut, both, mixed, devices, screen, host };
}
const picture = (name: string, handle = name): OpenedFile => ({
  handle,
  name,
  bytes: 4,
  revision: 'r',
  info: { type: 'image', width: 4, height: 2 } as unknown as OpenedFile['info'],
  error: null,
});
function store(most = 1000) {
  const held = new Map<string, number[]>(),
    saved: string[] = [];
  let n = 0;
  const sink = {
    held,
    saved,
    start: vi.fn(async () => {
      const take = `take${++n}`;
      held.set(take, []);
      return { take, most };
    }),
    piece: vi.fn(async (take: string, at: number, bytes: Uint8Array) => {
      expect(at).toBe(held.get(take)!.length);
      held.get(take)!.push(...bytes);
    }),
    keep: vi.fn(async (take: string) => picture('Screen recording.webm', take)),
    save: vi.fn(async (take: string): Promise<OpenedFile | null> => {
      saved.push(take);
      return picture('saved.webm');
    }),
    drop: vi.fn(async (take: string) => void held.delete(take)),
    meta: vi.fn(
      async (
        _take: string,
        _info: { durationMs?: number; width?: number; height?: number; label?: string; bookmarks?: number[] },
      ) => {},
    ),
  };
  return sink satisfies Sink;
}
const settle = async () => {
  await flushPromises();
  await new Promise((r) => setTimeout(r, 0));
  await flushPromises();
};

beforeEach(() => {
  Recorder.made = [];
  Recorder.types = ['video/webm'];
  notices.splice(0);
});
afterEach(() => {
  vi.useRealTimers();
  tabs.splice(0);
  unsaved.clear();
});

describe('what the web view offers', () => {
  it('keeps each control unavailable with a reason when its part is missing', () => {
    const none = support({ ...world().host, devices: undefined, Recorder: undefined });
    expect(none.picture).toMatch(/can’t capture the screen/);
    expect(none.record).toMatch(/can’t capture the screen/);
    expect(none.microphone).not.toBe('');

    const { host } = world();
    expect(support(host)).toEqual({ picture: '', record: '', microphone: '', sound: '', area: '' });
    // WebKit never captures sound with the screen, and stops drawing behind other windows.
    const webkit = support({ ...host, chromium: false });
    expect(webkit.sound).toMatch(/can’t record the computer’s sound/);
    expect(webkit.area).toMatch(/window is hidden/);
    Recorder.types = [];
    expect(support(host).picture).toBe('');
    expect(support(host).record).toMatch(/GStreamer/);
  });
});

describe('recording', () => {
  it('asks each web view for an MP4 that it can really make, and for WebM only without one', () => {
    const { host } = world();
    Recorder.types = ['video/webm', 'video/mp4', 'video/mp4;codecs=avc1,opus', 'video/mp4;codecs=avc3,opus'];
    // Not "avc1": a shared window that changes size would break the file.
    expect(recordingFormat(host)).toEqual({ mime: 'video/mp4;codecs=avc3,opus', made: 'mp4' });
    // WebKit says yes to "avc3" and then records nothing.
    expect(recordingFormat({ ...host, chromium: false })?.mime).toBe('video/mp4');
    Recorder.types = ['video/webm'];
    expect(recordingFormat(host)?.made).toBe('webm');
    expect(recordingFormat({ ...host, chromium: false })?.made).toBe('webm');
  });

  async function running(options = { microphone: false }, sink = store()) {
    const w = world();
    let now = 0;
    const r = createRecorder(w.host, sink, () => now);
    void r.start(options);
    await settle();
    return { ...w, r, sink, made: () => Recorder.made[0]!, pass: (ms: number) => ((now += ms), r.tick()) };
  }

  it('starts at zero while a cancelled write is still pending', async () => {
    const t = await running();
    let release!: () => void;
    t.sink.piece.mockImplementationOnce(() => new Promise<void>((ok) => (release = ok)));
    t.made().give(1, 2, 3);
    await settle();
    const cancelled = t.r.cancel();
    const fresh = world();
    t.host.devices = fresh.devices;
    await t.r.start({ microphone: false });
    Recorder.made[1]!.give(4, 5);
    await settle();
    const before = t.r.state.bytes;
    release();
    await cancelled;
    await t.r.stop();
    expect(before).toBe(2);
    expect(t.r.state.bytes).toBe(2);
    expect(t.sink.held.get('take2')).toEqual([4, 5]);
    expect(t.sink.held.has('take1')).toBe(false);
    expect(t.r.state.phase).toBe('done');
  });
  it('ignores a delayed stop event after starting another capture', async () => {
    const t = await running();
    t.made().give(1);
    await settle();
    t.made().stop = () => {
      t.made().state = 'inactive';
    };
    const stopping = t.r.stop();
    await t.r.cancel();
    const fresh = world();
    t.host.devices = fresh.devices;
    await t.r.start({ microphone: false });
    t.made().onstop?.();
    await stopping;
    expect(fresh.shared.live).toBe(true);
    Recorder.made[1]!.give(2);
    t.pass(200);
    await t.r.stop();
    expect(t.r.state.elapsed).toBe(200);
    expect(t.sink.held.get('take2')).toEqual([2]);
  });
  it('warns and ignores data arriving after the recorder timed out', async () => {
    const t = await running();
    t.made().give(1);
    await settle();
    vi.useFakeTimers();
    t.made().stop = () => {
      t.made().state = 'inactive';
    };
    const stopping = t.r.stop();
    await vi.advanceTimersByTimeAsync(PATIENCE);
    await stopping;
    vi.useRealTimers();
    t.made().give(2);
    await settle();
    expect(t.sink.held.get('take1')).toEqual([1]);
    expect(t.r.state.bytes).toBe(1);
    expect(t.r.state.note).toMatch(/incomplete/);
  });
  it('says it is recording only once data has really arrived', async () => {
    const t = await running();
    expect(t.r.state.phase).toBe('starting');
    expect(t.made().timeslice).toBeGreaterThan(0);
    t.pass(5000);
    expect(t.r.state.elapsed).toBe(0);
    t.made().give();
    expect(t.r.state.phase).toBe('starting');
    t.made().give(1, 2, 3);
    expect(t.r.state.phase).toBe('recording');
  });

  it('writes the pieces in their order, leaves out paused time and keeps the file when stopped', async () => {
    const t = await running({ microphone: true });
    expect(t.made().stream.getAudioTracks()).toHaveLength(1);
    t.made().give(1, 2);
    t.pass(2000);
    t.r.pause();
    expect(t.made().state).toBe('paused');
    expect(t.r.state.phase).toBe('paused');
    t.pass(60_000);
    t.r.resume();
    expect(t.made().state).toBe('recording');
    t.pass(1000);
    t.made().give(3, 4, 5);
    await t.r.stop();
    expect(t.sink.held.get('take1')).toEqual([1, 2, 3, 4, 5]);
    expect(t.r.state).toMatchObject({ phase: 'done', elapsed: 3000, bytes: 5, note: '' });
    expect(t.r.state.result?.take).toBe('take1');
    expect(t.shared.live || t.voice.live).toBe(false);
  });

  it('records nothing and says why when the screen is refused', async () => {
    const w = world(),
      sink = store();
    w.devices.getDisplayMedia.mockRejectedValue(new DOMException('no', 'NotAllowedError'));
    const r = createRecorder(w.host, sink);
    await r.start({ microphone: false });
    expect(r.state.phase).toBe('idle');
    expect(r.state.problem).toMatch(/Nothing was shared/);
    expect(sink.start).not.toHaveBeenCalled();
  });

  it('lets go of the screen when the microphone is refused', async () => {
    const w = world(),
      sink = store();
    w.devices.getUserMedia.mockRejectedValue(new DOMException('no', 'NotAllowedError'));
    const r = createRecorder(w.host, sink);
    await r.start({ microphone: true });
    expect(r.state.problem).toMatch(/microphone was not allowed/);
    expect(w.shared.live).toBe(false);
    expect(Recorder.made).toHaveLength(0);
  });

  it('stops a screen that is shared after the request was cancelled', async () => {
    const w = world(),
      sink = store();
    let answer!: (s: MediaStream) => void;
    w.devices.getDisplayMedia.mockReturnValue(new Promise<MediaStream>((ok) => (answer = ok)));
    const r = createRecorder(w.host, sink);
    void r.start({ microphone: false });
    expect(r.state.phase).toBe('asking');
    await r.stop();
    answer(w.shared as unknown as MediaStream);
    await settle();
    expect(w.shared.live).toBe(false);
    expect(r.state.phase).toBe('idle');
    expect(Recorder.made).toHaveLength(0);
  });

  it('keeps what was recorded when sharing stops or a permission is taken back', async () => {
    const t = await running();
    t.made().give(7);
    t.shared.tracks[0]!.end();
    await settle();
    expect(t.r.state.phase).toBe('done');
    expect(t.r.state.note).toBe('Screen sharing ended.');
    expect(t.sink.held.get('take1')).toEqual([7]);
  });

  it('says so when the system stops the recorder', async () => {
    const t = await running();
    t.made().give(7);
    t.made().stop();
    await settle();
    expect(t.r.state.phase).toBe('done');
    expect(t.r.state.note).toBe('The system stopped the recording.');
  });

  it('stops and keeps what was written when a piece cannot be written', async () => {
    const t = await running();
    t.made().give(1);
    await settle();
    t.sink.piece.mockRejectedValueOnce(new AppError({ code: 'diskFull' } as never));
    t.made().give(2);
    await settle();
    expect(t.r.state.phase).toBe('done');
    expect(t.r.state.note).toMatch(/could not be written/);
    expect(t.r.state.bytes).toBe(1);
    expect(t.shared.live).toBe(false);
  });

  it('stops at the most one recording can hold', async () => {
    const t = await running({ microphone: false }, store(3));
    t.made().give(1, 2);
    t.made().give(3, 4);
    await settle();
    expect(t.r.state.phase).toBe('done');
    expect(t.r.state.note).toMatch(/the most one recording can hold/);
    expect(t.sink.held.get('take1')).toEqual([1, 2]);
  });

  it('gives up and says nothing was recorded when the recorder gives no data', async () => {
    vi.useFakeTimers();
    const w = world(),
      sink = store();
    const r = createRecorder(w.host, sink);
    void r.start({ microphone: false });
    await vi.advanceTimersByTimeAsync(20_000);
    expect(r.state.phase).toBe('idle');
    expect(r.state.problem).toMatch(/Nothing was recorded/);
    expect(r.state.result).toBeNull();
    expect(w.shared.live).toBe(false);
    expect(sink.held.size).toBe(0);
  });

  it('removes what was recorded when cancelled', async () => {
    const t = await running();
    t.made().give(1);
    await t.r.cancel();
    expect(t.sink.drop).toHaveBeenCalledWith('take1', true);
    expect(t.sink.keep).not.toHaveBeenCalled();
    expect(t.r.state.phase).toBe('idle');
    expect(t.shared.live).toBe(false);
  });
});

describe('computer sound', () => {
  async function started(w: ReturnType<typeof world>, options: { microphone: boolean; computer: boolean }) {
    const r = createRecorder(w.host, store());
    void r.start(options);
    await settle();
    return r;
  }
  const heard = () => Recorder.made[0]!.stream.getAudioTracks();

  it('is asked for only when it is wanted', async () => {
    const w = world();
    await started(w, { microphone: false, computer: false });
    expect(w.devices.getDisplayMedia.mock.calls[0]![0]).toMatchObject({ audio: false });
    const v = world(true);
    await started(v, { microphone: false, computer: true });
    expect(v.devices.getDisplayMedia.mock.calls[0]![0]).toMatchObject({
      systemAudio: 'include',
      audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false },
    });
  });

  it('is said to be recorded only when the choice really came with sound', async () => {
    const w = world(true),
      r = await started(w, { microphone: false, computer: true });
    expect(r.state.computer).toBe('on');
    expect(heard()).toEqual([w.speakers]);
    Recorder.made = [];
    const without = await started(world(), { microphone: false, computer: true });
    expect(without.state.computer).toBe('missing');
    expect(heard()).toEqual([]);
  });

  it('is mixed with the microphone into the one track a recording holds', async () => {
    const w = world(true),
      r = await started(w, { microphone: true, computer: true });
    expect(w.host.mix).toHaveBeenCalledWith([w.shared, w.voice]);
    expect(heard()).toEqual([w.both]);
    expect(r.state).toMatchObject({ computer: 'on', microphone: true });
    Recorder.made[0]!.give(1);
    await r.stop();
    expect([w.speakers, w.mouth, w.video].map((t) => t.readyState)).toEqual(['ended', 'ended', 'ended']);
    expect(w.mixed.close).toHaveBeenCalled();
  });

  it('records nothing when the two sounds cannot be mixed', async () => {
    const w = world(true);
    vi.mocked(w.host.mix).mockRejectedValue(new DOMException('no', 'NotSupportedError'));
    const r = await started(w, { microphone: true, computer: true });
    expect(r.state.problem).toMatch(/could not be mixed/);
    expect(Recorder.made).toHaveLength(0);
    expect(w.shared.live || w.voice.live).toBe(false);
  });

  it('ends the recording when it stops, and keeps what there is', async () => {
    const w = world(true),
      r = await started(w, { microphone: true, computer: true });
    Recorder.made[0]!.give(1);
    w.speakers.end();
    await settle();
    expect(r.state.phase).toBe('done');
    expect(r.state.note).toBe('The computer’s sound stopped.');
  });
});

describe('an area of the screen', () => {
  async function choosing(w = world()) {
    const sink = store(),
      r = createRecorder(w.host, sink);
    void r.start({ microphone: false, area: true });
    await settle();
    return { ...w, r, sink };
  }
  const area = { x: 10, y: 20, w: 100, h: 50 };

  it('is chosen over the shared screen before anything is recorded', async () => {
    const t = await choosing();
    expect(t.r.state).toMatchObject({ phase: 'choosing', size: [400, 200] });
    expect(t.r.state.live).toEqual(t.shared);
    expect(Recorder.made).toHaveLength(0);
    expect(t.sink.start).not.toHaveBeenCalled();

    t.r.choose(area);
    await settle();
    expect(t.screen.cut).toHaveBeenCalledWith(area);
    expect(Recorder.made[0]!.stream.getVideoTracks()).toEqual([t.part]);
    Recorder.made[0]!.give(1);
    // What is shown is what is recorded.
    expect(t.r.state.live?.getVideoTracks()).toEqual([t.part]);
    await t.r.stop();
    expect(t.r.state.phase).toBe('done');
    expect(t.cut.close).toHaveBeenCalled();
    expect(t.shared.live).toBe(false);
  });

  it('records nothing when the choice is cancelled or sharing ends during it', async () => {
    const t = await choosing();
    await t.r.stop();
    await settle();
    expect(t.r.state.phase).toBe('idle');
    expect(t.shared.live).toBe(false);
    const u = await choosing();
    u.video.end();
    await settle();
    expect(u.r.state).toMatchObject({ phase: 'idle', live: null });
    expect(u.r.state.problem).toMatch(/Nothing was recorded/);
    // Cancel pressed in the same moment as the choice.
    const v = await choosing();
    v.r.choose(area);
    void v.r.cancel();
    await settle();
    expect(v.r.state.phase).toBe('idle');
    expect(v.screen.cut).not.toHaveBeenCalled();
    expect(Recorder.made).toHaveLength(0);
  });

  it('is drawn on a worker’s ticks, with even sides, and black where the window has shrunk', async () => {
    vi.useFakeTimers();
    const video = document.createElement('video');
    video.play = vi.fn(async () => undefined);
    Object.defineProperties(video, {
      srcObject: { value: null, writable: true },
      readyState: { value: 2 },
      videoWidth: { value: 400, writable: true },
      videoHeight: { value: 200, writable: true },
    });
    const drawn: unknown[][] = [],
      context = { fillStyle: '', fillRect: vi.fn(), drawImage: vi.fn((...a: unknown[]) => drawn.push(a.slice(1))) },
      track = new Track('video');
    let made: HTMLCanvasElement | undefined;
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(function (this: HTMLCanvasElement) {
      made = this;
      return context as never;
    });
    HTMLCanvasElement.prototype.captureStream = () => new Stream([track]) as unknown as MediaStream;
    const ticks: { onmessage: (() => void) | null; terminate: () => void }[] = [];
    vi.stubGlobal(
      'Worker',
      class {
        onmessage: (() => void) | null = null;
        terminate = vi.fn();
        constructor() {
          ticks.push(this);
        }
      },
    );
    const screen = await watchScreen(new Stream([new Track('video')]) as unknown as MediaStream, video);
    const part = screen.cut({ x: 11, y: 20, w: 101, h: 51 });
    expect([made!.width, made!.height]).toEqual([100, 50]);
    const before = drawn.length;
    await vi.advanceTimersByTimeAsync(1000);
    expect(drawn.length).toBe(before);
    ticks[0]!.onmessage!();
    expect(drawn.at(-1)).toEqual([11, 20, 100, 50, 0, 0, 100, 50]);
    Object.assign(video, { videoWidth: 50 });
    context.fillRect.mockClear();
    ticks[0]!.onmessage!();
    expect(context.fillRect).toHaveBeenCalledWith(0, 0, 100, 50);
    part.close();
    expect(ticks[0]!.terminate).toHaveBeenCalled();
    expect(track.readyState).toBe('ended');
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });
});

describe('mixing sounds', () => {
  it('joins every source into one track, and fails when the web view will not run it', async () => {
    const joined: unknown[] = [],
      track = new Track('audio');
    let allowed = true;
    const close = vi.fn(async () => undefined);
    vi.stubGlobal(
      'AudioContext',
      class {
        state = 'suspended';
        close = close;
        resume = async () => void (this.state = allowed ? 'running' : 'suspended');
        createMediaStreamDestination = () => ({ stream: new Stream([track]) });
        createMediaStreamSource = (s: unknown) => ({ connect: () => joined.push(s) });
      },
    );
    const one = {} as MediaStream,
      two = {} as MediaStream;
    const mixed = await webview().mix([one, two]);
    expect(joined).toEqual([one, two]);
    expect(mixed.track).toBe(track);
    mixed.close();
    expect(close).toHaveBeenCalledTimes(1);
    allowed = false;
    await expect(webview().mix([one, two])).rejects.toMatchObject({ name: 'NotSupportedError' });
    expect(close).toHaveBeenCalledTimes(2);
    vi.unstubAllGlobals();
  });
});

describe('a picture of the screen', () => {
  it('keeps one frame and stops sharing', async () => {
    const w = world(),
      sink = store();
    const shot = await takePicture(w.host, sink, 0, vi.fn(), () => false);
    expect(shot?.take).toBe('take1');
    expect(sink.held.get('take1')).toEqual([...PNG]);
    expect(w.shared.live).toBe(false);
  });

  it('keeps nothing when it is cancelled during the wait', async () => {
    vi.useFakeTimers();
    const w = world(),
      sink = store();
    let off = false;
    const waiting = vi.fn();
    const shot = takePicture(w.host, sink, 3, waiting, () => off);
    await vi.advanceTimersByTimeAsync(1000);
    off = true;
    await vi.advanceTimersByTimeAsync(5000);
    expect(await shot).toBeNull();
    expect(waiting).toHaveBeenCalledWith(3);
    expect(w.screen.png).not.toHaveBeenCalled();
    expect(sink.start).not.toHaveBeenCalled();
    expect(w.shared.live).toBe(false);
  });

  it('is not taken before a frame arrives, and not at all if none does', async () => {
    vi.useFakeTimers();
    const video = document.createElement('video');
    video.play = vi.fn(async () => undefined);
    Object.defineProperties(video, {
      srcObject: { value: null, writable: true },
      readyState: { value: 0, writable: true },
      videoWidth: { value: 0, writable: true },
    });
    const stream = new Stream([new Track('video')]) as unknown as MediaStream;
    const none = expect(watchScreen(stream, video, 500)).rejects.toMatchObject({ name: 'TimeoutError' });
    await vi.advanceTimersByTimeAsync(600);
    await none;

    const seen = vi.fn();
    void watchScreen(stream, video, 500).then(seen);
    await vi.advanceTimersByTimeAsync(100);
    expect(seen).not.toHaveBeenCalled();
    Object.assign(video, { readyState: 2, videoWidth: 640 });
    video.dispatchEvent(new Event('loadeddata'));
    await vi.advanceTimersByTimeAsync(0);
    expect(seen).toHaveBeenCalled();
  });
});

describe('colours, distances and text', () => {
  it('reads the colour of the pixel itself', () => {
    const data = new Uint8ClampedArray([255, 0, 0, 255, 13, 92, 54, 255, 0, 0, 0, 0, 255, 255, 255, 128]);
    expect(colourAt(data, 2, 1, 0)).toEqual({ hex: '#0D5C36', rgb: 'rgb(13, 92, 54)', hsl: 'hsl(151, 75%, 21%)' });
    expect(colourAt(data, 2, 0, 1)?.hex).toBe('#00000000');
    expect(colourAt(data, 2, 2, 0)).toBeNull();
    expect(colourAt(data, 2, 0, 2)).toBeNull();
  });

  it('measures in picture pixels and writes times', () => {
    expect(distance({ x: 1, y: 1 }, { x: 4, y: 5 })).toEqual({ dx: 3, dy: 4, length: 5 });
    expect(duration(59_900)).toBe('00:59');
    expect(duration(3_661_000)).toBe('01:01:01');
  });

  it('puts the recognised words back into lines', () => {
    const word = (text: string, block: number, line: number, space = true) => ({ text, block, line, space });
    const page = {
      words: [word('Two', 0, 0), word('words', 0, 0), word('next', 0, 1, false), word('行', 0, 1), word('apart', 1, 2)],
    };
    expect(textOf(page as unknown as OcrPage)).toBe('Two words\nnext行\n\napart');
  });
});

describe('the page', () => {
  const stubs = { LanguageField: true };
  // Four pixels across and two down.
  const pixels = new Uint8ClampedArray(4 * 2 * 4).fill(255);
  pixels.set([13, 92, 54, 255], (1 * 4 + 2) * 4);
  beforeEach(() => {
    // The stand-in stream is not a real one, which the test browser would refuse.
    Object.defineProperty(HTMLMediaElement.prototype, 'srcObject', { configurable: true, writable: true, value: null });
    settings.ocrLanguages = ['eng'];
    bridge.call.mockReset().mockImplementation(async (name: string) => {
      if (name === 'pickFiles') return [picture('photo.png')];
      if (name === 'open') return { session: 's1', info: { type: 'image' }, warnings: [] };
      if (name === 'recognise') return { words: [{ text: 'Total', block: 0, line: 0, space: true, confidence: 0.99 }] };
      return [];
    });
    bridge.draw.mockReset().mockResolvedValue({ width: 4, height: 2, full: [4, 2], warnings: [], data: pixels });
  });
  const page = (host: Host, sink: Sink = store(), files?: OpenedFile[]) =>
    mount(CaptureView, { props: { id: 'c', host, sink, files }, global: { stubs } });
  const at = (w: ReturnType<typeof page>, id: string) => w.find(`[data-testid="${id}"]`);
  const go = async (w: ReturnType<typeof page>, label: 'Screenshot' | 'Record video' | 'Inspect & annotate') => {
    await w
      .findAll('[role="radiogroup"][aria-label="Capture mode"] button')
      .find((b) => b.text() === label)!
      .trigger('click');
    await settle();
  };
  async function opened(w: ReturnType<typeof page>) {
    await go(w, 'Inspect & annotate');
    await at(w, 'open-picture').trigger('click');
    await settle();
    at(w, 'picture-frame').element.querySelector('canvas')!.getBoundingClientRect = () =>
      ({ left: 10, top: 20, width: 40, height: 20 }) as DOMRect;
  }

  it('shows no result before there is one, and no control it cannot honour', async () => {
    const w = page({ ...world().host, devices: undefined, Recorder: undefined });
    await settle();
    expect(at(w, 'capture-unavailable').text()).toMatch(/can’t capture the screen/);
    expect(at(w, 'take-picture').attributes('disabled')).toBeDefined();
    await go(w, 'Record video');
    expect(at(w, 'record-start').attributes('disabled')).toBeDefined();
    expect(at(w, 'recording-state').text()).toBe('Nothing is being recorded.');
    expect(at(w, 'recording-timer').exists()).toBe(false);
    expect(at(w, 'picture-frame').exists()).toBe(false);
    expect(w.find('video').exists()).toBe(false);
    expect(unsaved.get('c')!()).toBe(false);
  });

  const button = (w: ReturnType<typeof page>, name: string) => w.findAll('button').find((b) => b.text() === name)!;
  const toggle = (w: ReturnType<typeof page>, name: string) =>
    w
      .findAll('.toggle')
      .find((t) => t.find('.label').text() === name)!
      .find('button');

  it('keeps what it cannot do in view, unavailable and with the reason', async () => {
    const w = page({ ...world().host, chromium: false });
    await go(w, 'Record video');
    const disclosure = at(w, 'record-capabilities');
    expect(disclosure.exists()).toBe(true);
    const text = disclosure.text();
    expect(text).toContain('can’t record the computer’s sound');
    expect(text).toContain('window is hidden');
    expect(text).toContain('Global shortcut from other apps');
    const full = page(world().host);
    await go(full, 'Record video');
    expect(toggle(full, 'Record computer sound').attributes('disabled')).toBeUndefined();
  });

  it('shows after the choice whether computer sound is being recorded', async () => {
    for (const [sound, says] of [
      [true, 'Computer sound: being recorded'],
      [false, 'Computer sound: not being recorded'],
    ] as const) {
      Recorder.made = [];
      const w = page(world(sound).host);
      await go(w, 'Record video');
      expect(w.text()).not.toContain('Computer sound:');
      await toggle(w, 'Record computer sound').trigger('click');
      await at(w, 'record-start').trigger('click');
      await settle();
      Recorder.made[0]!.give(1);
      await settle();
      expect(at(w, 'recording-sound').text()).toContain(says);
      expect(at(w, 'recording-sound').text()).toContain('Microphone: off');
      w.unmount();
    }
  });

  it('records the area that was drawn over the shared screen', async () => {
    const t = world(),
      w = page(t.host);
    await go(w, 'Record video');
    await toggle(w, 'Record only an area').trigger('click');
    await at(w, 'record-start').trigger('click');
    await settle();
    expect(at(w, 'recording-state').text()).toContain('Choose the area to record.');
    expect(button(w, 'Record this area').attributes('disabled')).toBeDefined();
    await button(w, 'Use the middle').trigger('click');
    await button(w, 'Record this area').trigger('click');
    await settle();
    expect(t.screen.cut).toHaveBeenCalledWith({ x: 100, y: 50, w: 200, h: 100 });
  });

  async function drawn(w: ReturnType<typeof page>) {
    await opened(w);
    await w.find('[role="radiogroup"][aria-label="What a click on the picture does"] button:nth-child(3)').trigger('click');
    const region = w.find('.region').element as HTMLElement;
    region.getBoundingClientRect = () => ({ left: 10, top: 20, width: 40, height: 20 }) as DOMRect;
    // Ten screen pixels for each pixel of the picture.
    const to = (type: string, x: number, y: number) =>
      region.dispatchEvent(new MouseEvent(type, { clientX: x, clientY: y, button: 0, bubbles: true }));
    to('pointerdown', 20, 20);
    to('pointermove', 40, 40);
    to('pointerup', 40, 40);
    await settle();
  }

  it('saves only the area that was drawn, through the picture engine', async () => {
    bridge.call.mockImplementation(async (name: string) => {
      if (name === 'pickFiles') return [picture('photo.png')];
      if (name === 'open') return { session: 's1', info: { type: 'image' }, warnings: [] };
      if (name === 'pickSave') return { grant: 'g', name: 'photo-area.png' };
      if (name === 'start') return 'job';
      if (name === 'snapshot') return { job: 'job', state: 'completed', items: [{ outputs: [{ handle: 'out' }] }] };
      if (name === 'saveDrafts') return [{ handle: 'out', file: picture('photo-area.png'), error: null }];
      return [];
    });
    const w = page(world().host);
    await drawn(w);
    expect(at(w, 'area').text()).toContain('2 × 2 pixels at 1, 0');
    expect(w.text()).toContain('Tables as Excel (OCR)');
    await button(w, 'Save area…').trigger('click');
    await settle();
    expect(bridge.call).toHaveBeenCalledWith('pickSave', { name: 'photo-area.png' });
    const start = bridge.call.mock.calls.find((c) => c[0] === 'start')![1];
    expect(start.request.steps).toEqual([
      { op: 'orient', mode: 'auto' },
      { op: 'crop', x: 1, y: 0, width: 2, height: 2 },
      { op: 'metadata', policy: 'remove-personal' },
      { op: 'encode', format: 'png' },
    ]);
    expect(notices.at(-1)?.title).toBe('Saved');
  });

  it('opens only the drawn area for marking', async () => {
    bridge.call.mockImplementation(async (name: string) => {
      if (name === 'pickFiles') return [picture('photo.png')];
      if (name === 'open') return { session: 's1', info: { type: 'image' }, warnings: [] };
      if (name === 'start') return 'job';
      if (name === 'snapshot') return { job: 'job', state: 'completed', items: [{ outputs: [{ handle: 'out' }] }] };
      if (name === 'useOutput') return picture('photo-area.png', 'area');
      return [];
    });
    const w = page(world().host);
    await drawn(w);
    await button(w, 'Annotate area').trigger('click');
    await settle();
    expect(bridge.call).toHaveBeenCalledWith('useOutput', { handle: 'out', keep: true });
    expect(tabs.at(-1)).toMatchObject({ kind: 'document', mode: 'mark', file: { handle: 'area' } });
  });

  it('offers a GIF of a recording through the video converter', async () => {
    const w = page(world().host);
    await go(w, 'Record video');
    await at(w, 'record-start').trigger('click');
    await settle();
    Recorder.made[0]!.give(1);
    await settle();
    await at(w, 'record-stop').trigger('click');
    await settle();
    await button(w, 'Make a GIF').trigger('click');
    expect(tabs.at(-1)).toMatchObject({ tool: 'convert-video', values: { format: 'gif' } });
  });

  it('never applies a delayed save to a later recording', async () => {
    const sink = store(),
      host = world().host,
      w = page(host, sink);
    await go(w, 'Record video');
    let resolve!: (f: OpenedFile) => void;
    sink.save.mockImplementationOnce(() => new Promise<OpenedFile>((ok) => (resolve = ok)));
    for (let i = 0; i < 2; i++) {
      host.devices = world().devices;
      await at(w, 'record-start').trigger('click');
      await settle();
      Recorder.made[i]!.give(i + 1);
      await settle();
      await at(w, 'record-stop').trigger('click');
      await settle();
      if (!i) {
        await at(w, 'save-recording').trigger('click');
        await at(w, 'discard-recording').trigger('click');
        await settle();
      }
    }
    resolve(picture('first.webm'));
    await settle();
    expect(w.find('video').attributes('src')).toBe('/ffmedia/take2');
    expect(unsaved.get('c')!()).toBe(true);
    w.unmount();
  });
  it('gives Mac permission steps without treating cancellation as a denial', () => {
    const refused = { name: 'NotAllowedError' };
    expect(mediaProblem(refused, 'screen', true)).toMatch(/cancelled.*Privacy & Security.*Screen Recording/);
    expect(mediaProblem(refused, 'microphone', true)).toContain('Privacy & Security → Microphone');
    expect(mediaProblem({ name: 'AbortError' }, 'microphone')).toContain('microphone');
    expect(mediaProblem(refused, 'screen', false)).not.toContain('System Settings');
  });
  it('shows recording only with data, and says saved only when a file was written', async () => {
    const world_ = world(),
      sink = store();
    const w = page(world_.host, sink);
    await go(w, 'Record video');
    await at(w, 'record-start').trigger('click');
    await settle();
    expect(at(w, 'recording-state').text()).toContain('Starting…');
    Recorder.made[0]!.give(1);
    await settle();
    expect(at(w, 'recording-state').text()).toMatch(/^Recording/);
    expect(at(w, 'recording-timer').element.closest('[role=status]')).toBeNull();
    expect(at(w, 'recording-state').get('[role=status]').text()).toMatch(/^Recording/);
    expect(unsaved.get('c')!()).toBe(true);
    await at(w, 'record-stop').trigger('click');
    await settle();
    expect(w.find('video').attributes('src')).toBe('/ffmedia/take1');

    sink.save.mockResolvedValueOnce(null);
    await at(w, 'save-recording').trigger('click');
    await settle();
    expect(notices).toHaveLength(0);
    expect(unsaved.get('c')!()).toBe(true);
    await at(w, 'save-recording').trigger('click');
    await settle();
    expect(notices[0]?.title).toBe('Saved');
    expect(unsaved.get('c')!()).toBe(false);
  });

  it('keeps an earlier recording’s marks when a later one is opened', async () => {
    const sink = store(),
      host = world().host,
      w = page(host, sink);
    await go(w, 'Record video');
    await at(w, 'record-start').trigger('click');
    await settle();
    Recorder.made[0]!.give(1);
    await settle();
    await button(w, 'Add bookmark').trigger('click');
    await at(w, 'record-stop').trigger('click');
    await settle();
    expect(sink.meta).toHaveBeenCalledTimes(1);
    expect(sink.meta.mock.calls[0]?.[0]).toBe('take1');
    expect(sink.meta.mock.calls[0]?.[1]?.bookmarks?.length).toBe(1);
    expect(w.text()).toContain('Jump to mark 1');

    host.devices = world().devices;
    await at(w, 'record-start').trigger('click');
    await settle();
    Recorder.made[1]!.give(2);
    await settle();
    await at(w, 'record-stop').trigger('click');
    await settle();
    expect(sink.meta).toHaveBeenCalledTimes(2);
    expect(sink.meta.mock.calls[1]?.[0]).toBe('take2');
    expect(w.text()).not.toContain('Jump to mark 1');

    await at(w, 'recent-toggle').trigger('click');
    await at(w, 'take-take1')
      .findAll('button')
      .find((b) => b.text() === 'Open')!
      .trigger('click');
    await settle();
    expect(sink.meta).toHaveBeenCalledTimes(2);
    expect(w.find('video').attributes('src')).toBe('/ffmedia/take1');
    expect(at(w, 'recording-viewed').exists()).toBe(true);
    expect(w.text()).toContain('Jump to mark 1');
  });

  it('opens a recovered recording without replacing its marks', async () => {
    const kept: TakeEntry = {
      take: 'old',
      kind: 'recording',
      made: 'webm',
      status: 'recoverable',
      createdAt: 1,
      bytes: 10,
      segments: 1,
      durationMs: 4000,
      width: 320,
      height: 180,
      label: 'Kept recording',
      bookmarks: [1500],
    };
    const sink: Sink = store();
    sink.list = vi.fn(async () => [kept]);
    sink.recover = vi.fn(async () => ({ take: 'old', file: picture('Screen recording.webm', 'old') }));
    const w = page(world().host, sink);
    await settle();
    await at(w, 'recent-toggle').trigger('click');
    await button(w, 'Recover').trigger('click');
    await settle();
    expect(sink.meta).not.toHaveBeenCalled();
    expect(sink.recover).toHaveBeenCalledWith('old');
    expect(w.find('video').attributes('src')).toBe('/ffmedia/old');
    expect(at(w, 'recording-viewed').text()).toContain('Kept recording');
    expect(w.text()).toContain('Jump to mark 1');
  });

  it('says so when the window can’t play what it recorded, and still offers to save it', async () => {
    const w = page(world().host);
    await go(w, 'Record video');
    await at(w, 'record-start').trigger('click');
    await settle();
    Recorder.made[0]!.give(1);
    await settle();
    await at(w, 'record-stop').trigger('click');
    await settle();
    await w.find('video').trigger('error');
    expect(at(w, 'recording-unplayable').text()).toMatch(/can’t play it here/);
    expect(w.find('video').exists()).toBe(false);
    expect(at(w, 'save-recording').exists()).toBe(true);
    // Such a file is repaired before it can be converted.
    expect(w.findAll('button').some((b) => b.text() === 'Convert or trim')).toBe(false);
    await w
      .findAll('button')
      .find((b) => b.text() === 'Repair')!
      .trigger('click');
    expect(tabs.at(-1)).toMatchObject({ tool: 'repair-media', files: [{ handle: 'take1' }] });
  });

  it('removes the working copy of a saved recording when the next one starts', async () => {
    const sink = store(),
      w = page(world().host, sink);
    await go(w, 'Record video');
    await at(w, 'record-start').trigger('click');
    await settle();
    Recorder.made[0]!.give(1);
    await settle();
    await at(w, 'record-stop').trigger('click');
    await settle();
    await at(w, 'save-recording').trigger('click');
    await settle();
    await at(w, 'record-start').trigger('click');
    await settle();
    expect(sink.drop).toHaveBeenCalledWith('take1');
  });

  it('asks before Cancel throws away what was recorded', async () => {
    const { host } = world(),
      sink = store();
    const w = page(host, sink);
    await go(w, 'Record video');
    await at(w, 'record-start').trigger('click');
    await settle();
    Recorder.made[0]!.give(1);
    await settle();
    await at(w, 'record-cancel').trigger('click');
    await settle();
    expect(sink.drop).not.toHaveBeenCalled();
    expect(w.text()).toContain('Discard this recording?');
    await button(w, 'Keep recording').trigger('click');
    expect(at(w, 'recording-state').attributes('data-phase')).toBe('recording');
    await at(w, 'record-cancel').trigger('click');
    await button(w, 'Discard it').trigger('click');
    await settle();
    expect(sink.drop).toHaveBeenCalledWith('take1', true);
    w.unmount();
  });

  it('does not remove a recording that was handed to another tool', async () => {
    const { host } = world(),
      sink = store();
    const w = page(host, sink);
    await go(w, 'Record video');
    await at(w, 'record-start').trigger('click');
    await settle();
    Recorder.made[0]!.give(1);
    await settle();
    await at(w, 'record-stop').trigger('click');
    await settle();
    await w
      .findAll('button')
      .find((b) => b.text() === 'Convert or trim')!
      .trigger('click');
    await at(w, 'discard-recording').trigger('click');
    w.unmount();
    await settle();
    expect(sink.drop).not.toHaveBeenCalled();
  });

  it('saves a picture only once and keeps its replacement unsaved', async () => {
    const sink = store(),
      host = world().host,
      w = page(host, sink);
    let resolve!: (f: OpenedFile) => void;
    sink.save.mockImplementationOnce(() => new Promise<OpenedFile>((ok) => (resolve = ok)));
    await at(w, 'take-picture').trigger('click');
    await settle();
    const save = at(w, 'save-picture');
    await Promise.all([save.trigger('click'), save.trigger('click')]);
    await at(w, 'discard-picture').trigger('click');
    await go(w, 'Screenshot');
    host.devices = world().devices;
    await at(w, 'take-picture').trigger('click');
    await settle();
    expect(at(w, 'picture-frame').exists()).toBe(true);
    resolve(picture('first.png'));
    await settle();
    expect(unsaved.get('c')!()).toBe(true);
    expect(sink.save).toHaveBeenCalledTimes(1);
    w.unmount();
  });
  it('keeps a picture of the screen until it is saved or discarded', async () => {
    const { host } = world(),
      sink = store();
    sink.keep.mockResolvedValue(picture('Screen picture.png', 'shot'));
    const w = page(host, sink);
    await at(w, 'take-picture').trigger('click');
    await settle();
    expect(at(w, 'picture-frame').exists()).toBe(true);
    expect(unsaved.get('c')!()).toBe(true);
    await at(w, 'discard-picture').trigger('click');
    expect(sink.drop).toHaveBeenCalledWith('take1');
    expect(at(w, 'picture-frame').exists()).toBe(false);
  });

  it('opens a picture and reads the colour and distance from its pixels', async () => {
    const w = page(world().host);
    await opened(w);
    expect(bridge.draw).toHaveBeenCalledWith('preview', expect.objectContaining({ session: 's1' }));
    const frame = at(w, 'picture-frame');
    await frame.trigger('click', { clientX: 35, clientY: 35 });
    expect(at(w, 'colour').text()).toContain('#0D5C36');

    await w.find('[role="radiogroup"][aria-label="What a click on the picture does"] button:nth-child(2)').trigger('click');
    await frame.trigger('keydown', { key: 'Enter' });
    await frame.trigger('keydown', { key: 'ArrowLeft' });
    await frame.trigger('keydown', { key: 'Enter' });
    expect(at(w, 'distance').text()).toContain('1 px');
    w.unmount();
    expect(bridge.call).toHaveBeenCalledWith('close', { session: 's1' });
  });

  it('reads a very large picture from its reduced view, and says so', async () => {
    bridge.draw.mockResolvedValue({ width: 4, height: 2, full: [8000, 4000], warnings: [], data: pixels });
    const w = page(world().host);
    await opened(w);
    expect(w.text()).toContain('colours are read from what is shown');
    await at(w, 'picture-frame').trigger('click', { clientX: 35, clientY: 35 });
    expect(at(w, 'colour').text()).toContain('#0D5C36');
    expect(w.text()).toContain('Pointer at 5000, 3000');
  });

  it('reads text with the application’s recognition and hands marking to the picture studio', async () => {
    const w = page(world().host);
    await opened(w);
    await at(w, 'read-text').trigger('click');
    await settle();
    expect(bridge.call).toHaveBeenCalledWith('recognise', expect.objectContaining({ handle: 'photo.png', languages: ['eng'] }));
    expect(w.find('textarea').element.value).toBe('Total');

    await at(w, 'annotate').trigger('click');
    await settle();
    expect(tabs.at(-1)).toMatchObject({ kind: 'document', mode: 'mark', file: { handle: 'photo.png' } });
  });

  it('does not open what is not a picture', async () => {
    const w = page(world().host, store(), [{ ...picture('notes.pdf'), info: { type: 'pdf' } as never }]);
    await settle();
    expect(w.text()).toContain('notes.pdf is not a picture.');
    expect(bridge.draw).not.toHaveBeenCalled();
  });

  it('keeps earlier screenshots in the recent captures tray when capturing repeatedly', async () => {
    const sink = { ...store(), copy: vi.fn(async () => ({ copied: true })) };
    const host = world().host;
    const w = page(host, sink);
    for (let i = 0; i < 3; i++) {
      host.devices = world().devices;
      await go(w, 'Screenshot');
      await at(w, 'take-picture').trigger('click');
      await settle();
    }
    await at(w, 'copy-picture').trigger('click');
    await settle();
    expect(sink.copy).toHaveBeenCalledWith('take3', false);

    await at(w, 'recent-toggle').trigger('click');
    await settle();
    expect(at(w, 'take-take1').exists()).toBe(true);
    expect(at(w, 'take-take2').exists()).toBe(true);
    expect(at(w, 'take-take3').exists()).toBe(true);

    // Save the first take directly from the tray while the others stay intact.
    await at(w, 'take-take1')
      .findAll('button')
      .find((b) => b.text() === 'Save…')!
      .trigger('click');
    await settle();
    expect(sink.saved).toEqual(['take1']);
    expect(at(w, 'take-take1').text()).toContain('saved');
    expect(at(w, 'take-take3').text()).toContain('unsaved');
    w.unmount();
  });

  it('keeps a screenshot unsaved and preserves its cache when JPG export is cancelled', async () => {
    bridge.call.mockImplementation(async (name: string) => {
      if (name === 'open') return { session: 's1', info: { type: 'image' }, warnings: [] };
      if (name === 'pickSave') return null;
      return [];
    });
    const sink = store();
    const w = page(world().host, sink);
    await go(w, 'Screenshot');
    const formatSelect = w.findAll('select').find((s) => s.html().includes('jpeg'));
    expect(formatSelect).toBeDefined();
    await formatSelect!.setValue('jpeg');
    await at(w, 'take-picture').trigger('click');
    await settle();

    await at(w, 'save-picture').trigger('click');
    await settle();

    expect(bridge.call).toHaveBeenCalledWith('pickSave', expect.objectContaining({ name: expect.stringMatching(/\.jpg$/) }));
    expect(unsaved.get('c')?.()).toBe(true);
    w.unmount();
    expect(sink.drop).not.toHaveBeenCalledWith('take1');
  });

  it('keeps preserved recovery segments when saving a recovered partial recording', async () => {
    const partialEntry: TakeEntry = {
      take: 'take-partial-1',
      kind: 'recording',
      made: 'webm',
      status: 'partial',
      createdAt: 1,
      bytes: 128,
      segments: 2,
      durationMs: 4000,
      width: 320,
      height: 180,
      label: 'Partial recording',
      bookmarks: [],
    };
    const sink = {
      ...store(),
      list: vi.fn(async () => [partialEntry]),
      recover: vi.fn(async () => ({ take: 'take-partial-1', file: picture('recording-partial.webm', 'take-partial-1') })),
    };
    const w = page(world().host, sink);
    await settle();
    await at(w, 'recent-toggle').trigger('click');
    await settle();
    await button(w, 'Recover').trigger('click');
    await settle();
    await at(w, 'recent-toggle').trigger('click');
    await settle();

    const row = at(w, 'take-take-partial-1');
    expect(row.exists()).toBe(true);
    await row
      .findAll('button')
      .find((b) => b.text() === 'Save…')!
      .trigger('click');
    await settle();

    expect(sink.saved).toContain('take-partial-1');
    expect(row.text()).toContain('partial');
    w.unmount();
    expect(sink.drop).not.toHaveBeenCalledWith('take-partial-1');
  });
});

describe('guided scrolling screenshot stitcher', () => {
  function makePage(width: number, totalRows: number, headerRows: number): Uint8ClampedArray {
    const data = new Uint8ClampedArray(width * totalRows * 4);
    for (let y = 0; y < totalRows; y++) {
      for (let x = 0; x < width; x++) {
        const i = (y * width + x) * 4;
        if (y < headerRows) {
          data[i] = 13;
          data[i + 1] = 92;
          data[i + 2] = 54;
          data[i + 3] = 255;
        } else {
          // Unique per-row colour ramp with periodic horizontal stripe
          data[i] = (y * 7) % 255;
          data[i + 1] = (y * 13 + (x % 17)) % 255;
          data[i + 2] = (y * 3 + 40) % 255;
          data[i + 3] = 255;
        }
      }
    }
    return data;
  }

  function viewport(page: Uint8ClampedArray, width: number, headerRows: number, scrollY: number, viewH: number): Frame {
    const out = new Uint8ClampedArray(width * viewH * 4);
    // Sticky header stays pinned at top
    out.set(page.subarray(0, headerRows * width * 4), 0);
    const bodyStart = (headerRows + scrollY) * width * 4;
    const bodyRows = viewH - headerRows;
    out.set(page.subarray(bodyStart, bodyStart + bodyRows * width * 4), headerRows * width * 4);
    return { width, height: viewH, data: out };
  }

  it('stitches scrolled frames while skipping a sticky header and duplicate frames', () => {
    const w = 64;
    const full = makePage(w, 180, 12);
    const f1 = viewport(full, w, 12, 0, 80);
    const f1dup = viewport(full, w, 12, 0, 80);
    const f2 = viewport(full, w, 12, 40, 80);
    const f3 = viewport(full, w, 12, 80, 80);
    const result = stitchFrames([f1, f1dup, f2, f3]);
    expect(result.width).toBe(w);
    expect(result.skippedDuplicates).toBe(1);
    expect(result.seams).toHaveLength(2);
    expect(result.seams[0]!.stickyHeader).toBe(12);
    expect(result.height).toBe(160);
    expect(result.truncated).toBe(false);
  });

  it('bounds stitched height and flags truncation when a page exceeds the cap', () => {
    const w = 32;
    const full = makePage(w, 200, 0);
    const f1 = viewport(full, w, 0, 0, 80);
    const f2 = viewport(full, w, 0, 50, 80);
    const result = stitchFrames([f1, f2], 100);
    expect(result.height).toBe(100);
    expect(result.truncated).toBe(true);
  });
});

describe('presets and capability disclosure', () => {
  it('estimates storage and lists plain-language reasons for missing capabilities', () => {
    expect(RECORDING_PRESETS.map((p) => p.id)).toEqual(['everyday', 'tutorial', 'smooth', 'vertical', 'square']);
    expect(estimatedMbPerMinute(4_000_000, 1)).toBeGreaterThan(20);
    const notes = describeCapabilities({ ...world().host, chromium: false }, null);
    expect(notes.some((n) => n.id === 'computer-sound' && n.status === 'unsupported')).toBe(true);
    expect(notes.some((n) => n.id === 'area-record' && n.alternative)).toBe(true);
  });

  it('rolls over to a new playable segment when the segment threshold is reached', async () => {
    const w = world();
    const segmentsWritten = new Map<number, number[]>();
    let segCount = 1;
    const sink: Sink = {
      ...store(1000),
      piece: vi.fn(async (_take: string, at: number, bytes: Uint8Array, segment = 0) => {
        const list = segmentsWritten.get(segment) ?? [];
        expect(at).toBe(list.length);
        list.push(...bytes);
        segmentsWritten.set(segment, list);
      }),
      segment: vi.fn(async () => ({ segment: segCount, segments: ++segCount, bytes: 0 })),
    };
    const r = createRecorder(w.host, sink);
    void r.start({ microphone: false, segmentLimitBytes: 3 });
    await settle();
    Recorder.made[0]!.give(1, 2, 3);
    await settle();
    expect(sink.segment).toHaveBeenCalledWith('take1');
    expect(r.state.segments).toBe(2);
    expect(Recorder.made).toHaveLength(2);
    Recorder.made[1]!.give(4, 5);
    await settle();
    await r.stop();
    expect(segmentsWritten.get(0)).toEqual([1, 2, 3]);
    expect(segmentsWritten.get(1)).toEqual([4, 5]);
    expect(r.state.bytes).toBe(5);
    expect(r.state.phase).toBe('done');
  });

  it('applies preset dimensions, fps and framing to the encoded track and records actual output metadata', async () => {
    const w = world();
    w.screen.size = () => [1920, 1920];
    const framed = { track: new Track('video') as unknown as MediaStreamTrack, close: vi.fn() };
    w.screen.frame = vi.fn(() => framed);
    const sink = store();
    const r = createRecorder(w.host, sink);
    void r.start({ microphone: false, preset: presetById('vertical'), fit: 'fill' });
    await settle();
    expect(w.screen.frame).toHaveBeenCalledWith(expect.objectContaining({ width: 1080, height: 1920, fps: 30, fit: 'fill' }));
    expect(r.state.actual).toMatchObject({ width: 1080, height: 1920, fps: 30 });
    expect(Recorder.made[0]!.stream.getVideoTracks()).toEqual([framed.track]);
    Recorder.made[0]!.give(1);
    await r.stop();
    expect(framed.close).toHaveBeenCalled();
  });

  it('does not enlarge a smaller picture to the preset size', async () => {
    const small = negotiateRecording(400, 200, presetById('everyday'), 'fit');
    expect(small).toMatchObject({ width: 400, height: 200, fps: 30, composite: false, limited: true });
    expect(wholeMilliseconds(12.6)).toBe(13);
    expect(wholeMilliseconds(-4)).toBe(0);
    expect(wholeMilliseconds(Number.NaN)).toBe(0);
    const w = world();
    const framed = { track: new Track('video') as unknown as MediaStreamTrack, close: vi.fn() };
    w.screen.frame = vi.fn(() => framed);
    const r = createRecorder(w.host, store());
    void r.start({ microphone: false, preset: presetById('everyday'), fit: 'fit' });
    await settle();
    expect(w.screen.frame).not.toHaveBeenCalled();
    expect(r.state.actual).toMatchObject({ width: 400, height: 200, fps: 30 });
    expect(r.state.requested).toMatchObject({ width: 1920, height: 1080 });
    expect(r.state.note).toMatch(/not enlarged/);
  });

  it('keeps a failed publish on disk and retries it without deleting the take', async () => {
    const sink = store();
    sink.keep.mockRejectedValueOnce(new Error('disk full'));
    const r = createRecorder(world().host, sink);
    void r.start({ microphone: false });
    await settle();
    Recorder.made[0]!.give(1, 2, 3);
    await settle();
    await r.stop();
    expect(r.state.phase).toBe('recoverable');
    expect(sink.drop).not.toHaveBeenCalled();
    expect(sink.held.get('take1')).toEqual([1, 2, 3]);
    await r.retry();
    expect(r.state.phase).toBe('done');
    expect(r.state.result?.take).toBe('take1');
    expect(sink.drop).not.toHaveBeenCalled();
    expect(sink.keep).toHaveBeenCalledTimes(2);
  });

  it('splits tall scrolling captures into ordered parts without dropping or duplicating rows', () => {
    const w = 32;
    const totalRows = 160;
    const data = new Uint8ClampedArray(w * totalRows * 4);
    for (let y = 0; y < totalRows; y++) {
      for (let x = 0; x < w; x++) {
        const i = (y * w + x) * 4;
        data[i] = y;
        data[i + 1] = (y * 3) % 255;
        data[i + 2] = 90;
        data[i + 3] = 255;
      }
    }
    const slice = (from: number, h: number): Frame => ({
      width: w,
      height: h,
      data: data.subarray(from * w * 4, (from + h) * w * 4),
    });
    const parts = stitchFramesSplit([slice(0, 80), slice(40, 80), slice(80, 80)], 100);
    expect(parts).toHaveLength(2);
    expect(parts[0]!.height).toBe(100);
    expect(parts[1]!.height).toBe(60);
    // First row of part 2 must be exact row 100 from source (no gap, no duplicate).
    expect(parts[1]!.data[0]).toBe(100);
    // Last row of part 2 must be exact row 159.
    expect(parts[1]!.data[59 * w * 4]).toBe(159);
  });

  it('routes queued and live capture actions through one authoritative session owner', async () => {
    clearCaptureOwners();
    const first: string[] = [];
    const second: string[] = [];
    let live = false;
    expect(dispatchCaptureAction('take-screenshot')).toBe(false);
    const unsub = registerCaptureOwner('tab-1', (a) => first.push(a), {
      session: () => 'session-a',
      live: () => live,
      visible: () => true,
    });
    registerCaptureOwner('tab-2', (a) => second.push(a), {
      session: () => 'session-b',
      live: () => false,
      visible: () => false,
    });
    await settle();
    expect(first).toEqual(['take-screenshot']);
    expect(second).toEqual([]);
    expect(dispatchCaptureAction('toggle-pause')).toBe(false);
    live = true;
    expect(dispatchCaptureAction('toggle-pause')).toBe(true);
    expect(dispatchCaptureAction('stop', 'session-a')).toBe(true);
    expect(dispatchCaptureAction('stop', 'missing')).toBe(false);
    expect(first).toEqual(['take-screenshot', 'toggle-pause', 'stop']);
    expect(second).toEqual([]);
    unsub();
    expect(dispatchCaptureAction('toggle-pause')).toBe(false);
    expect(findTools('Capture & Record')[0]?.id).toBe('capture');
    expect(findTools('Capture and record')[0]?.id).toBe('capture');
  });

  it('streams a tall page without keeping every frame', () => {
    const w = 32;
    const totalRows = 100;
    const page = new Uint8ClampedArray(w * totalRows * 4);
    for (let y = 0; y < totalRows; y++) {
      for (let x = 0; x < w; x++) {
        const i = (y * w + x) * 4;
        page[i] = (y * 7) % 255;
        page[i + 1] = (y * 13 + (x % 17)) % 255;
        page[i + 2] = (y * 3 + 40) % 255;
        page[i + 3] = 255;
      }
    }
    const slice = (from: number, h: number): Frame => ({
      width: w,
      height: h,
      data: page.subarray(from * w * 4, (from + h) * w * 4),
    });
    const stream = createStitchStream(50);
    stream.add(slice(0, 40));
    stream.add(slice(20, 40));
    stream.add(slice(40, 40));
    expect(stream.retainedFrames()).toBeLessThanOrEqual(2);
    expect(stream.undo()).toBe(true);
    expect(stream.count()).toBe(2);
    stream.add(slice(40, 40));
    expect(stream.retainedFrames()).toBeLessThanOrEqual(2);
    const parts = [];
    for (let part = stream.takeNext(); part; part = stream.takeNext()) parts.push(part);
    expect(parts.length).toBeGreaterThan(1);
    expect(parts.every((part) => part.height <= 50)).toBe(true);
    expect(parts[0]!.data[0]).toBe(0);
    stream.release();
    expect(stream.retainedFrames()).toBe(0);
  });
});
