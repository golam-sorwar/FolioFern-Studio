import { defineConfig } from 'vitepress'
import { technical } from './audience.mjs'
import { metadata, repo, site } from './metadata.mjs'
import { searchAccessibility, searchBox } from './search.mjs'

const group = (text, pages) => ({
  text,
  items: pages.map(([text, path]) => ({ text, link: '/' + path }))
})

const everydayPages = [
  group('Get started', [['Download and install', 'start'], ['Download safety', 'download-safety'], ['Tool guides', 'tools'], ['User manual', 'help']]),
  group('Quick answers', [
    ['Shortcuts', 'shortcuts'], ['Troubleshooting', 'troubleshooting'], ['Supported formats', 'formats'],
    ['File limits', 'limits'], ['What it can’t do yet', 'limitations']
  ]),
  group('Your privacy', [['Privacy and storage', 'privacy']]),
  group('Building or managing software?', [['Go to the technical pages', 'developers']])
]
const technicalPages = [
  group('Developers and IT', [
    ['Overview', 'developers'], ['Developer Tools and email', 'developer-tools'], ['Command line', 'cli'],
    ['Security model', 'security']
  ]),
  group('Technical reference', [
    ['Diagram syntax', 'diagrams'], ['Text recognition tests', 'recognition'], ['Optional models', 'models'],
    ['Limits in the code', 'limits-reference'], ['Gaps and platforms', 'limitations-reference']
  ]),
  group('How it is built', [['Architecture', 'architecture'], ['Performance', 'performance'], ['Benchmarks', 'benchmarks']]),
  group('Looking for everyday help?', [['Go to the user manual', 'help']])
]

export default defineConfig({
  title: 'QuireHut',
  description: 'Learn to edit PDFs, work with images and data, capture a screen and publish Markdown on your computer.',
  base: '/QuireHut/',
  router: { prefetchLinks: false },
  lang: 'en',
  vite: { plugins: [searchAccessibility], resolve: { alias: [searchBox] } },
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
      // Give the main sections a heading banner without changing how the guides read on GitHub.
      md.core.ruler.push('page-head', state => {
        const name = state.env.relativePath?.replace(/\.md$/, '')
        const banner = ['help', 'tools', 'developers', 'privacy', 'start'].includes(name)
        if (!banner && !technical.includes(name)) return
        const start = state.tokens.findIndex(token => token.type === 'heading_open' && token.tag === 'h1')
        if (start < 0) return
        let end = start + 3
        if (state.tokens[end]?.type === 'paragraph_open') end += 3
        const block = content => Object.assign(new state.Token('html_block', '', 0), { content })
        if (!banner) return void state.tokens.splice(start + 3, 0, block('<TechnicalNote />\n'))
        state.tokens.splice(end, 0, block('</div>\n<PageCards />\n'))
        state.tokens.splice(start, 0, block('<div class="q-head">\n<PageKicker />\n'))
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
    // The main navigation is theme/NavMenu.vue.
    sidebar: {
      ...Object.fromEntries(technical.map(name => ['/' + name, technicalPages])),
      '/': everydayPages
    },
    outline: { level: [2,3], label: 'On this page' },
    // Everyday guides come first. The page receives this function as text, so it holds the names itself.
    search: {
      provider: 'local',
      options: {
        miniSearch: {
          // The text is kept to show the words around a result.
          options: { storeFields: ['title', 'titles', 'text'] },
          searchOptions: {
            fuzzy: 0.2,
            prefix: true,
            boost: { title: 4, text: 2, titles: 1 },
            boostDocument: new Function('id', `return /\\/(${technical.join('|')})\\.html/.test(id) ? 0.5 : 1`)
          }
        }
      }
    },
    socialLinks: [{ icon: 'github', link: repo }],
    editLink: { pattern: repo + '/edit/main/docs/:path', text: 'Suggest an edit on GitHub' }
  }
})
