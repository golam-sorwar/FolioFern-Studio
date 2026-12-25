// What the search window shows, without markup.
import { developerTools, sections } from './nav.js'

const more = {
  start: ['download', 'Download and install'],
  'download-safety': ['shield', 'Download safety'],
  tools: ['pen', 'Tool guides'],
  recognition: ['scan', 'Text recognition tests'],
  models: ['layers', 'Optional models'],
  'limitations-reference': ['help', 'Gaps and platforms'],
  benchmarks: ['gauge', 'Benchmarks']
}
const pages = Object.fromEntries(sections.flatMap(section => section.items).filter(([, , , link]) => !link.includes('#')).map(([icon, name, , link]) => [link.slice(1), [icon, name]]))
Object.assign(pages, more, { developers: ['code', 'Developers'] })

// The index holds text taken from the finished page, where these are still written as code.
const written = { amp: '&', lt: '<', gt: '>', quot: '"', nbsp: ' ' }
export const plain = text => (text ?? '')
  .replace(/<[^>]*>/g, '')
  .replace(/&(?:#(\d+)|#x([\da-f]+)|(\w+));/gi, (all, ten, hex, name) => ten || hex ? String.fromCodePoint(ten ? +ten : parseInt(hex, 16)) : written[name] ?? all)
  .replace(/[\u200b\s]+/g, ' ').trim()

// A named tool should open its instructions before secondary mentions in formats and limits.
const toolNames = new Map(developerTools.map(([, title, , hash]) => [title.toLowerCase(), hash]))
toolNames.set('developer tools', '#developer-tools-and-email-sandbox')
toolNames.set('code from json', '#json-studio')
toolNames.set('structured data', '#json-studio')
toolNames.set('qr code', '#qr-barcodes')
toolNames.set('barcode', '#qr-barcodes')
for (const [section, terms] of Object.entries({
  'text-encoding': ['base64', 'unicode', 'url', 'html entities', 'pipeline', 'windows-1252', 'utf-16', 'iso-8859-1'],
  'dev-utilities': ['regex', 'uuid', 'unix time', 'timestamp', 'cron'],
  'logs-env-compare': ['log filter', '.env', 'compare settings', 'large logs'],
  'har-jwt-inspector': ['har', 'har inspector', 'jwt', 'jwt decoder'],
  'design-web-helpers': ['html preview', 'css units', 'gradient', 'wcag contrast'],
  'qr-barcodes': ['ean-13', 'code 128', 'check image', 'printable pdf labels']
})) {
  for (const term of terms) toolNames.set(term, '#' + section)
}

export function preferTool(hits, query) {
  const hash = toolNames.get(query.toLowerCase())
  if (!hash) return hits
  const id = '/developer-tools.html' + hash
  const target = hits.find(hit => hit.id === id)
  return target ? [target, ...hits.filter(hit => hit !== target)] : hits
}

/** The best results, collected under the page they are on. The page with the best result is first. */
export function groups(hits, technical, most = 16, each = 5) {
  const byPage = new Map()
  let left = most
  for (const hit of hits) {
    const page = hit.id.replace(/[#?].*$/, '').replace(/^.*\//, '').replace(/\.html$/, '')
    const [icon, name] = pages[page] ?? ['book', plain(hit.titles[0] ?? hit.title)]
    const group = byPage.get(page) ?? { page, icon, name, technical: technical.includes(page), rows: [] }
    // The top of a long page is no help when the right part of it is listed.
    if (group.rows.length === each || (group.rows.length && !hit.titles.length && !found(hit.title, hit.terms))) continue
    group.rows.push({ id: hit.id, title: plain(hit.title), text: plain(hit.text), terms: hit.terms })
    byPage.set(page, group)
    if (!--left) break
  }
  return [...byPage.values()]
}

const start = terms => new RegExp(`(?<![\\p{L}\\p{N}])(?:${[...terms].sort((a, b) => b.length - a.length).map(term => term.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|')})`, 'giu')

const found = (text, terms) => terms.length > 0 && start(terms).test(text)

/** A few words around the first place that was found. */
export function excerpt(text, terms, before = 40, length = 200) {
  const at = terms.length ? text.search(start(terms)) : 0
  if (at <= before) return text.slice(0, length)
  const from = text.indexOf(' ', at - before) + 1
  return '… ' + text.slice(Math.min(from, at), from + length)
}

/** The text in parts, so that what was found can be marked without writing HTML. */
export function pieces(text, terms) {
  if (!terms.length) return [{ text }]
  const parts = []
  let done = 0
  for (const { 0: word, index } of text.matchAll(start(terms))) {
    if (index > done) parts.push({ text: text.slice(done, index) })
    parts.push({ text: word, hit: true })
    done = index + word.length
  }
  if (done < text.length) parts.push({ text: text.slice(done) })
  return parts
}
