import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Field, Tool } from '@/lib/tools';

/** The tools as a computer of this kind shows them. */
async function on(platform: string): Promise<{ video: Tool; audio: Tool }> {
  vi.resetModules();
  vi.spyOn(navigator, 'platform', 'get').mockReturnValue(platform);
  const { mediaTool } = await import('@/lib/media');
  return { video: mediaTool(true), audio: mediaTool(false) };
}
const field = (t: Tool, key: string): Field | undefined => ('fields' in t ? t.fields.find((f) => f.key === key) : undefined);
function codecs(t: Tool): string[] {
  const f = field(t, 'codec');
  return f?.type === 'select' ? f.options.map(([k]) => k) : [];
}

describe('video and sound', () => {
  afterEach(() => vi.restoreAllMocks());

  it('offers only the codecs a system can write', async () => {
    expect(codecs((await on('Linux x86_64')).video)).toEqual(['auto', 'h264', 'av1', 'vp8', 'vp9']);
    expect(codecs((await on('MacIntel')).video)).toContain('hevc');
    expect(codecs((await on('Win32')).video)).toContain('hevc');
  });
  it('offers the graphics card only where it is a choice', async () => {
    expect(field((await on('Win32')).video, 'hardware')).toBeDefined();
    expect(field((await on('Linux x86_64')).video, 'hardware')).toBeUndefined();
    expect(field((await on('MacIntel')).video, 'hardware')).toBeUndefined();
  });
  it('never asks for other software', async () => {
    for (const system of ['Linux x86_64', 'MacIntel', 'Win32']) {
      const { video, audio } = await on(system);
      expect(JSON.stringify([video, audio])).not.toMatch(/ffmpeg|ffprobe|install/i);
    }
  });
});
