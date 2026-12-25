import { defineConfig } from 'vitepress'
import { metadata, repo, site } from './metadata.mjs'
import { searchAccessibility } from './search.mjs'

const group = (text, pages) => ({
  text,
  items: pages.map(([text, path]) => ({ text, link: '/' + path }))
})

export default defineConfig({
  title: 'QuireHut',
  description: 'Learn to edit PDFs, work with images and data, capture a screen and publish Markdown on your computer.',
  base: '/QuireHut/',
  router: { prefetchLinks: false },
  lang: 'en',
  vite: { plugins: [searchAccessibility] },
  sitemap: { hostname: site },
  transformPageData: metadata,
  transformHead: ({ page }) => page === '404.md'
    ? [['meta', { name: 'robots', content: 'noindex' }]]
    : [],
  head: [['link', { rel: 'icon', href: '/QuireHut/quirehut.png' }]],
  srcExclude: ['release-notes.md', 'signing.md', 'specification-notes.md'],
  // Render repository Markdown as text and code, including examples of template syntax.
  markdown: {
    theme: { light: 'github-light', dark: 'github-dark-high-contrast' },
    config(md) {
      md.options.html = false
      // Only the installer picker is a component. Keep raw HTML disabled in guides.
      md.block.ruler.before('paragraph', 'downloads', (state, line, end, silent) => {
        if (state.src.slice(state.bMarks[line], state.eMarks[line]) !== '<Downloads />') return false
        if (!silent) {
          state.push('html_block', '', 0).content = '<Downloads />'
          state.line = line + 1
        }
        return true
      })
      const image = md.renderer.rules.image
      md.renderer.rules.image = (tokens, i, ...args) => {
        const token = tokens[i]
        if (token.attrGet('src')?.includes('screenshots/')) {
          token.attrSet('loading', 'lazy')
          token.attrSet('decoding', 'async')
          const editor = token.attrGet('src').endsWith('edit-pdf.webp')
          token.attrSet('width', editor ? '2880' : '2560')
          token.attrSet('height', editor ? '1800' : '1600')
        }
        return image(tokens, i, ...args)
      }
      const highlight = md.options.highlight
      md.options.highlight = (code, lang, attrs) =>
        highlight(code, ['dot', 'plantuml', 'chart', 'map', 'geojson', 'topojson'].includes(lang) ? 'txt' : lang, attrs)
    }
  },
  themeConfig: {
    logo: '/quirehut.png',
    nav: [
      { text: 'Manual', link: '/help' },
      { text: 'Tools', link: '/tools' },
      { text: 'Developers', link: '/developers' },
      { text: 'Privacy', link: '/privacy' },
      { text: 'Download', link: '/start' }
    ],
    sidebar: [
      group('Get started', [
        ['Download and install', 'start'], ['Tool guides', 'tools'], ['User manual', 'help'],
        ['Shortcuts', 'shortcuts'], ['Troubleshooting', 'troubleshooting']
      ]),
      group('Reference', [
        ['Command line', 'cli'], ['Supported formats', 'formats'], ['Diagrams and charts', 'diagrams'],
        ['Text recognition', 'recognition'], ['Optional models', 'models'], ['File limits', 'limits'],
        ['Known limitations', 'limitations']
      ]),
      group('Trust', [['Privacy and storage', 'privacy'], ['Security', 'security']]),
      group('For developers', [
        ['Developer tools and code', 'developers'], ['Architecture', 'architecture'],
        ['Performance', 'performance'], ['Benchmarks', 'benchmarks']
      ])
    ],
    outline: { level: [2,3], label: 'On this page' },
    search: { provider: 'local' },
    socialLinks: [{ icon: 'github', link: repo }],
    editLink: { pattern: repo + '/edit/main/docs/:path', text: 'Suggest an edit on GitHub' },
    footer: { message: `Released under the <a href="${repo}/blob/main/LICENSE">Apache 2.0 licence</a>`, copyright: '© 2026 QuireHut' }
  }
})
