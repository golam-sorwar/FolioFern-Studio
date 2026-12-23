/** Short jobs whose results are only looked at: samples, and light copies for players that can't show a file. */
import { convertFileSrc } from '@tauri-apps/api/core';
import type { FfError } from '@/bindings/FfError';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import { AppError, call, native } from './bridge';
import { dropJob, finished, settings } from './store';

/** Where a player reads a file. The page only ever holds its handle. */
export const mediaUrl = (handle: string): string => (native ? convertFileSrc(handle, 'ffmedia') : `/ffmedia/${handle}`);

export interface Shown {
  url: string;
  bytes: number;
  release: () => void;
}
const refer = (f: OpenedFile) => ({ handle: f.handle, revision: f.revision });

export async function brief(
  file: OpenedFile,
  step: Operation,
  extras: OpenedFile[],
  began: (job: string) => void,
): Promise<Shown> {
  const job = await call('start', {
    request: {
      schema: 1,
      inputs: [refer(file)],
      extras: extras.map(refer),
      steps: [step],
      pattern: '{stem}.{ext}',
      resource: settings.resource,
    },
  });
  began(job);
  try {
    const item = (await finished(job)).items[0];
    const made = item?.outputs[0];
    if (!made) throw new AppError(item?.error ?? ({ code: 'cancelled' } satisfies FfError));
    const { handle } = await call('useOutput', { handle: made.handle });
    return {
      url: mediaUrl(handle),
      bytes: made.facts.bytes,
      release: () => {
        void call('forget', { handles: [handle] }).catch(() => undefined);
        void dropJob(job);
      },
    };
  } catch (e) {
    void dropJob(job);
    throw e;
  }
}

/** One track of a file and what a request would do to it. */
export interface TrackPlan {
  kind: 'video' | 'audio' | 'text' | 'cover' | 'other';
  codec: string;
  language: string;
  channels: number;
  deal: 'copy' | 'convert' | 'lose';
  to: string;
  why: string;
}
export interface MediaPlan {
  tracks: TrackPlan[];
  problem: string | null;
  seconds: number;
  chapters: number;
  hdr: boolean;
  variable: boolean;
  encoder: string | null;
  hevc: { read: boolean; write: boolean };
  name: string;
}

const reasons: Record<string, string> = {
  'sound-only': 'only the sound is saved',
  'cannot-hold': 'this format can’t hold it',
  'one-picture': 'only the first picture track is used',
  'one-sound': 'only the first sound track is used',
  'picture-text': 'these subtitles are pictures',
  asked: 'as you chose',
  drawn: 'drawn into the picture',
  'extra-data': 'data of the camera or program',
};
const kinds = { video: 'Picture', audio: 'Sound', text: 'Subtitles', cover: 'Cover', other: 'Other data' };
const language = (code: string): string => {
  if (!code || code === 'und') return '';
  try {
    return new Intl.DisplayNames(['en'], { type: 'language', fallback: 'none' }).of(code) ?? code;
  } catch {
    return code;
  }
};
const sides = (n: number) => (n === 1 ? 'mono' : n === 2 ? 'stereo' : n > 2 ? `${n} channels` : '');

/** What happens to a track, in words. */
export function tell(t: TrackPlan): { name: string; text: string; lost: boolean } {
  const about = [language(t.language), t.codec === 'text' ? '' : t.codec, t.kind === 'audio' ? sides(t.channels) : '']
    .filter(Boolean)
    .join(', ');
  const text = {
    copy: 'copied without loss',
    convert: t.to === t.codec ? (t.kind === 'text' ? 'kept' : `encoded again as ${t.to}`) : `converted to ${t.to}`,
    lose: `left out, ${reasons[t.why] ?? 'not supported'}`,
  }[t.deal];
  return { name: `${kinds[t.kind]}${about ? ` · ${about}` : ''}`, text, lost: t.deal === 'lose' && t.why !== 'asked' };
}
const encoders: [RegExp, string][] = [
  [/_videotoolbox$/, 'Encoded by macOS, with the video chip when it is free.'],
  [/_mf$/, 'Encoded by Windows.'],
  [/./, 'Encoded by the processor.'],
];
export const encodedBy = (name: string): string => encoders.find(([r]) => r.test(name))![1];
