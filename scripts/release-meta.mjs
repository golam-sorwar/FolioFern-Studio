#!/usr/bin/env node
// Refreshes docs/.vitepress/release-assets.json from local release files or GitHub release JSON.
import { readFileSync, statSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const REPO = 'https://github.com/golam-sorwar/QuireHut'
const REQUIRED = [
  'QuireHut-windows-x64-setup.exe',
  'QuireHut-macos-apple-silicon.dmg',
  'QuireHut-macos-intel.dmg',
  'QuireHut-linux-x64.deb',
  'QuireHut-linux-x64.AppImage',
  'QuireHut-linux-x64-setup.tar.gz'
]
const DEFAULT_OUT = join(dirname(fileURLToPath(import.meta.url)), '..', 'docs', '.vitepress', 'release-assets.json')

function fail(message) {
  console.error(message)
  process.exit(1)
}

function parseArgs(argv) {
  const opts = { out: DEFAULT_OUT }
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]
    const next = () => {
      if (i + 1 >= argv.length) fail(`Missing value for ${arg}`)
      return argv[++i]
    }
    if (arg === '--dir') opts.dir = next()
    else if (arg === '--version') opts.version = next()
    else if (arg === '--published') opts.published = next()
    else if (arg === '--gh-json') opts.ghJson = next()
    else if (arg === '--out') opts.out = next()
    else if (arg === '--help' || arg === '-h') {
      console.log('Usage:\n  node scripts/release-meta.mjs --dir <folder> --version X.Y.Z [--published YYYY-MM-DD] [--out <file>]\n  node scripts/release-meta.mjs --gh-json <file|-> [--out <file>]')
      process.exit(0)
    } else {
      fail(`Unknown argument: ${arg}`)
    }
  }
  return opts
}

function normalizeVersion(raw) {
  const version = String(raw || '').trim().replace(/^v/, '')
  if (!/^\d+\.\d+\.\d+$/.test(version)) fail(`Expected semantic version X.Y.Z, got "${raw}"`)
  return version
}

function validateDate(raw, { allowTimestamp = false } = {}) {
  const input = String(raw || '').trim()
  const match = allowTimestamp
    ? input.match(/^(\d{4}-\d{2}-\d{2})(?:T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2}))?$/)
    : input.match(/^(\d{4}-\d{2}-\d{2})$/)
  if (!match) fail(`Expected date YYYY-MM-DD, got "${raw}"`)
  if (input.includes('T') && !Number.isFinite(Date.parse(input))) {
    fail(`Invalid release timestamp "${raw}"`)
  }
  const date = match[1]
  const parsed = new Date(`${date}T00:00:00Z`)
  if (Number.isNaN(parsed.getTime()) || parsed.toISOString().slice(0, 10) !== date) {
    fail(`Invalid calendar date "${raw}"`)
  }
  return date
}

function formatMB(bytes) {
  if (!Number.isSafeInteger(bytes) || bytes <= 0) {
    fail(`Expected positive integer byte count, got ${bytes}`)
  }
  return `${Math.max(1, Math.round(bytes / 1_000_000))} MB`
}

function buildAssets(sizeByName) {
  const assets = {}
  for (const filename of REQUIRED) {
    if (!Object.hasOwn(sizeByName, filename)) {
      fail(`Missing required release asset: ${filename}`)
    }
    const bytes = sizeByName[filename]
    assets[filename] = { filename, bytes, size: formatMB(bytes) }
  }
  return assets
}

function fromDir(dir, rawVersion, rawPublished) {
  if (!rawVersion) fail('--dir requires --version X.Y.Z')
  const version = normalizeVersion(rawVersion)
  const publishedAt = validateDate(rawPublished || new Date().toISOString().slice(0, 10))
  const sizeByName = {}
  for (const filename of REQUIRED) {
    const filePath = join(dir, filename)
    let stat
    try {
      stat = statSync(filePath)
    } catch {
      fail(`Could not read ${filePath}`)
    }
    if (!stat.isFile()) fail(`Not a regular file: ${filePath}`)
    sizeByName[filename] = stat.size
  }
  return { version, publishedAt, assets: buildAssets(sizeByName) }
}

function fromGhJson(source, rawVersion, rawPublished) {
  const text = source === '-' ? readFileSync(0, 'utf8') : readFileSync(source, 'utf8')
  let data
  try {
    data = JSON.parse(text)
  } catch (err) {
    fail(`Invalid JSON in ${source}: ${err.message}`)
  }
  const version = normalizeVersion(rawVersion || data.tag_name)
  const publishedAt = rawPublished
    ? validateDate(rawPublished)
    : validateDate(data.published_at || data.created_at, { allowTimestamp: true })
  if (!Array.isArray(data.assets)) fail('GitHub release JSON must contain an assets array')
  const sizeByName = {}
  for (const item of data.assets) {
    if (item && typeof item.name === 'string') sizeByName[item.name] = item.size
  }
  return { version, publishedAt, assets: buildAssets(sizeByName) }
}

const opts = parseArgs(process.argv.slice(2))
if (Boolean(opts.dir) === Boolean(opts.ghJson)) {
  fail('Choose exactly one of --dir <folder> or --gh-json <file|->')
}

const { version, publishedAt, assets } = opts.dir
  ? fromDir(opts.dir, opts.version, opts.published)
  : fromGhJson(opts.ghJson, opts.version, opts.published)
const tag = `v${version}`
const output = {
  tag,
  version,
  publishedAt,
  releaseUrl: `${REPO}/releases/tag/${tag}`,
  latestUrl: `${REPO}/releases/latest`,
  checksumsUrl: `${REPO}/releases/latest/download/SHA256SUMS.txt`,
  assets
}

writeFileSync(opts.out, JSON.stringify(output, null, 2) + '\n', 'utf8')
console.log(`Wrote ${opts.out} for ${tag} (${REQUIRED.length} assets, published ${publishedAt})`)
