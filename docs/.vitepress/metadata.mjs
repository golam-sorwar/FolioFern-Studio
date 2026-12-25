import { readFileSync } from 'node:fs'

export const site = 'https://quirehut.golamsorwar.com/'
export const repo = 'https://github.com/golam-sorwar/QuireHut'
export const guides = ['help', 'tools', 'developers', 'developer-tools', 'privacy', 'start']
const releaseAssets = JSON.parse(readFileSync(new URL('./release-assets.json', import.meta.url), 'utf8'))

const descriptions = {
  index: 'Edit PDFs, compress images, publish Markdown and compare spreadsheets offline. Download QuireHut free for Windows, macOS or Linux. No account needed.',
  start: 'Download the latest QuireHut installer for Windows, Apple silicon or Intel Macs, Ubuntu, Debian or AppImage. Verify the checksum, install and update.',
  'download-safety': 'Understand Windows SmartScreen and macOS Gatekeeper warnings, check the official source and SHA256 checksum, and know when to stop.',
  tools: 'Compress a PDF to 500 KB, fill and sign forms, resize photos, make scans searchable and compare spreadsheets offline with step-by-step guides.',
  help: 'Find QuireHut settings for editing PDFs, image compression, Markdown Studio, Data Studio, screen capture, video conversion and batch jobs.',
  shortcuts: 'Use keyboard shortcuts to open files, find tools, edit documents and check for updates on Windows, Linux and macOS.',
  troubleshooting: 'Resolve installer warnings, old app versions, Linux package problems, missing recording audio and unsupported files in QuireHut.',
  cli: 'Run QuireHut from the command line to compress PDFs, resize images, export Markdown, recognise text and automate local file processing.',
  formats: 'Check which document, image, video and audio formats QuireHut reads and writes, and what can change during conversion.',
  diagrams: 'Write diagrams, charts and maps in Markdown, check supported syntax and preview what QuireHut can draw in a PDF.',
  recognition: 'Review local text recognition language coverage, test methods and accuracy limits before creating searchable PDFs.',
  models: 'Prepare and install optional local translation and image models for QuireHut, including offline setup and storage requirements.',
  limits: 'See how large your files, PDFs, pictures and spreadsheets can be in QuireHut, and what to do when you need more.',
  'limits-reference': 'Find each QuireHut limit with its kind, its source file and the constant that sets it.',
  'developer-tools': 'Use JSON Studio, encode text, test regular expressions, compare logs and settings, inspect HAR and JWT, preview HTML, capture test mail and make barcodes.',
  limitations: 'Check what QuireHut can’t do yet with PDFs, pictures, scans, video and spreadsheets, and what to do instead.',
  'limitations-reference': 'Read the technical gaps in QuireHut by area and platform, including video encoders and what was not verified.',
  privacy: 'Learn what QuireHut saves on your computer, how to control history and recovery, and when optional update checks contact GitHub.',
  security: 'Understand file handling, worker isolation, signed updates and platform differences. Find the private security reporting channel.',
  developers: 'Start a local SMTP test with Email Sandbox, explore the open-source code, build QuireHut and contribute fixes or guides.',
  architecture: 'Follow a file through the Vue interface, broker, local workers and export layer, and see the engines behind QuireHut.',
  performance: 'Read measured startup times, memory use and processing results for QuireHut with the hardware and test conditions.',
  benchmarks: 'Inspect local engine checks for PDF compression, editing and conversion with synthetic documents and independent readers.'
}

const titles = {
  start: 'Download and install for Windows, Mac and Linux',
  'download-safety': 'Download safety and installer warnings',
  tools: 'Step-by-step guides for PDFs, images, data and media',
  help: 'User manual',
  developers: 'Developer tools and contributions',
  limits: 'File limits',
  limitations: 'What QuireHut can’t do yet',
  formats: 'Supported file formats',
  cli: 'Command line reference'
}

// Page data keeps the head in sync on both direct visits and client-side navigation.
export function metadata(page) {
  const name = page.relativePath.replace(/\.md$/, '')
  const home = name === 'index'
  const url = new URL(home ? '' : name + '.html', site).href
  const title = titles[name] || page.title
  const description = descriptions[name] || page.description
  const preview = new URL('preview.jpg', site).href
  const head = [
    ...(page.frontmatter.head || []),
    ['link', { rel: 'canonical', href: url }],
    ['meta', { property: 'og:site_name', content: 'QuireHut' }],
    ['meta', { property: 'og:type', content: home ? 'website' : 'article' }],
    ['meta', { property: 'og:url', content: url }],
    ['meta', { property: 'og:title', content: home ? title : title + ' | QuireHut' }],
    ['meta', { property: 'og:description', content: description }],
    ['meta', { property: 'og:image', content: preview }],
    ['meta', { property: 'og:image:alt', content: 'QuireHut desktop file tools with the PDF editor open' }],
    ['meta', { name: 'twitter:card', content: 'summary_large_image' }]
  ]
  if (home) {
    head.push(['script', { type: 'application/ld+json' }, JSON.stringify({
      '@context': 'https://schema.org',
      '@type': 'SoftwareApplication',
      name: 'QuireHut',
      url,
      description,
      image: preview,
      applicationCategory: 'UtilitiesApplication',
      operatingSystem: 'Windows, macOS, Linux',
      softwareVersion: releaseAssets.version,
      isAccessibleForFree: true,
      license: repo + '/blob/main/LICENSE',
      downloadUrl: new URL('start.html', site).href,
      offers: { '@type': 'Offer', price: 0, priceCurrency: 'USD' }
    })])
  }
  const pageClass = guides.includes(name) ? 'q-guide' : page.frontmatter.pageClass
  return { title, description, frontmatter: { ...page.frontmatter, head, pageClass } }
}
