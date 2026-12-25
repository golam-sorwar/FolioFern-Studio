// Check the rendered URLs, including anchors and the /QuireHut/ project prefix.
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { everyday, technical } from './audience.mjs'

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

// Compare crawlable HTML with the actual sitemap, independently of the generator.
const sitemap = readFileSync(join(dist, 'sitemap.xml'), 'utf8')
const urls = [...sitemap.matchAll(/<loc>([^<]+)<\/loc>/g)].map(match => match[1])
const titles = new Set()
const descriptions = new Set()
for (const [file, html] of pages) {
  const head = html.split('</head>')[0]
  if (file === '404.html') {
    if (!head.includes('name="robots" content="noindex"')) throw new Error('Indexable error page')
    continue
  }
  const url = new URL(file === 'index.html' ? '' : file, root).href
  const title = head.match(/<title>(.+?)<\/title>/)?.[1]
  const description = head.match(/<meta name="description" content="(.+?)">/)?.[1]
  if (!title || !description || titles.has(title) || descriptions.has(description)) {
    throw new Error('Missing or repeated title or description in ' + file)
  }
  titles.add(title)
  descriptions.add(description)
  if (!urls.includes(url) || head.includes('noindex') ||
      !head.includes('rel="canonical" href="' + url + '"') ||
      !head.includes('property="og:url" content="' + url + '"') ||
      !head.includes('property="og:title" content="' + title + '"') ||
      !head.includes('property="og:description" content="' + description + '"') ||
      !head.includes('property="og:image" content="' + root + 'preview.jpg"') ||
      !files.has('preview.jpg')) {
    throw new Error('Invalid sitemap or sharing metadata for ' + file)
  }
  if (html.match(/<h1[ >]/g)?.length !== 1) throw new Error('Expected one main heading in ' + file)
}
if (urls.length !== titles.size) throw new Error('Unexpected or repeated sitemap URL')

const app = JSON.parse(pages.get('index.html').match(/<script type="application\/ld\+json">(.+?)<\/script>/)?.[1])
if (app['@type'] !== 'SoftwareApplication' || app.name !== 'QuireHut' ||
    app.url !== root.href || app.downloadUrl !== root + 'start.html' || app.offers.price !== 0) {
  throw new Error('Invalid application details on the home page')
}

for (const name of [
  'QuireHut-windows-x64-setup.exe', 'QuireHut-macos-apple-silicon.dmg',
  'QuireHut-macos-intel.dmg', 'QuireHut-linux-x64.deb', 'QuireHut-linux-x64.AppImage', 'SHA256SUMS.txt'
]) {
  const link = 'https://github.com/golam-sorwar/QuireHut/releases/latest/download/' + name
  if (!pages.get('start.html').includes('href="' + link + '"')) throw new Error('Missing download for ' + name)
}
console.log('Verified', urls.length, 'sitemap entries, page metadata, application details and download links')

// People who only want to work with a file should never meet the inside of the application.
const inside = /\b(crates|apps)\/|\bcargo\b|quirehut-cli|\bSMTP\b|\bAPI\b|\bloopback\b|\b[MG]iB\b|127\.0\.0\.1|\bworker\b|\bnode scripts\b|\bcodecs?\b|\bSQLite\b/
for (const name of everyday) {
  readFileSync(name + '.md', 'utf8').split('\n').forEach((line, i) => {
    // The address of a link is not prose.
    const found = line.replace(/\]\([^)]*\)/g, ']').match(inside)
    if (found) {
      throw new Error(name + '.md:' + (i + 1) + ' says “' + found[0] + '”. Move technical details to a technical page (see audience.mjs)')
    }
  })
}
for (const file of pages.keys()) {
  const name = file.replace('.html', '')
  if (name !== '404' && everyday.includes(name) === technical.includes(name)) throw new Error('Choose the readers of ' + file + ' in audience.mjs')
}
console.log('Verified plain words on', everyday.length, 'everyday pages, apart from', technical.length, 'technical pages')
