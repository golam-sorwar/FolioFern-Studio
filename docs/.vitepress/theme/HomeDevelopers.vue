<script setup>
import { ref } from 'vue'
import { withBase } from 'vitepress'
import Icon from './Icon.vue'

// The replies are what the commands printed for made-up files, so change them only after running them again.
const jobs = [
  {
    icon: 'pdf', name: 'Fit an upload limit', result: '490 KB → 173 KB',
    lines: [
      ['quirehut-cli compress --max 200KB scan.pdf -o out', 'scan.pdf -> scan-compressed.pdf (172557 bytes)\n  note: picture-quality pictures were saved at up to 96 DPI with quality 85']
    ]
  },
  {
    icon: 'image', name: 'Make a square photo', result: '2.8 MB → 14 KB',
    lines: [
      ['quirehut-cli resize --width 600 --height 600 --mode cover photo.jpg -o out', 'photo.jpg -> photo-600x600.jpg (13647 bytes)']
    ]
  },
  {
    icon: 'scan', name: 'Make scans searchable', result: '64 words found',
    lines: [
      ['quirehut-cli recognise letters.pdf -o out', 'letters.pdf -> letters-searchable.pdf (183451 bytes)\n  note: recognised 64 words on 2 pages, 1 uncertain']
    ]
  },
  {
    icon: 'mail', name: 'Test a sign-in email', result: 'Code 482913',
    lines: [
      ['quirehut-cli mail list', '1  Your sign-in code  from Shop <shop@example.test>  2026-12-25T16:22:34.129Z  [unread]'],
      ['quirehut-cli mail codes 1', '482913']
    ]
  }
]
const links = [
  ['terminal', 'Command line', 'Every command and option', '/cli.html'],
  ['mail', 'Email Sandbox', 'Catch test emails on your computer', '/developer-tools.html#test-emails-locally'],
  ['layers', 'Architecture', 'How the Rust engines fit together', '/architecture.html'],
  ['shield', 'Security model', 'What is protected, and how', '/security.html']
]
const current = ref(0)
const list = ref()
const copied = ref('')
function move(event) {
  const next = {
    ArrowDown: current.value + 1, ArrowRight: current.value + 1,
    ArrowUp: current.value - 1, ArrowLeft: current.value - 1,
    Home: 0, End: jobs.length - 1
  }[event.key]
  if (next === undefined) return
  event.preventDefault()
  current.value = (next + jobs.length) % jobs.length
  list.value.children[current.value].focus()
}
async function copy(job) {
  try {
    await navigator.clipboard.writeText(job.lines.map(([command]) => command).join('\n'))
    copied.value = 'Copied'
  } catch {
    copied.value = 'Select the text to copy it'
  }
  setTimeout(() => (copied.value = ''), 2000)
}
</script>

<template>
  <section class="q-dev" aria-labelledby="for-developers">
    <div class="q-wrap">
      <header>
        <h2 id="for-developers">For developers and IT</h2>
        <p>Explore JSON, compare settings and preview HTML in Developer Tools. Capture test mail in Email Sandbox or automate batches from the command line.</p>
      </header>
      <div class="q-lab">
        <div ref="list" class="q-jobs" role="tablist" aria-label="Command line examples" aria-orientation="vertical" @keydown="move">
          <button v-for="(job, i) in jobs" :id="'job-' + i" :key="job.name" type="button" role="tab" :aria-selected="current === i" :aria-controls="'job-panel-' + i" :tabindex="current === i ? 0 : -1" @click="current = i">
            <span class="q-mark"><Icon :name="job.icon" /></span>
            <span><strong>{{ job.name }}</strong><small>{{ job.result }}</small></span>
          </button>
        </div>
        <div class="q-console">
          <div v-for="(job, i) in jobs" v-show="current === i" :id="'job-panel-' + i" :key="job.name" role="tabpanel" :aria-labelledby="'job-' + i" tabindex="0">
            <div v-for="[command, reply] in job.lines" :key="command">
              <pre class="q-command"><code>{{ command }}</code></pre>
              <pre class="q-reply"><code>{{ reply }}</code></pre>
            </div>
          </div>
          <footer>
            <span>Real replies, from sample files</span>
            <button type="button" @click="copy(jobs[current])"><Icon name="copy" :size="17" /><span role="status">{{ copied || 'Copy' }}</span></button>
          </footer>
        </div>
      </div>
      <ul class="q-dev-links">
        <li v-for="[icon, name, text, href] in links" :key="name">
          <a :href="withBase(href)"><Icon :name="icon" /><strong>{{ name }}</strong><span>{{ text }}</span></a>
        </li>
      </ul>
      <p class="q-dev-more">
        <a :href="withBase('/developer-tools.html')">Browse Developer Tools</a>
        <a :href="withBase('/developers.html')">Overview for developers</a>
        <a href="https://github.com/golam-sorwar/QuireHut">Source code</a>
        <a href="https://github.com/golam-sorwar/QuireHut/security/advisories/new">Report a security issue privately</a>
      </p>
    </div>
  </section>
</template>
