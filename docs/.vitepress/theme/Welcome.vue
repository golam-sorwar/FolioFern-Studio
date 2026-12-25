<script setup>
import { ref, shallowRef } from 'vue'
import { withBase } from 'vitepress'
import Icon from './Icon.vue'
import pdf from '../../screenshots/edit-pdf.webp'
import images from '../../screenshots/compress.webp'
import markdown from '../../screenshots/markdown.webp'
import data from '../../screenshots/data-studio.webp'
import code from '../../screenshots/developer-tools.webp'
import scan from '../../screenshots/scan.webp'

const views = [
  ['PDF editor', pdf, 'A paragraph selected for editing beside the PDF text settings', 'edit-a-pdf'],
  ['Images', images, 'Comparing a portrait with its compressed preview using a sliding divider', 'compress-a-picture'],
  ['Markdown', markdown, 'A Markdown document beside its rendered table and diagram', 'markdown-studio'],
  ['Data Studio', data, 'Reviewing differences between orders and payments', 'data-studio'],
  ['Developer Tools', code, 'Generating a TypeScript interface from JSON', 'developer-tools']
]
const current = shallowRef(views[0])
const controls = ref()
function select(event) {
  const index = Array.from(controls.value.children).indexOf(event.target)
  const next = {
    ArrowRight: (index + 1) % views.length,
    ArrowLeft: (index + views.length - 1) % views.length,
    Home: 0,
    End: views.length - 1
  }[event.key]
  if (!Number.isInteger(next)) return
  event.preventDefault()
  current.value = views[next]
  controls.value.children[next].focus()
}

const promises = [
  ['globe', 'Works offline', 'Your documents are processed on your computer. No account needed.'],
  ['shield', 'Originals stay put', 'Results are new files unless you choose Replace.'],
  ['help', 'Honest warnings', 'If something could not be done or was lost, it tells you.'],
  ['code', 'Open source', 'Apache 2.0. Read the code and use it at work or home.']
]

const tasks = [
  ['Compare spreadsheets', 'Match orders to payments and review missing or changed rows.', 'compare-spreadsheets-offline', 'table', data, 'Data Studio showing changed and missing orders'],
  ['Compress a PDF to 500 KB', 'Prepare a paper for a submission portal and check the small print.', 'compress-a-pdf-to-500-kb', 'pdf'],
  ['Fill and sign a PDF', 'Complete a form and add a signature without printing a page.', 'fill-and-sign-a-pdf', 'sign'],
  ['Resize an image', 'Crop a photo to the exact dimensions an application asks for.', 'resize-an-image', 'image'],
  ['Convert Markdown to PDF', 'Turn notes, tables and diagrams into a report ready to share.', 'convert-markdown-to-pdf', 'text'],
  ['Make a scan searchable', 'Find names and numbers in scanned letters or receipts.', 'make-a-scan-searchable', 'scan', scan, 'Corner handles around a photographed page']
]

const steps = [
  ['Open', 'Drop a PDF, picture, spreadsheet or recording onto the window.'],
  ['Work locally', 'Engines on your computer do the job. Nothing is uploaded.'],
  ['Check and save', 'Review warnings, save a copy and keep your original.']
]
</script>

<template>
  <main class="welcome">
    <section class="q-hero" aria-labelledby="welcome">
      <svg class="q-hero-mark" viewBox="214 168 906 944" aria-hidden="true">
        <path fill="#0D5C36" d="M214 467 624 168V405L483 508Q427 550 427 624H214Z"/>
        <path fill="#4ED98A" d="M656 168 1066 467V624H853Q853 550 797 508L656 405Z"/>
        <path fill="#31476e" d="M214 656H427V874H624V1088H379A165 165 0 0 1 214 923Z"/>
        <path fill="#F09A00" d="M582 742H744Q808 742 853 804V656H1066Q1066 807 968 936L1120 1112H956Q899 1112 863 1068Z"/>
      </svg>
      <div class="q-wrap">
        <p class="q-eyebrow"><span></span>Free · Open source · Offline</p>
        <h1 id="welcome">A private workshop<br>for <em>every file.</em></h1>
        <p class="q-lead">Edit PDFs, compress images, write Markdown, compare spreadsheets and convert media. QuireHut works offline, without an account.</p>
        <div class="q-actions">
          <a class="q-button q-button-mint" :href="withBase('/start.html')"><Icon name="download" :size="18" />Download QuireHut</a>
          <a class="q-button q-button-ghost" :href="withBase('/tools.html')">Explore tools<Icon name="arrow" :size="18" /></a>
        </div>
        <p class="q-platforms">Desktop app for Windows, macOS and Linux</p>

        <figure class="q-tour">
          <div ref="controls" class="q-tabs" role="group" aria-label="Choose a tool preview" @keydown="select">
            <button v-for="view in views" :key="view[0]" type="button" :aria-pressed="current === view" @click="current = view">{{ view[0] }}</button>
          </div>
          <a class="q-window" :href="current[1]" target="_blank" rel="noopener" :aria-label="'Open full-size ' + current[0] + ' screenshot in a new tab'">
            <img :src="current[1]" :alt="current[2]" width="2880" height="1800" fetchpriority="high">
          </a>
          <figcaption>
            <a :href="withBase('/help.html#' + current[3])" aria-live="polite">{{ current[0] }} guide <span aria-hidden="true">→</span></a>
          </figcaption>
        </figure>
      </div>
    </section>

    <ul class="q-promises q-wrap" aria-label="What you can count on">
      <li v-for="[icon, title, detail] in promises" :key="title">
        <span class="q-chip"><Icon :name="icon" /></span>
        <strong>{{ title }}</strong>
        <p>{{ detail }}</p>
      </li>
    </ul>

    <section class="q-section q-wrap" aria-labelledby="what-would-you-like-to-do">
      <p class="q-overline">Everyday tasks</p>
      <h2 id="what-would-you-like-to-do">What would you like to do?</h2>
      <p class="q-sub">Plain step-by-step guides. No technical knowledge needed.</p>
      <div class="q-bento">
        <a v-for="[title, detail, id, icon, shot, alt] in tasks" :key="id" :class="{ wide: shot }" :href="withBase('/tools.html#' + id)">
          <span class="q-chip"><Icon :name="icon" :size="22" /></span>
          <strong>{{ title }}</strong>
          <span>{{ detail }}</span>
          <img v-if="shot" :src="shot" :alt="alt" width="2560" height="1600" loading="lazy" decoding="async">
        </a>
      </div>
      <a class="q-more" :href="withBase('/tools.html')">All step-by-step guides <span aria-hidden="true">→</span></a>
    </section>

    <section class="q-section q-wrap" aria-labelledby="how-it-works">
      <p class="q-overline">How it works</p>
      <h2 id="how-it-works">Your file never has to leave the desk</h2>
      <ol class="q-steps">
        <li v-for="([title, detail], index) in steps" :key="title">
          <span aria-hidden="true">0{{ index + 1 }}</span>
          <strong>{{ title }}</strong>
          <p>{{ detail }}</p>
        </li>
      </ol>
    </section>

    <section class="q-dev" aria-labelledby="for-developers">
      <div class="q-wrap">
        <div>
          <p class="q-overline">For developers and IT</p>
          <h2 id="for-developers">Scriptable, inspectable, local</h2>
          <p>Automate batches from the command line, catch test email in a local SMTP sandbox, and read the Rust engines behind every result.</p>
          <ul>
            <li><a :href="withBase('/cli.html')">Command line reference</a></li>
            <li><a :href="withBase('/tools.html#test-emails-locally')">Email Sandbox</a></li>
            <li><a :href="withBase('/architecture.html')">Architecture</a></li>
          </ul>
        </div>
        <pre tabindex="0" aria-label="Command line examples"><code><span># shrink a scan for an upload limit</span>
quirehut-cli compress --max 200KB scan.pdf -o out

<span># square photo, 600 × 600</span>
quirehut-cli resize --width 600 --height 600 --mode cover photo.jpg -o out

<span># searchable text from a scanned page</span>
quirehut-cli recognise scan.pdf -o out

<span># captured test messages</span>
quirehut-cli mail list</code></pre>
      </div>
    </section>

    <Content class="vp-doc q-wrap q-faq" />
  </main>
</template>
