// One description of the site's main sections, shared by the desktop menu and the small-screen menu.
export const sections = [
  {
    id: 'manual',
    text: 'Manual',
    link: '/help',
    summary: 'How every tool works, setting by setting.',
    pages: ['help', 'shortcuts', 'troubleshooting', 'formats', 'limits', 'limitations', 'diagrams', 'recognition', 'models'],
    items: [
      ['User manual', 'Start here and look up any setting', '/help'],
      ['Shortcuts', 'Work faster from the keyboard', '/shortcuts'],
      ['Troubleshooting', 'Fix installer and file problems', '/troubleshooting'],
      ['Supported formats', 'What can be read and written', '/formats'],
      ['File limits', 'Size, page and processing limits', '/limits'],
      ['Known limitations', 'Check gaps before you start', '/limitations']
    ]
  },
  {
    id: 'tools',
    text: 'Tools',
    link: '/tools',
    summary: 'Step-by-step guides for everyday tasks.',
    pages: ['tools'],
    items: [
      ['PDFs and forms', 'Compress, sign, merge and extract', '/tools#pdfs-and-forms'],
      ['Pictures and scans', 'Resize, straighten and search', '/tools#pictures-and-scans'],
      ['Markdown Studio', 'Write reports and export to PDF', '/tools#markdown-studio'],
      ['Data Studio', 'Compare spreadsheets row by row', '/tools#data-studio'],
      ['Video and audio', 'Cut, convert and extract sound', '/help#convert-video-or-extract-audio'],
      ['Capture and record', 'Screenshots and screen recording', '/tools#capture-and-media'],
      ['Email testing', 'A local inbox for test mail', '/tools#test-emails-locally'],
      ['Files and automation', 'Batch jobs and saved recipes', '/tools#files-and-automation']
    ]
  },
  {
    id: 'developers',
    text: 'Developers',
    link: '/developers',
    summary: 'Test locally, automate and contribute.',
    pages: ['developers', 'cli', 'architecture', 'performance', 'benchmarks'],
    items: [
      ['Overview', 'Developer tools and contributions', '/developers'],
      ['Email Sandbox', 'Catch test mail on your machine', '/tools#test-emails-locally'],
      ['Command line', 'Script files with quirehut-cli', '/cli'],
      ['Architecture', 'Follow a file through the app', '/architecture'],
      ['Performance', 'Measured speed and memory', '/performance'],
      ['Benchmarks', 'Engine checks and results', '/benchmarks']
    ]
  },
  {
    id: 'privacy',
    text: 'Privacy',
    link: '/privacy',
    summary: 'What stays local, and what you control.',
    pages: ['privacy', 'security'],
    items: [
      ['Privacy and storage', 'What is saved on your computer', '/privacy'],
      ['What remains on disk', 'History, recovery and exports', '/privacy#what-can-remain-on-disk'],
      ['Network access', 'The only times you connect', '/privacy#network-access'],
      ['Security', 'Safeguards and their limits', '/security']
    ]
  }
]

export const href = link => link.replace(/^(\/[^#]*)/, '$1.html')
