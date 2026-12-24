import { mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';

const forget = vi.hoisted(() => vi.fn());
vi.mock('@/lib/tiles', () => ({ TILE: 512, tile: () => Promise.resolve(null), forget, forgetAll: () => {} }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: () => Promise.resolve(null),
}));
import TileSurface from '@/components/TileSurface.vue';
import * as store from '@/lib/store';

describe('closing a document', () => {
  it('lets go of its pictures', () => {
    const tab = { id: 'd', kind: 'document', title: 'd', session: { session: 's7', dirty: false }, file: {}, mode: '' };
    store.tabs.push(tab as unknown as store.Tab);
    store.closeTab('d');
    expect(forget).toHaveBeenCalledWith('s7');
  });
  it('leaves no cached picture tied to the page it was on', () => {
    vi.stubGlobal(
      'IntersectionObserver',
      class {
        observe() {}
        disconnect() {}
      },
    );
    const page = mount(TileSurface, {
      props: { session: 's', version: 1, page: 0, width: 100, height: 100, zoom: 1, label: 'Page 1' },
    });
    // What a drawn tile is: a canvas the picture cache also holds, which would keep the whole page alive.
    const tile = document.createElement('canvas');
    page.get('.layer').element.append(tile);
    page.unmount();
    expect(tile.parentNode).toBeNull();
    vi.unstubAllGlobals();
  });
});
