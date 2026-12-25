// The pinned theme wraps the search field in a button and nests links in
// interactive options. Adapt just those templates at build time so the
// default index, shortcuts, result navigation and focus trap stay in use.
export const searchAccessibility = {
  name: 'local-search-accessibility',
  enforce: 'pre',
  transform(source, id) {
    if (!id.includes('/vitepress/dist/client/theme-default/components/')) return
    if (id.endsWith('/VPNavBarSearchButton.vue')) {
      return source
        .replace('class="DocSearch-Button-Keys"', 'class="DocSearch-Button-Keys" aria-hidden="true"')
        .replace('>K</kbd>', '></kbd>')
        .replace('class="DocSearch DocSearch-Button"', 'class="DocSearch DocSearch-Button" aria-keyshortcuts="Control+k Meta+k"')
    }
    if (!id.endsWith('/VPLocalSearchBox.vue')) return
    const corrected = source
      .replace(/role="button"\s+:aria-owns="[^"]+"\s+aria-expanded="true"\s+aria-haspopup="listbox"/,
        'role="dialog" aria-modal="true"')
      .replace('</label>', '<span class="visually-hidden">{{ buttonText }}</span></label>')
      .replace(/(:id="'localsearch-item-' \+ index"\s+:aria-selected="[^"]+"\s+role="option")\s*>\s*<a\s/,
        'role="none">\n            <a $1\n              ')
      .replace(/:aria-label="\[\.\.\.p\.titles, p\.title\].*?"/, '')
      .replace('class="title-icon"', 'class="title-icon" aria-hidden="true"')
      .replaceAll('<kbd :aria-label=', '<kbd role="img" :aria-label=')
      // The input gets focus before the trap activates. Remember the opener first.
      .replace('const { activate } = useFocusTrap(el, {', `const opener = document.activeElement
const openedAt = location.href
const { activate } = useFocusTrap(el, {
  preventScroll: true,
  setReturnFocus: () => {
    if (location.href !== openedAt) return false
    return opener instanceof HTMLElement && opener !== document.body ? opener : '#local-search button'
  },`)
    if (!corrected.includes('role="dialog"') || !corrected.includes('<a :id="\'localsearch-item-')) {
      throw new Error('Review the local search dialog and options after upgrading VitePress')
    }
    return corrected
  }
}
