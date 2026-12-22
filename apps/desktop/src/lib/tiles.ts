/** Loads document tiles through one short queue so scrolling never floods the worker. */
import { draw, type Pixels } from './bridge';

export const TILE = 512;
interface Want {
  key: string;
  wanted: () => boolean;
  run: () => Promise<void>;
  drop: () => void;
}
const queue: Want[] = [];
let busy = 0;
const cache = new Map<string, HTMLCanvasElement>();
/** About 96 MB of pixels at most. */
const LIMIT = 96;

function pump(): void {
  while (busy < 2) {
    // Newest requests first: they are what is on screen now.
    const w = queue.pop();
    if (!w) return;
    if (!w.wanted()) {
      w.drop();
      continue;
    }
    busy++;
    void w.run().finally(() => {
      busy--;
      pump();
    });
  }
}
export function paint(p: Pixels): HTMLCanvasElement {
  const c = document.createElement('canvas');
  c.width = p.width;
  c.height = p.height;
  c.getContext('2d')?.putImageData(new ImageData(p.data, p.width, p.height), 0, 0);
  return c;
}
export interface TileAsk {
  session: string;
  version: number;
  /** Counts the states of a paragraph being typed; zero for the document itself. */
  draft?: number;
  /** The page as it was when the document was opened. */
  before?: boolean;
  page: number;
  scale: number;
  x: number;
  y: number;
  w: number;
  h: number;
}
/** Resolves with null when the tile is no longer wanted. */
export function tile(t: TileAsk, wanted: () => boolean): Promise<HTMLCanvasElement | null> {
  const key = [t.session, t.version, t.draft ?? 0, +!!t.before, t.page, t.scale.toFixed(4), t.x, t.y, t.w, t.h].join();
  const hit = cache.get(key);
  if (hit) {
    cache.delete(key);
    cache.set(key, hit);
    return Promise.resolve(hit);
  }
  return new Promise((done, fail) => {
    queue.push({
      key,
      wanted,
      drop: () => done(null),
      run: async () => {
        try {
          const c = paint(
            await draw('tile', {
              session: t.session,
              page: t.page,
              scale: t.scale,
              x: t.x,
              y: t.y,
              w: t.w,
              h: t.h,
              draft: !!t.draft,
              before: !!t.before,
            }),
          );
          if (!t.draft) cache.set(key, c);
          while (cache.size > LIMIT) {
            const first = cache.keys().next().value;
            if (first === undefined) break;
            cache.delete(first);
          }
          done(c);
        } catch (e) {
          fail(e as Error);
        }
      },
    });
    pump();
  });
}
/** Frees pictures of a closed or edited document. */
export function forget(session: string, keep = -1): void {
  for (const k of [...cache.keys()]) if (k.startsWith(`${session},`) && !k.startsWith(`${session},${keep},`)) cache.delete(k);
}
export function forgetAll(): void {
  cache.clear();
}
