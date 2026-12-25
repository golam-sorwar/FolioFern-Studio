// One description of the site's main sections, shared by the desktop menu and the small-screen menu.
export const sections = [
  {
    id: 'manual',
    text: 'Manual',
    link: '/help',
    summary: 'How every tool works, setting by setting.',
    pages: ['help', 'shortcuts', 'troubleshooting', 'formats', 'limits', 'limitations', 'diagrams', 'recognition', 'models'],
    items: [
      ['book', 'User manual', 'Start here and look up any setting', '/help'],
      ['keys', 'Shortcuts', 'Work faster from the keyboard', '/shortcuts'],
      ['help', 'Troubleshooting', 'Fix installer and file problems', '/troubleshooting'],
      ['layers', 'Supported formats', 'What can be read and written', '/formats'],
      ['gauge', 'File limits', 'Size, page and processing limits', '/limits'],
      ['shield', 'Known limitations', 'Check gaps before you start', '/limitations']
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
      ['image', 'Pictures and scans', 'Resize, straighten and search', '/tools#pictures-and-scans'],
      ['text', 'Markdown Studio', 'Write reports and export to PDF', '/tools#markdown-studio'],
      ['table', 'Data Studio', 'Compare spreadsheets row by row', '/tools#data-studio'],
      ['media', 'Video and audio', 'Cut, convert and extract sound', '/tools#convert-video-or-extract-audio'],
      ['image', 'Capture and record', 'Screenshots and recordings', '/tools#capture-and-media'],
      ['mail', 'Email Sandbox', 'Test mail that never leaves', '/tools#test-emails-locally'],
      ['terminal', 'Files and automation', 'Batch jobs and saved recipes', '/tools#files-and-automation']
    ]
  },
  {
    id: 'developers',
    text: 'Developers',
    link: '/developers',
    summary: 'Test locally, automate and contribute.',
    pages: ['developers', 'cli', 'architecture', 'performance', 'benchmarks'],
    items: [
      ['code', 'Overview', 'Developer tools and contributions', '/developers'],
      ['mail', 'Email Sandbox', 'Catch test mail on your machine', '/tools#test-emails-locally'],
      ['terminal', 'Command line', 'Script files with quirehut-cli', '/cli'],
      ['layers', 'Architecture', 'Follow a file through the app', '/architecture'],
      ['gauge', 'Performance', 'Measured speed and memory', '/performance'],
      ['table', 'Benchmarks', 'Engine checks and results', '/benchmarks']
    ]
  },
  {
    id: 'privacy',
    text: 'Privacy',
    link: '/privacy',
    summary: 'What stays local, and what you control.',
    pages: ['privacy', 'security'],
    items: [
      ['lock', 'Privacy and storage', 'What is saved on your computer', '/privacy'],
      ['disk', 'What remains on disk', 'History, recovery and exports', '/privacy#what-can-remain-on-disk'],
      ['globe', 'Network access', 'The only times you connect', '/privacy#network-access'],
      ['shield', 'Security', 'Safeguards and their limits', '/security']
    ]
  }
]

export const href = link => link.replace(/^(\/[^#]*)/, '$1.html')
