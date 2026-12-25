<script setup>
import { ref } from 'vue'
import { withBase } from 'vitepress'
import HeroScene from './HeroScene.vue'
import HomeDevelopers from './HomeDevelopers.vue'
import Icon from './Icon.vue'
import pdf from '../../screenshots/show-pdf.webp'
import data from '../../screenshots/show-data.webp'
import video from '../../screenshots/show-video.webp'
import timeline from '../../screenshots/show-timeline.webp'
import mail from '../../screenshots/show-mail.webp'
import scan from '../../screenshots/scan.webp'
import before from '../../screenshots/images-before.jpg'
import after from '../../screenshots/images-after.jpg'
import banner from '../../screenshots/images-banner.jpg'
import square from '../../screenshots/images-square.jpg'
import portrait from '../../screenshots/images-portrait.jpg'

// The screens are the application itself, working on made-up files. Sizes and differences are what it
// reported for those files, so change the words only together with the pictures.
const tools = [
  ['pdf', 'PDF editor', 'pdf', '/help.html#edit-a-pdf', 'PDF'],
  ['images', 'Images', 'image', '/help.html#compress-a-picture', 'Images'],
  ['data', 'Data Studio', 'table', '/help.html#data-studio', 'Data'],
  ['video', 'Video', 'media', '/help.html#convert-video-or-extract-audio', 'Video'],
  ['email', 'Email Sandbox', 'mail', '/developer-tools.html#email-sandbox', 'Email']
]
const current = ref('pdf')
const controls = ref()
const split = ref(50)
const paused = ref(false)
function select(event) {
  const index = tools.findIndex(([id]) => id === current.value)
  const next = {
    ArrowRight: (index + 1) % tools.length,
    ArrowLeft: (index + tools.length - 1) % tools.length,
    Home: 0,
    End: tools.length - 1
  }[event.key]
  if (next === undefined) return
  event.preventDefault()
  current.value = tools[next][0]
  controls.value.children[next].focus()
}

const outputs = [
  [banner, 'Web banner', '1200 × 630', '31 KB', 1200, 630],
  [square, 'Form upload', '600 × 600', '14 KB', 600, 600],
  [portrait, 'Portrait', '480 × 600', '11 KB', 480, 600]
]
const rows = [
  ['same', 'INV-2042', 'Bramble & Co', '589.25', '589.25', 'Match'],
  ['changed', 'INV-2043', 'Cedar Works', '998.50', '953.50', '−45.00'],
  ['missing', 'INV-2045', 'Elm Studio', '1817.00', '', 'Not paid'],
  ['changed', 'INV-2050', 'Juniper Labs', '1477.50', '1490.00', '+12.50'],
  ['missing', 'INV-2058', 'Rowan Cycles', '2365.75', '', 'Not paid'],
  ['extra', 'INV-2090', 'Zinnia Events', '', '640.00', 'No order']
]
const videoTools = [
  ['Convert and compress', 'Change format or fit a size'],
  ['Cut and split', 'Remove ranges, divide by chapters'],
  ['Join clips', 'Put videos or songs together'],
  ['Add or extract sound', 'Music, speech or the soundtrack'],
  ['Subtitles', 'Draw, add, move or save'],
  ['Record your screen', 'With sound where supported']
]

const promises = [
  ['globe', 'Works offline', 'Your documents are processed on your computer. No account needed.'],
  ['shield', 'Originals stay put', 'Results are new files unless you choose Replace.'],
  ['help', 'Honest warnings', 'If something could not be done or was lost, it tells you.'],
  ['code', 'Open source', 'Apache 2.0. Read the code and use it at work or home.']
]

const tasks = [
  ['Cut and convert a video', 'Mark the parts you don’t want and save the rest in the format you need.', 'convert-video-or-extract-audio', 'media', timeline, 'A video timeline with two ranges marked for removal', 1650, 640],
  ['Compress a PDF to 500 KB', 'Fit an upload limit and check the small print.', 'compress-a-pdf-to-500-kb', 'pdf'],
  ['Fill and sign a PDF', 'Complete a form without printing a page.', 'fill-and-sign-a-pdf', 'sign'],
  ['Resize an image', 'The exact dimensions an application asks for.', 'resize-an-image', 'image'],
  ['Convert Markdown to PDF', 'Reports with tables and diagrams.', 'convert-markdown-to-pdf', 'text'],
  ['Compare spreadsheets', 'Match orders to payments and review missing or changed rows.', 'compare-spreadsheets-offline', 'table', data, 'Data Studio showing totals and changed rows', 2466, 1290],
  ['Make a scan searchable', 'Find names and numbers in scanned letters or receipts.', 'make-a-scan-searchable', 'scan', scan, 'Corner handles around a photographed page', 2560, 1600],
  ['Record your screen', 'Show a colleague how something is done.', 'capture-and-media', 'media'],
  ['PDF table to Excel', 'Pull a table out and check uncertain cells.', 'convert-a-pdf-table-to-excel', 'table']
]

const journey = [
  ['pdf', 'Open', 'report.pdf'],
  ['pen', 'Edit', 'on this computer'],
  ['disk', 'Save a copy', 'report-edited.pdf']
]
const contacts = [
  ['Uploading your files', 'Never'],
  ['Account', 'Not needed'],
  ['Checking for updates', 'Off until you turn it on'],
  ['Background downloads', 'Off until you turn them on']
]
const help = [
  ['book', 'User manual', 'Every tool, step by step', '/help.html'],
  ['keys', 'Keyboard shortcuts', 'Work faster without the mouse', '/shortcuts.html'],
  ['record', 'Capture and record', 'Screenshots and screen videos', '/help.html#capture-and-record'],
  ['help', 'Troubleshooting', 'When something doesn’t work', '/troubleshooting.html'],
  ['chat', 'Report or suggest', 'Tell us about a problem or an idea', 'https://github.com/golam-sorwar/QuireHut/issues/new/choose']
]
</script>

<template>
  <main class="welcome">
    <section class="q-hero" :class="{ 'q-paused': paused }" aria-labelledby="welcome">
      <HeroScene />
      <div class="q-wrap">
        <h1 id="welcome">A private workshop<br>for <em>every file</em></h1>
        <p class="q-lead">Edit PDFs, prepare images, reconcile spreadsheets, cut video and test email in one desktop app. QuireHut works offline, without an account.</p>
        <div class="q-actions">
          <a class="q-button q-button-main" :href="withBase('/start.html')"><Icon name="download" :size="18" />Download QuireHut</a>
          <a class="q-button q-button-ghost" :href="withBase('/tools.html')">Explore tools<Icon name="arrow" :size="18" /></a>
        </div>
        <p class="q-platforms">Free and open source for Windows, macOS and Linux</p>

        <div ref="controls" class="q-tabs" role="tablist" aria-label="See each tool at work" @keydown="select">
          <button
            v-for="[id, name, icon, , short] in tools"
            :id="'tab-' + id"
            :key="id"
            type="button"
            role="tab"
            :aria-selected="current === id"
            :aria-controls="'scene-' + id"
            :tabindex="current === id ? 0 : -1"
            @click="current = id"
          ><Icon :name="icon" :size="18" /><span class="q-full">{{ name }}</span><span class="q-short">{{ short }}</span></button>
        </div>

        <div class="q-stage">
          <div id="scene-pdf" class="q-scene q-scene-pdf" :class="{ on: current === 'pdf' }" role="tabpanel" aria-labelledby="tab-pdf">
            <a class="q-window" :href="pdf" target="_blank" rel="noopener" aria-label="Open the PDF editor screen at full size in a new tab">
              <img :src="pdf" alt="A report open in the PDF editor: page thumbnails, a paragraph being rewritten above a table, and font settings" width="2880" height="1800" fetchpriority="high">
            </a>
            <p class="q-note q-note-a"><strong>Type into the page</strong>Rewrite a paragraph where it stands</p>
            <p class="q-note q-note-b"><strong>Keep the look</strong>Set font, size, colour and spacing</p>
            <p class="q-note q-note-c"><strong>Manage pages</strong>Reorder, rotate, insert or delete</p>
          </div>

          <div id="scene-images" class="q-scene q-scene-images" :class="{ on: current === 'images' }" role="tabpanel" aria-labelledby="tab-images">
            <div class="q-panel-box">
              <div class="q-compare" :style="{ '--split': split + '%' }">
                <img :src="after" alt="Part of a sample landscape after compression to 97 KB" width="1200" height="750" loading="lazy">
                <img class="q-before" :src="before" alt="The same part of the 2.8 MB original" width="1200" height="750" loading="lazy">
                <span class="q-tag q-tag-left">Original <b>2.8 MB</b></span>
                <span class="q-tag q-tag-right">Compressed <b>97 KB</b></span>
                <span class="q-handle" aria-hidden="true"></span>
                <input v-model="split" type="range" min="0" max="100" aria-label="Compare the original with the compressed picture">
              </div>
              <div class="q-outputs">
                <p><strong>One photo, every size you’re asked for</strong>Exact pixels or a file size limit, for one picture or a whole batch.</p>
                <figure v-for="[src, name, pixels, size, width, height] in outputs" :key="name">
                  <span><img :src="src" alt="" :width="width" :height="height" loading="lazy"></span>
                  <figcaption><strong>{{ name }}</strong>{{ pixels }}</figcaption>
                  <b>{{ size }}</b>
                </figure>
              </div>
            </div>
          </div>

          <div id="scene-data" class="q-scene q-scene-data" :class="{ on: current === 'data' }" role="tabpanel" aria-labelledby="tab-data">
            <div class="q-panel-box">
              <div class="q-score">
                <p><strong>24 orders against 23 payments</strong>Data Studio pairs the rows by order number, then separates what matches from what needs your attention.</p>
                <ul>
                  <li class="same"><b>19</b>match</li>
                  <li class="changed"><b>3</b>changed</li>
                  <li class="missing"><b>2</b>not paid</li>
                  <li class="extra"><b>1</b>no order</li>
                </ul>
              </div>
              <table class="q-diff">
                <thead><tr><th scope="col">Order</th><th scope="col">orders.csv</th><th scope="col">payments.csv</th><th scope="col">Result</th></tr></thead>
                <tbody>
                  <tr v-for="[kind, id, name, left, right, result] in rows" :key="id" :class="kind">
                    <th scope="row">{{ id }}<small>{{ name }}</small></th>
                    <td>{{ left || '—' }}</td><td>{{ right || '—' }}</td><td><span>{{ result }}</span></td>
                  </tr>
                </tbody>
              </table>
            </div>
          </div>

          <div id="scene-video" class="q-scene q-scene-video" :class="{ on: current === 'video' }" role="tabpanel" aria-labelledby="tab-video">
            <a class="q-window" :href="video" target="_blank" rel="noopener" aria-label="Open the video tool screen at full size in a new tab">
              <img :src="video" alt="Video converter with a preview, a timeline with two ranges removed and format settings" width="2466" height="1840" loading="lazy">
            </a>
            <ul>
              <li v-for="[title, detail] in videoTools" :key="title"><strong>{{ title }}</strong>{{ detail }}</li>
            </ul>
          </div>

          <div id="scene-email" class="q-scene q-scene-email" :class="{ on: current === 'email' }" role="tabpanel" aria-labelledby="tab-email">
            <ol class="q-flow">
              <li><Icon name="code" :size="22" /><strong>Your app sends mail</strong><span>A sign-up, invoice or password reset</span></li>
              <li class="q-catch"><Icon name="shield" :size="22" /><strong>QuireHut catches it</strong><span>On <code>127.0.0.1:1025</code>, this computer only</span></li>
              <li><Icon name="mail" :size="22" /><strong>You check it here</strong><span>Design, links, codes and headers</span></li>
            </ol>
            <a class="q-window" :href="mail" target="_blank" rel="noopener" aria-label="Open the Email Sandbox screen at full size in a new tab">
              <img :src="mail" alt="Email Sandbox inbox with four captured test messages and one opened beside the list" width="1990" height="1545" loading="lazy">
            </a>
            <p class="q-safe"><Icon name="lock" :size="16" />Nothing is ever delivered to a real person, whatever address your app uses.</p>
          </div>
        </div>
        <p class="q-guide-link">
          <a v-for="[id, name, , anchor] in tools" v-show="current === id" :key="id" :href="withBase(anchor)">Read the {{ name }} guide<Icon name="arrow" :size="16" /></a>
        </p>
      </div>
      <button type="button" class="q-motion" @click="paused = !paused"><Icon :name="paused ? 'play' : 'pause'" :size="16" />{{ paused ? 'Play motion' : 'Pause motion' }}</button>
    </section>

    <ul class="q-promises q-wrap" aria-label="What you can count on">
      <li v-for="[icon, title, detail] in promises" :key="title">
        <span class="q-mark"><Icon :name="icon" :size="22" /></span>
        <strong>{{ title }}</strong>
        <p>{{ detail }}</p>
      </li>
    </ul>

    <section class="q-section q-wrap" aria-labelledby="what-would-you-like-to-do">
      <h2 id="what-would-you-like-to-do">What would you like to do?</h2>
      <p class="q-sub">Plain step-by-step guides. No technical knowledge needed.</p>
      <div class="q-bento">
        <a v-for="[title, detail, id, icon, shot, alt, width, height] in tasks" :key="id" :class="{ wide: shot }" :href="withBase('/tools.html#' + id)">
          <span class="q-mark"><Icon :name="icon" :size="22" /></span>
          <strong>{{ title }}</strong>
          <span>{{ detail }}</span>
          <img v-if="shot" :src="shot" :alt="alt" :width="width" :height="height" loading="lazy" decoding="async">
        </a>
      </div>
      <a class="q-more" :href="withBase('/tools.html')">All step-by-step guides <span aria-hidden="true">→</span></a>
    </section>

    <section class="q-wrap q-private-wrap" aria-labelledby="your-files-stay-on-your-computer">
      <div class="q-private">
        <div>
          <h2 id="your-files-stay-on-your-computer">Your files stay on your computer</h2>
          <p>Edit a PDF, resize a photo or turn a table into Excel without uploading your work.</p>
          <div class="q-actions">
            <a class="q-button" :href="withBase('/start.html')"><Icon name="download" />Download and install</a>
            <a class="q-button q-button-plain" :href="withBase('/privacy.html')">Privacy and local storage</a>
          </div>
          <a class="q-honest" :href="withBase('/limitations.html')">What it can’t do yet <span aria-hidden="true">→</span></a>
        </div>
        <div class="q-home">
          <p class="q-home-name"><Icon name="lock" :size="18" />Your computer</p>
          <ol>
            <li v-for="[icon, name, file] in journey" :key="name"><span class="q-mark"><Icon :name="icon" /></span><strong>{{ name }}</strong><span>{{ file }}</span></li>
          </ol>
          <dl>
            <div v-for="[name, value] in contacts" :key="name"><dt>{{ name }}</dt><dd>{{ value }}</dd></div>
          </dl>
        </div>
      </div>
    </section>

    <section class="q-wrap q-answers">
      <Content class="vp-doc q-faq" />
      <aside aria-labelledby="more-help">
        <h2 id="more-help">More help</h2>
        <ul>
          <li v-for="[icon, name, text, href] in help" :key="name">
            <a :href="href.startsWith('/') ? withBase(href) : href"><Icon :name="icon" /><span><strong>{{ name }}</strong><small>{{ text }}</small></span></a>
          </li>
        </ul>
      </aside>
    </section>

    <HomeDevelopers />
  </main>
</template>
