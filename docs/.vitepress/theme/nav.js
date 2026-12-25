import { technical } from '../audience.mjs'

// One description of the site's main sections, shared by the desktop menu and the small-screen menu.
export const sections = [
  {
    id: 'manual',
    text: 'Manual',
    link: '/help',
    summary: 'How every tool works, setting by setting.',
    pages: ['help', 'shortcuts', 'troubleshooting', 'formats', 'limits', 'limitations'],
    items: [
      ['book', 'User manual', 'Start here and look up any setting', '/help'],
      ['keys', 'Shortcuts', 'Work faster from the keyboard', '/shortcuts'],
      ['help', 'Troubleshooting', 'Fix installer and file problems', '/troubleshooting'],
      ['layers', 'Supported formats', 'What can be read and written', '/formats'],
      ['gauge', 'File limits', 'How large your files can be', '/limits'],
      ['shield', 'What it can’t do yet', 'Check before an important task', '/limitations']
    ]
  },
  {
    id: 'tools',
    text: 'Tools',
    link: '/tools',
    summary: 'Step-by-step guides for everyday tasks.',
    pages: ['tools'],
    items: [
      ['pdf', 'PDFs and forms', 'Compress, sign, merge and extract', '/tools#pdfs-and-forms'],
      ['image', 'Pictures', 'Resize, crop and compress', '/tools#pictures-and-scans'],
      ['scan', 'Scans', 'Find words in scanned pages', '/tools#make-a-scan-searchable'],
      ['text', 'Markdown Studio', 'Write reports and export to PDF', '/tools#markdown-studio'],
      ['table', 'Data Studio', 'Compare spreadsheets row by row', '/tools#data-studio'],
      ['media', 'Video and audio', 'Cut, convert and extract sound', '/tools#convert-video-or-extract-audio'],
      ['image', 'Capture and record', 'Screenshots and recordings', '/tools#capture-and-media'],
      ['layers', 'Files and automation', 'Batch jobs and saved recipes', '/tools#files-and-automation']
    ]
  },
  {
    id: 'developers',
    text: 'Developers',
    link: '/developers',
    summary: 'The technical pages: test, automate, inspect and contribute.',
    pages: technical,
    items: [
      ['code', 'Overview', 'Developer tools and contributions', '/developers'],
      ['layers', 'Developer Tools', 'Browse all the desktop utilities', '/developer-tools'],
      ['code', 'JSON Studio', 'Validate, compare and generate code', '/developer-tools#json-studio'],
      ['mail', 'Email Sandbox', 'Catch test mail on your machine', '/developer-tools#test-emails-locally'],
      ['terminal', 'Command line', 'Script files with quirehut-cli', '/cli'],
      ['layers', 'Architecture', 'Follow a file through the app', '/architecture'],
      ['shield', 'Security model', 'Safeguards and their limits', '/security'],
      ['text', 'Diagram syntax', 'What Markdown can draw', '/diagrams'],
      ['table', 'Limits in the code', 'Each limit and its source', '/limits-reference'],
      ['gauge', 'Performance', 'Measured speed and memory', '/performance']
    ]
  },
  {
    id: 'privacy',
    text: 'Privacy',
    link: '/privacy',
    summary: 'What stays local, and what you control.',
    pages: ['privacy'],
    items: [
      ['lock', 'Privacy and storage', 'What is saved on your computer', '/privacy'],
      ['disk', 'What remains on disk', 'History, recovery and exports', '/privacy#what-can-remain-on-disk'],
      ['globe', 'Network access', 'The only times you connect', '/privacy#network-access'],
      ['share', 'Share safely', 'Remove private details first', '/privacy#share-a-file-safely']
    ]
  }
]

export const href = link => link.replace(/^(\/[^#]*)/, '$1.html')

// The tool picker and exact-name searches use the same destinations.
export const developerTools = [
  ['code', 'JSON Studio', 'Explore, compare and generate code', '#json-studio'],
  ['text', 'Text & Encoding', 'Convert text and clean up lists', '#text-encoding'],
  ['terminal', 'Dev Utilities', 'Regex, UUIDs, Unix time and cron', '#dev-utilities'],
  ['search', 'Logs & .env Compare', 'Search large logs and compare settings', '#logs-env-compare'],
  ['shield', 'HAR & JWT Inspector', 'Read requests and token claims', '#har-jwt-inspector'],
  ['pen', 'Design & Web Helpers', 'Preview HTML and check contrast', '#design-web-helpers'],
  ['mail', 'Email Sandbox', 'Capture mail and test retries', '#email-sandbox'],
  ['scan', 'QR & Barcodes', 'Create codes and print PDF labels', '#qr-barcodes']
]
