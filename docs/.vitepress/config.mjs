import { defineConfig } from 'vitepress'

const repo = 'https://github.com/golam-sorwar/QuireHut'
const group = (text, pages) => ({
  text,
  items: pages.map(([text, path]) => ({ text, link: '/' + path }))
})

export default defineConfig({
  title: 'QuireHut',
  description: 'Learn to edit PDFs, work with images and data, capture a screen and publish Markdown on your computer.',
  base: '/QuireHut/',
  lang: 'en',
  head: [['link', { rel: 'icon', href: '/QuireHut/quirehut.png' }]],
  srcExclude: ['release-notes.md', 'signing.md', 'specification-notes.md'],
  // Render repository Markdown as text and code, including examples of template syntax.
  markdown: {
    config(md) {
      md.options.html = false
      const highlight = md.options.highlight
      md.options.highlight = (code, lang, attrs) =>
        highlight(code, ['dot', 'plantuml', 'chart', 'map', 'geojson', 'topojson'].includes(lang) ? 'txt' : lang, attrs)
    }
  },
  themeConfig: {
    logo: '/quirehut.png',
    nav: [
      { text: 'Guide', link: '/start' },
      { text: 'Tools', link: '/tools' },
      { text: 'Developers', link: '/developers' },
      { text: 'Privacy', link: '/privacy' },
      { text: 'Download', link: repo + '/releases/latest' }
    ],
    sidebar: [
      group('Get started', [
        ['Install and update', 'start'], ['Tool guides', 'tools'], ['User manual', 'help'],
        ['Shortcuts', 'shortcuts'], ['Troubleshooting', 'troubleshooting']
      ]),
      group('Reference', [
        ['Command line', 'cli'], ['Supported formats', 'formats'], ['Diagrams and charts', 'diagrams'],
        ['Text recognition', 'recognition'], ['Optional models', 'models'], ['File limits', 'limits'],
        ['Known limitations', 'limitations']
      ]),
      group('Trust', [['Privacy and storage', 'privacy'], ['Security', 'security']]),
      group('For developers', [
        ['Contribute', 'developers'], ['Architecture', 'architecture'],
        ['Performance', 'performance'], ['Benchmarks', 'benchmarks']
      ])
    ],
    outline: { level: [2,3], label: 'On this page' },
    search: { provider: 'local' },
    socialLinks: [{ icon: 'github', link: repo }],
    editLink: { pattern: repo + '/edit/main/docs/:path', text: 'Suggest an edit on GitHub' },
    footer: { message: 'Released under the Apache 2.0 licence', copyright: '© 2026 QuireHut' }
  }
})
