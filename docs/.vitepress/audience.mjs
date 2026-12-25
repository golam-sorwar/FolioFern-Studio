// Two kinds of readers, kept apart. Everyday pages use plain words and never show code of the application.
// check.mjs refuses a build where one of them does.
export const everyday = ['index', 'start', 'download-safety', 'tools', 'help', 'shortcuts', 'troubleshooting', 'formats', 'limits', 'limitations', 'privacy']
export const technical = [
  'developers', 'developer-tools', 'cli', 'diagrams', 'recognition', 'models', 'security', 'architecture',
  'limits-reference', 'limitations-reference', 'performance', 'benchmarks'
]
