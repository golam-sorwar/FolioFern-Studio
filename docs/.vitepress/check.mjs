// Check the rendered URLs, including anchors and the /QuireHut/ project prefix.
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'

const dist = '.vitepress/dist'
const files = new Set(readdirSync(dist, { recursive: true }).map(name => name.replaceAll('\\', '/')))
const pages = new Map([...files].filter(f => f.endsWith('.html')).map(f => [f, readFileSync(join(dist, f), 'utf8')]))
const root = new URL('https://golam-sorwar.github.io/QuireHut/')
let checked = 0
for (const [file, html] of pages) {
  for (const [, path] of html.matchAll(/(?:href|src)="([^"]+)"/g)) {
    const url = new URL(path, new URL(file, root))
    if (url.origin !== root.origin) continue
    const name = decodeURIComponent(url.pathname.slice(root.pathname.length)) || 'index.html'
    const id = decodeURIComponent(url.hash.slice(1))
    if (!url.pathname.startsWith(root.pathname) || !files.has(name) ||
        (id && !pages.get(name)?.includes('id="' + id + '"'))) {
      throw new Error('Unresolved link in ' + file + ' to ' + path)
    }
    checked++
  }
}
console.log('Verified', checked, 'internal links and assets on', pages.size, 'pages')
