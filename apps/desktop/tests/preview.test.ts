import { flushPromises, shallowMount } from '@vue/test-utils';
import { ref } from 'vue';
import { beforeEach, expect, it, vi } from 'vitest';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { OutputFile } from '@/bindings/OutputFile';
import type { Operation } from '@/bindings/Operation';
import type { Session } from '@/bindings/Session';
import type { Shown } from '@/lib/clip';
import StudioCompare from '@/components/StudioCompare.vue';
import CompareSplit from '@/components/CompareSplit.vue';
import ClipPreview from '@/components/ClipPreview.vue';
import CompressView from '@/views/CompressView.vue';
import ImageStudio from '@/views/ImageStudio.vue';
import { imageEdits } from '@/lib/store';

const mocks = vi.hoisted(() => ({ call: vi.fn(), brief: vi.fn(), candidate: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: mocks.call,
  draw: vi.fn(async () => ({})),
}));
vi.mock('@/lib/clip', async (real) => ({ ...(await real<typeof import('@/lib/clip')>()), brief: mocks.brief }));
vi.mock('@/lib/candidate', () => ({ useCandidate: mocks.candidate }));

const info: Session['info'] = {
  type: 'image',
  width: 60,
  height: 50,
  format: 'jpeg',
  alpha: false,
  pageSizes: [],
  metadata: [],
  channels: 3,
  bitDepth: 8,
  extensionMismatch: false,
  hasGps: false,
  orientation: 1,
  ppi: null,
  frames: 1,
  profile: null,
};
const file: OpenedFile = { handle: 'source', name: 'test.jpg', revision: 'r', bytes: 1000, info, error: null };
const output = (handle: string, size = 123): OutputFile => ({
  handle,
  name: file.name,
  saved: false,
  facts: { bytes: size, warnings: [], pages: null, quality: null, width: 60, height: 50, unchanged: false },
});
const session = (handle: string): Session => ({
  session: handle,
  info,
  version: 1,
  dirty: false,
  name: file.name,
  bytes: file.bytes,
  undo: null,
  redo: null,
  samePages: true,
  warnings: [],
});
const draft = () => ({
  output: ref<OutputFile | null>(output('draft')),
  working: ref(false),
  error: ref(null),
  saving: ref(false),
  touch: vi.fn(),
  stop: vi.fn(),
  ready: ref(true),
  save: vi.fn(async (): Promise<OutputFile | null> => output('saved')),
});
beforeEach(() => {
  vi.clearAllMocks();
  mocks.candidate.mockReturnValue(draft());
  mocks.call.mockImplementation(async (op, arg) => {
    if (op === 'useOutput') return { handle: 'opened-' + arg.handle };
    if (op === 'open') return session(arg.handle);
  });
});

it('compares only matching drafts and releases the session of a late result', async () => {
  let finish!: (s: Session) => void;
  const normal = mocks.call.getMockImplementation()!;
  mocks.call.mockImplementation(async (op, arg) =>
    op === 'open' && arg.handle === 'opened-old'
      ? new Promise<Session>((resolve) => {
          finish = resolve;
        })
      : normal(op, arg),
  );
  const w = shallowMount(StudioCompare, {
    global: { stubs: { KeepAlive: false } },
    props: { file, extras: [], steps: [], output: output('old') },
  });
  try {
    await flushPromises();
    await w.setProps({ output: output('new', 765) });
    await flushPromises();
    finish(session('late'));
    await flushPromises();
    const compare = w.getComponent(CompareSplit);
    expect(compare.props('after')).toMatchObject({ label: 'Export preview', session: 'opened-new', note: '765 B' });
    expect(compare.props('before').label).toBe('Edited, before encoding');
    expect(mocks.call).toHaveBeenCalledWith('close', { session: 'late' });
    expect(mocks.call).toHaveBeenCalledWith('forget', { handles: ['opened-old'] });
    await w.setProps({ output: null });
    expect(compare.props('after')).toBeNull();
    expect(mocks.call).toHaveBeenCalledWith('close', { session: 'opened-new' });
    mocks.call.mockRejectedValueOnce(new Error('missing'));
    await w.setProps({ output: output('bad') });
    await flushPromises();
    expect(w.find('[role="alert"]').exists()).toBe(true);
    expect(compare.props('after')).toBeNull();
    await w.setProps({ output: output('retry') });
    await flushPromises();
    expect(compare.props('after')?.session).toBe('opened-retry');
  } finally {
    w.unmount();
  }
});

it('hides obsolete compression sizes and pixels while calculating the next draft', async () => {
  const d = draft();
  mocks.candidate.mockReturnValue(d);
  const w = shallowMount(CompressView, { props: { files: [file] } });
  try {
    await flushPromises();
    const compare = w.getComponent(CompareSplit);
    expect(compare.props('before').label).toBe('Original');
    expect(compare.props('after')?.session).toBe('opened-draft');
    d.working.value = true;
    d.ready.value = false;
    await flushPromises();
    expect(compare.props('after')).toBeNull();
    expect(w.text()).toContain('Updating preview');
    expect(w.text()).not.toContain('123 B');
    expect(w.get('button.primary').attributes('disabled')).toBeDefined();
    d.output.value = output('next', 345);
    d.working.value = false;
    d.ready.value = true;
    await flushPromises();
    expect(compare.props('after')).toMatchObject({ session: 'opened-next', note: '345 B' });
  } finally {
    w.unmount();
  }
});

it('offers a matte and keeps the transformation after saving a clear cutout of an opaque photo', async () => {
  const d = draft();
  d.save.mockImplementationOnce(async () => null);
  mocks.candidate.mockReturnValue(d);
  const tab = { id: 'img', title: file.name, kind: 'document' as const, session: session('src'), file, mode: 'cutout' };
  const w = shallowMount(ImageStudio, { props: { tab } });
  try {
    const button = (name: string) => w.findAll('button').find((b) => b.text().includes(name))!;
    await button('Remove a green or blue wall').trigger('click');
    imageEdits.get('img')!.showExport();
    await flushPromises();
    expect(w.text()).toContain('JPG fills transparent areas');
    expect(w.find('colour-field-stub').exists()).toBe(true);
    await button('Save a copy').trigger('click');
    await flushPromises();
    expect(tab.session.dirty).toBe(true);
    await button('Save a copy').trigger('click');
    await flushPromises();
    expect(tab.session.dirty).toBe(false);
    expect(imageEdits.get('img')?.changed()).toBe(true);
    w.getComponent({ name: 'SizeLimit' }).vm.$emit('update:modelValue', 199999);
    await flushPromises();
    expect(w.text()).toContain('Changing format clears the size limit');
    await button('PNG').trigger('click');
    expect(w.text()).not.toContain('fills transparent areas');
    expect(w.text()).not.toContain('Changing format clears the size limit');
    await button('Reset').trigger('click');
    expect(imageEdits.get('img')?.changed()).toBe(false);
  } finally {
    w.unmount();
  }
  expect(imageEdits.has('img')).toBe(false);
});

it('previews a video track without known dimensions and offers a fallback when only audio plays', async () => {
  const movie = { ...file, name: 'movie.flv', info: { type: 'media', details: { videoTracks: 1, width: 0 } } } as OpenedFile;
  mocks.call.mockResolvedValueOnce([]);
  const w = shallowMount(ClipPreview, {
    props: { modelValue: {}, file: movie, video: true, locked: false, batch: false, range: true, cuts: false, request: null },
  });
  try {
    expect(w.find('video').exists()).toBe(true);
    expect(mocks.call).toHaveBeenCalledWith(
      'lookAtMedia',
      expect.objectContaining({ ask: expect.objectContaining({ look: 'film' }) }),
    );
    await w.get('video').trigger('loadedmetadata');
    expect(w.text()).toContain('Prepare a preview');
  } finally {
    w.unmount();
  }
});

it('uses only effective media targets and drops superseded sample work', async () => {
  const audio = { ...file, name: 'test.wav', info: { type: 'media', details: { duration: 10 } } } as OpenedFile;
  const settings = { format: 'mp3', limit: 550 };
  const request = (maxBytes?: number, extras: OpenedFile[] = []) => ({
    step: { op: 'media', format: maxBytes ? 'mp3' : 'flac', settings: { maxBytes } } as Operation,
    extras,
  });
  let finish!: (s: Shown) => void;
  const release = vi.fn();
  const result = { url: '/ffmedia/example', bytes: 200, release };
  mocks.brief
    .mockImplementationOnce(
      () =>
        new Promise<Shown>((resolve) => {
          finish = resolve;
        }),
    )
    .mockResolvedValue(result);
  const w = shallowMount(ClipPreview, {
    props: {
      modelValue: settings,
      file: audio,
      video: false,
      locked: false,
      batch: false,
      range: true,
      cuts: false,
      request: request(500),
    },
  });
  try {
    const start = () =>
      w
        .findAll('button')
        .find((b) => b.text() === 'Try 5 seconds')!
        .trigger('click');
    expect(w.text()).toContain('Target 500 B');
    await start();
    await w.setProps({ request: request(500, [file]) });
    finish(result);
    await flushPromises();
    expect(release).toHaveBeenCalledOnce();
    expect(w.text()).not.toContain('About 400 B');
    await start();
    await flushPromises();
    expect(w.text()).toContain('Estimated full file from sample');
    expect(w.text()).toContain('About 400 B');
    await w.setProps({ request: request(), modelValue: { ...settings, format: 'flac' } });
    expect(w.text()).not.toContain('Target');
    expect(w.text()).not.toContain('550 B');
    expect(release).toHaveBeenCalledTimes(2);
  } finally {
    w.unmount();
  }
});

it('hides the previous result while a different file loads and releases a late handle', async () => {
  const { default: ResultPreview } = await import('@/components/ResultPreview.vue');
  const get = vi
    .spyOn(HTMLCanvasElement.prototype, 'getContext')
    .mockReturnValue({ putImageData: vi.fn() } as unknown as CanvasRenderingContext2D);
  vi.stubGlobal('ImageData', class {});
  let finish!: (f: { handle: string }) => void;
  const late = new Promise<{ handle: string }>((resolve) => {
    finish = resolve;
  });
  const w = shallowMount(ResultPreview, { props: { outputs: [output('a'), { ...output('b'), name: 'other.jpg' }] } });
  try {
    await flushPromises();
    expect((w.get('canvas').element as HTMLCanvasElement).style.display).not.toBe('none');
    mocks.call.mockImplementationOnce(() => late);
    await w.get('button[aria-label="Next file"]').trigger('click');
    expect(w.get('canvas').attributes('aria-label')).toContain('other.jpg');
    expect((w.get('canvas').element as HTMLCanvasElement).style.display).toBe('none');
  } finally {
    w.unmount();
    get.mockRestore();
    vi.unstubAllGlobals();
  }
  finish({ handle: 'late-b' });
  await flushPromises();
  expect(mocks.call).toHaveBeenCalledWith('forget', { handles: ['late-b'] });
});
