import { fileURLToPath } from 'node:url'

// The site has its own search window. The theme keeps its button, its shortcuts and the index.
export const searchBox = { find: /^.*\/VPLocalSearchBox\.vue$/, replacement: fileURLToPath(new URL('./theme/SearchBox.vue', import.meta.url)) }

// The pinned theme reads the keys of the shortcut aloud. Adapt the button at build time.
export const searchAccessibility = {
  name: 'local-search-accessibility',
  enforce: 'pre',
  transform(source, id) {
    if (!id.includes('/vitepress/dist/client/theme-default/components/')) return
    if (id.endsWith('/VPLocalSearchBox.vue')) throw new Error('Review the search window after upgrading VitePress')
    if (!id.endsWith('/VPNavBarSearchButton.vue')) return
    return source
      .replace('class="DocSearch-Button-Keys"', 'class="DocSearch-Button-Keys" aria-hidden="true"')
      .replace('>K</kbd>', '></kbd>')
      .replace('class="DocSearch DocSearch-Button"', 'class="DocSearch DocSearch-Button" aria-keyshortcuts="Control+k Meta+k"')
  }
}
