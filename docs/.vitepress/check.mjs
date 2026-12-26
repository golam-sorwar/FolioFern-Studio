// Check the rendered URLs, including anchors. The site is at the top of its own domain.
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import MiniSearch from 'minisearch'
import config from './config.mjs'
import { everyday, technical } from './audience.mjs'
import { plain, preferTool } from './theme/search.js'

const dist = '.vitepress/dist'
const files = new Set(readdirSync(dist, { recursive: true }).map(name => name.replaceAll('\\', '/')))
const pages = new Map([...files].filter(f => f.endsWith('.html')).map(f => [f, readFileSync(join(dist, f), 'utf8')]))
const root = new URL('https://quirehut.golamsorwar.com/')
let checked = 0
for (const [file, html] of pages) {
  if (!/<html\b[^>]* lang="en"/.test(html)) throw new Error('Missing page language in ' + file)
  for (const [img] of html.matchAll(/<img\b[^>]*>/g)) {
    // Vue emits a bare alt attribute for decorative images.
    if (!/\salt(?:=|\s|>)/.test(img)) throw new Error('Missing image alternative in ' + file)
  }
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

// Keep the guide, its shortcuts and older bookmarks aligned with the desktop picker.
const catalogue = readFileSync('../apps/desktop/src/lib/devtools.ts', 'utf8').match(/export const DEV_TOOLS\b.*?\n\];/s)?.[0] ?? ''
const tools = [...catalogue.matchAll(/^\s+title: ['"]([^'"]+)['"]/gm)].map(([, title]) => title)
const guide = pages.get('developer-tools.html')
const cards = guide.match(/<ul [^>]*id="other-tools"[^>]*>(.*?)<\/ul>/s)?.[1] ?? ''
const shortcuts = [...cards.matchAll(/<a href="#([^"]+)"[^>]*>.*?<strong>([^<]+)<\/strong>/gs)]
const headings = [...guide.matchAll(/<h2 id="([^"]+)"[^>]*>(.*?)<\/h2>/gs)]
if (!tools.length || shortcuts.length !== tools.length || headings.length !== tools.length) {
  throw new Error('Expected one shortcut and heading per Developer Tool')
}
// A section with no introductory text may be missing from the built search index.
const chunk = [...files].find(file => /\/@localSearchIndexroot\.[^/]+\.js$/.test(file))
if (!chunk) throw new Error('Missing local search index')
const { options, searchOptions } = config.themeConfig.search.options.miniSearch
const index = MiniSearch.loadJSON((await import('./dist/' + chunk)).default, {
  fields: ['title', 'titles', 'text'], ...options, searchOptions
})
const tasks = {
  'json-studio': ['Structured Data', 'Code from JSON'],
  'text-encoding': ['Base64', 'Pipeline', 'Windows-1252', 'UTF-16', 'ISO-8859-1'],
  'dev-utilities': ['UUID', 'Cron'],
  'logs-env-compare': ['.env', 'Log Filter', 'large logs'],
  'har-jwt-inspector': ['JWT Decoder', 'HAR'],
  'design-web-helpers': ['HTML Preview', 'CSS Units'],
  'qr-barcodes': ['Check image', 'EAN-13', 'Code 128', 'QR code', 'Barcode', 'printable PDF labels']
}
for (const [i, title] of tools.entries()) {
  const [, id, label] = shortcuts[i]
  if (title !== plain(label) || id !== headings[i][1] || title !== plain(headings[i][2])) {
    throw new Error('Check the shortcut and heading for ' + title)
  }
  const target = '/developer-tools.html#' + id
  for (const query of [title, ...(tasks[id] ?? [])]) {
    let hits = index.search(query, { combineWith: 'AND' })
    if (!hits.length) hits = index.search(query)
    if (preferTool(hits, query)[0]?.id !== target) throw new Error('Check search for ' + query)
  }
}
for (const id of ['developer-tools-and-email-sandbox', 'email-sandbox', 'test-emails-locally']) {
  if (!guide.includes('id="' + id + '"')) throw new Error('Missing Developer Tools bookmark #' + id)
}
console.log('Verified guides and shortcuts for', tools.length, 'Developer Tools')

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

const releaseAssets = JSON.parse(readFileSync('.vitepress/release-assets.json', 'utf8'))
const expectedAssets = [
  'QuireHut-windows-x64-setup.exe',
  'QuireHut-macos-apple-silicon.dmg',
  'QuireHut-macos-intel.dmg',
  'QuireHut-linux-x64.deb',
  'QuireHut-linux-x64.AppImage',
  'QuireHut-linux-x64-setup.tar.gz'
]
if (!/^v\d+\.\d+\.\d+$/.test(releaseAssets.tag) || releaseAssets.tag !== 'v' + releaseAssets.version ||
    !/^\d{4}-\d{2}-\d{2}$/.test(releaseAssets.publishedAt)) {
  throw new Error('Invalid version or date in release-assets.json')
}
for (const name of expectedAssets) {
  const asset = releaseAssets.assets?.[name]
  if (!asset || asset.filename !== name || !Number.isSafeInteger(asset.bytes) || asset.bytes <= 0) {
    throw new Error('Invalid release asset entry for ' + name)
  }
  const expectedSize = Math.max(1, Math.round(asset.bytes / 1_000_000)) + ' MB'
  if (asset.size !== expectedSize) {
    throw new Error('Expected ' + name + ' size ' + expectedSize + ', got ' + asset.size)
  }
}

const app = JSON.parse(pages.get('index.html').match(/<script type="application\/ld\+json">(.+?)<\/script>/)?.[1])
if (app['@type'] !== 'SoftwareApplication' || app.name !== 'QuireHut' ||
    app.url !== root.href || app.downloadUrl !== root + 'start.html' || app.offers.price !== 0 ||
    app.operatingSystem !== 'Windows, macOS, Linux' || app.softwareVersion !== releaseAssets.version) {
  throw new Error('Invalid application details on the home page')
}

const startHtml = pages.get('start.html')
const releases = 'https://github.com/golam-sorwar/QuireHut/releases/'
if (releaseAssets.releaseUrl !== releases + 'tag/' + releaseAssets.tag ||
    releaseAssets.latestUrl !== releases + 'latest' ||
    releaseAssets.checksumsUrl !== releases + 'latest/download/SHA256SUMS.txt' ||
    !startHtml.includes('href="' + releaseAssets.releaseUrl + '"') ||
    !startHtml.includes('href="' + releaseAssets.checksumsUrl + '"') ||
    !startHtml.includes('>' + releaseAssets.tag + '</span>') ||
    !startHtml.includes('Published ' + releaseAssets.publishedAt)) {
  throw new Error('The download page and release metadata disagree')
}
const anchors = [...startHtml.matchAll(/<a\s([^>]+)>(.*?)<\/a>/gs)]
const labels = new Set()
for (const name of expectedAssets) {
  const link = releases + 'latest/download/' + name
  const entries = anchors.filter(([, attributes]) => attributes.includes('href="' + link + '"'))
  if (entries.length !== 1) throw new Error('Expected one download for ' + name)
  const [, attributes, body] = entries[0]
  const label = plain(attributes.match(/\baria-label="([^"]+)"/)?.[1])
  const text = plain(body.replace(/<[^>]+>/g, ' '))
  const size = releaseAssets.assets[name].size
  const spoken = label.replace('(' + size + ')', size)
  if (!text.startsWith('Download ') || !text.endsWith(' ' + size) || !spoken.startsWith(text) ||
      labels.has(label) || /(?:^|\s)(?:aria-hidden="true"|tabindex="-1")/.test(attributes)) {
    throw new Error('Check the accessible name, size and keyboard access for ' + name)
  }
  labels.add(label)
}
if (!startHtml.includes('download-safety.html')) throw new Error('Missing download-safety.html link on start.html')

const safetyHtml = pages.get('download-safety.html')
if (!safetyHtml) throw new Error('Missing download-safety.html')
for (const secret of [
  'APPLE_CERTIFICATE', 'TAURI_SIGNING_PRIVATE_KEY', 'APPLE_PASSWORD',
  'APPLE_ID', 'APPLE_TEAM_ID', 'APPLE_CERTIFICATE_PASSWORD'
]) {
  if (safetyHtml.includes(secret)) throw new Error('Secret name leaked on download-safety.html: ' + secret)
}
const publicEmail = 'info@golamsorwar.com'
const publicMailto = 'mailto:' + publicEmail
for (const name of ['start.html', 'download-safety.html', 'troubleshooting.html', 'index.html']) {
  const html = pages.get(name)
  if (!html || !html.includes(publicEmail) || !html.includes('href="' + publicMailto + '"')) {
    throw new Error('Missing public support email link on ' + name)
  }
}
for (const [file, html] of pages) {
  for (const [found] of html.matchAll(/mailto:[^"'\s<>)]+/gi)) {
    if (found.toLowerCase() !== publicMailto) {
      throw new Error('Unexpected mailto link in ' + file + ': ' + found)
    }
  }
}
console.log('Verified', urls.length, 'sitemap entries, page metadata, application details, release assets, download links, safety page and support email links')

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
