<script setup>
import { withBase } from 'vitepress'
import pdf from '../../screenshots/show-pdf.webp'
import data from '../../screenshots/show-data.webp'
import video from '../../screenshots/show-video.webp'
import mail from '../../screenshots/show-mail.webp'
import original from '../../screenshots/images-original.jpg'
import banner from '../../screenshots/images-banner.jpg'
import square from '../../screenshots/images-square.jpg'
import portrait from '../../screenshots/images-portrait.jpg'

// The screenshots are the app itself, working on made-up files. The sizes under the pictures are those of
// the files QuireHut wrote from the 4000 × 3000 sample, so change them only together with the pictures.
const index = [
  ['pdf', 'PDF', 'Edit, sign, redact, merge'],
  ['images', 'Images', 'Resize, compress, convert'],
  ['data', 'Data', 'Reconcile spreadsheets'],
  ['video', 'Video and audio', 'Cut, convert, capture'],
  ['email', 'Email testing', 'A sandbox for developers']
]

const pdfNotes = [
  [15.4, 45, 'Every page at hand', 'Reorder, rotate, insert or delete pages in Pages mode.'],
  [31.2, 53.2, 'Rewrite a paragraph', 'Type into the page. The embedded font is kept where possible, with a warning if not.'],
  [63.4, 63, 'Decide what moves', 'Hold the layout still, or let what follows move down as text grows.'],
  [79.6, 26.5, 'Fine control', 'Set the font, size, colour and spacing of just the words you select.']
]

const outputs = [
  ['banner', banner, 'Web banner', '1200 × 630', '31 KB', 1200, 630, 'The sample landscape cropped to a wide banner'],
  ['square', square, 'Form upload', '600 × 600', '14 KB', 600, 600, 'The sample landscape cropped to a square'],
  ['portrait', portrait, 'Portrait', '480 × 600', '11 KB', 480, 600, 'The sample landscape cropped upright']
]

const ledger = [
  ['INV-2043', 'Cedar Works', '998.50', '953.50', '−45.00', 'Amount differs'],
  ['INV-2050', 'Juniper Labs', '1477.50', '1490.00', '+12.50', 'Amount differs'],
  ['INV-2054', 'Nettle Dental', '14 Nov', '19 Nov', '5 days', 'Date differs'],
  ['INV-2045', 'Elm Studio', '1817.00', '—', '−1817.00', 'No payment'],
  ['INV-2058', 'Rowan Cycles', '2365.75', '—', '−2365.75', 'No payment'],
  ['INV-2090', 'Zinnia Events', '—', '640.00', '+640.00', 'No order']
]

const videoTools = [
  ['Convert and compress', 'Another format, or fit a size limit'],
  ['Cut', 'Keep a range or take several out'],
  ['Split and join', 'By length, size, chapters or silence'],
  ['Sound', 'Extract it, or add music and speech'],
  ['Subtitles', 'Draw, add, move or save them'],
  ['Stills and watermarks', 'Contact sheets, text or a logo'],
  ['Green screen', 'Put a new background behind a person'],
  ['Capture and repair', 'Record the screen, rescue a damaged file']
]

const tasks = [
  ['Compress a PDF to 500 KB', 'For a portal with an upload limit', 'compress-a-pdf-to-500-kb'],
  ['Fill and sign a PDF', 'No printer, no scanner', 'fill-and-sign-a-pdf'],
  ['Make a scan searchable', 'Find names and numbers in letters and receipts', 'make-a-scan-searchable'],
  ['Convert a PDF table to Excel', 'Check the cells it was unsure about', 'convert-a-pdf-table-to-excel'],
  ['Prepare an application photo', 'Exact pixels and file size', 'prepare-an-application-photo'],
  ['Convert Markdown to PDF', 'Reports with tables and diagrams', 'convert-markdown-to-pdf'],
  ['Compare spreadsheets', 'Orders against payments', 'compare-spreadsheets-offline'],
  ['Test emails locally', 'Nothing reaches a real inbox', 'test-emails-locally']
]
</script>

<template>
  <main class="welcome">
    <section class="q-hero q-wrap" aria-labelledby="welcome">
      <h1 id="welcome">Serious file work.<br>On your <span>own computer.</span></h1>
      <div class="q-hero-foot">
        <div>
          <p>Edit PDFs, prepare images, reconcile spreadsheets, cut video and test email from one desktop app. QuireHut works offline, without an account.</p>
          <div class="q-actions">
            <a class="q-button q-button-solid" :href="withBase('/start.html')">Download QuireHut</a>
            <a class="q-button" :href="withBase('/tools.html')">Explore tools</a>
          </div>
        </div>
        <dl class="q-spec">
          <div><dt>Runs on</dt><dd>Windows, macOS, Linux</dd></div>
          <div><dt>Your documents</dt><dd>Processed on your computer</dd></div>
          <div><dt>Account</dt><dd>None</dd></div>
          <div><dt>Price</dt><dd>Free, Apache 2.0</dd></div>
        </dl>
      </div>
    </section>

    <nav class="q-index q-wrap" aria-label="What QuireHut does">
      <a v-for="[id, title, detail] in index" :key="id" :href="'#' + id"><strong>{{ title }}</strong><span>{{ detail }}</span></a>
    </nav>

    <section class="q-chapter q-pdf" aria-labelledby="pdf">
      <header class="q-wrap">
        <h2 id="pdf">Edit the PDF itself, not a picture of it</h2>
        <p>Change words in a finished document, then save a copy. Comment, fill and sign, or redact in the same window. <a :href="withBase('/help.html#edit-a-pdf')">PDF editor guide</a></p>
      </header>
      <div class="q-stage"><div class="q-wrap">
        <figure class="q-annotated">
          <a :href="pdf" target="_blank" rel="noopener" aria-label="Open the PDF editor screenshot at full size in a new tab">
            <img :src="pdf" alt="A report open in the PDF editor: four page thumbnails, a paragraph being rewritten above a table, and the font settings" width="2880" height="1800" fetchpriority="high">
          </a>
          <span v-for="([x, y], i) in pdfNotes" :key="i" class="q-pin" :style="{ left: x + '%', top: y + '%' }" aria-hidden="true">{{ i + 1 }}</span>
        </figure>
      </div></div>
      <div class="q-notes"><div class="q-wrap">
        <ol class="q-legend">
          <li v-for="([, , title, detail], i) in pdfNotes" :key="title">
            <span aria-hidden="true">{{ i + 1 }}</span><strong>{{ title }}</strong><p>{{ detail }}</p>
          </li>
        </ol>
      </div></div>
    </section>

    <section class="q-chapter q-images" aria-labelledby="images">
      <header class="q-wrap">
        <h2 id="images">One photo. Every size you’re asked for.</h2>
        <p>Set exact pixels or a file size, preview the result and keep the original. Run the same settings over a whole folder. <a :href="withBase('/help.html#compress-a-picture')">Picture guide</a></p>
      </header>
      <div class="q-wrap q-sheet">
        <figure class="q-original">
          <img :src="original" alt="Sample landscape of layered hills under a low sun" width="1200" height="900" loading="lazy">
          <figcaption><strong>Original</strong><span>4000 × 3000</span><b>2.8 MB</b></figcaption>
        </figure>
        <figure v-for="[name, src, title, pixels, size, width, height, alt] in outputs" :key="name" :class="'q-out-' + name">
          <img :src="src" :alt="alt" :width="width" :height="height" loading="lazy">
          <figcaption><strong>{{ title }}</strong><span>{{ pixels }}</span><b>{{ size }}</b></figcaption>
        </figure>
        <p class="q-limit"><b>97 KB</b><span>The same 4000 × 3000 picture, compressed to stay under a 100 KB limit. Results depend on what is in the photo.</span></p>
      </div>
    </section>

    <section class="q-chapter q-data" aria-labelledby="data">
      <header class="q-wrap">
        <h2 id="data">Find the six rows that don’t agree</h2>
        <p>Data Studio matches two Excel or CSV files on a key, then shows what changed and what is missing, for you to accept or set aside. <a :href="withBase('/help.html#data-studio')">Data Studio guide</a></p>
      </header>
      <div class="q-wrap">
        <p class="q-tally">
          <span><b>24</b> orders</span><span><b>23</b> payments</span><span><b>19</b> match</span><span class="q-flag"><b>3</b> differ</span><span class="q-flag"><b>3</b> missing</span>
        </p>
        <div class="q-ledger" tabindex="0" role="region" aria-label="Differences between the sample orders and payments">
          <table>
            <thead><tr><th scope="col">Order</th><th scope="col">Customer</th><th scope="col">In orders</th><th scope="col">In payments</th><th scope="col">Difference</th><th scope="col">Why</th></tr></thead>
            <tbody>
              <tr v-for="[id, name, left, right, delta, why] in ledger" :key="id">
                <th scope="row">{{ id }}</th><td>{{ name }}</td><td>{{ left }}</td><td>{{ right }}</td><td>{{ delta }}</td><td>{{ why }}</td>
              </tr>
            </tbody>
          </table>
        </div>
        <figure class="q-crop">
          <img :src="data" alt="Data Studio showing totals for matched, changed and missing rows, filtered to the changed ones" width="2466" height="1290" loading="lazy">
          <figcaption>The same comparison in the app, with made-up sample data.</figcaption>
        </figure>
      </div>
    </section>

    <section class="q-chapter q-video" aria-labelledby="video">
      <header class="q-wrap">
        <h2 id="video">Cut, convert and record video</h2>
        <p>Mark the parts you don’t want on a timeline with pictures and sound, and see what happens to every track before you start. <a :href="withBase('/help.html#convert-video-or-extract-audio')">Video and audio guide</a></p>
      </header>
      <div class="q-wrap q-video-grid">
        <a :href="video" target="_blank" rel="noopener" aria-label="Open the video tool screenshot at full size in a new tab">
          <img :src="video" alt="Video converter with a preview, a timeline with two ranges removed and settings for format and quality" width="2466" height="1840" loading="lazy">
        </a>
        <dl>
          <div v-for="[title, detail] in videoTools" :key="title"><dt>{{ title }}</dt><dd>{{ detail }}</dd></div>
        </dl>
      </div>
    </section>

    <section class="q-chapter q-mail" aria-labelledby="email">
      <header class="q-wrap">
        <h2 id="email">Test your app’s email without emailing anyone</h2>
        <p>Point your app at QuireHut instead of a mail server. Every message stops on your computer, where you can read and check it. <a :href="withBase('/tools.html#test-emails-locally')">Email Sandbox guide</a></p>
      </header>
      <div class="q-wrap">
        <ol class="q-flow">
          <li><small>1 · You build</small><strong>Your app</strong><span>Signs someone up, sends an invoice, resets a password</span></li>
          <li><small>2 · It sends by SMTP</small><strong><code>127.0.0.1:1025</code></strong><span>QuireHut’s sandbox, listening only on this computer</span></li>
          <li><small>3 · You inspect</small><strong>Local inbox</strong><span>Preview, headers, links, codes and checks</span></li>
          <li class="q-never"><small>Never</small><strong>Real recipients</strong><span>Nothing is forwarded, whatever address you use</span></li>
        </ol>
        <figure class="q-shot">
          <a :href="mail" target="_blank" rel="noopener" aria-label="Open the Email Sandbox screenshot at full size in a new tab">
            <img :src="mail" alt="Email Sandbox inbox holding four captured test messages, with one opened beside the list" width="1990" height="1545" loading="lazy">
          </a>
          <figcaption>
            <strong>Also included</strong>
            <span>Failure simulation: reject or delay messages to see how your app copes</span>
            <span>Separate projects and inboxes</span>
            <span>Preview at desktop, tablet and phone widths</span>
            <span>A local REST API and <code>quirehut-cli mail</code> for automated tests</span>
          </figcaption>
        </figure>
      </div>
    </section>

    <section class="q-chapter q-tasks q-wrap" aria-labelledby="what-would-you-like-to-do">
      <h2 id="what-would-you-like-to-do">What would you like to do?</h2>
      <ul>
        <li v-for="[title, detail, id] in tasks" :key="id">
          <a :href="withBase('/tools.html#' + id)"><strong>{{ title }}</strong><span>{{ detail }}</span><i aria-hidden="true">→</i></a>
        </li>
      </ul>
    </section>

    <section class="q-dev" aria-labelledby="for-developers">
      <div class="q-wrap">
        <div>
          <h2 id="for-developers">For developers and IT</h2>
          <p>Automate batches from the command line and read the Rust engines behind every result.</p>
          <ul>
            <li><a :href="withBase('/cli.html')">Command line reference</a></li>
            <li><a :href="withBase('/architecture.html')">Architecture</a></li>
            <li><a :href="withBase('/security.html')">Security and limits</a></li>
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
