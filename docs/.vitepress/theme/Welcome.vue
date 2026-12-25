<script setup>
import { ref, shallowRef } from 'vue'
import { withBase } from 'vitepress'
import pdf from '../../screenshots/edit-pdf.webp'
import images from '../../screenshots/compress.webp'
import markdown from '../../screenshots/markdown.webp'
import data from '../../screenshots/data-studio.webp'
import code from '../../screenshots/developer-tools.webp'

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

const tasks = [
  ['Compress a PDF to 500 KB', 'Prepare a paper for a submission portal and check the small print.', 'compress-a-pdf-to-500-kb', 'M14 2H5v20h14V7l-5-5v5h5M9 10l3 3 3-3M9 19l3-3 3 3'],
  ['Fill and sign a PDF', 'Complete a form and add a signature without printing a page.', 'fill-and-sign-a-pdf', 'M3 17l1-4L15 2l4 4L8 17l-5 1zM12 5l4 4M3 22h18M12 17q3-5 4-2t5-1'],
  ['Resize an image', 'Crop a photo to the exact dimensions an application asks for.', 'resize-an-image', 'M3 7h14v14M7 3v14h14M11 13l9-9M15 4h5v5'],
  ['Make a scan searchable', 'Find names and numbers in scanned letters or receipts.', 'make-a-scan-searchable', 'M3 8V3h5m8 0h5v5m0 8v5h-5m-8 0H3v-5M8 9h8m-4 0v7m-2 0h4'],
  ['Convert Markdown to PDF', 'Turn notes, tables and diagrams into a report ready to share.', 'convert-markdown-to-pdf', 'M4 3h16v18H4zM8 8h8M8 12h8M8 16h4'],
  ['Compare spreadsheets', 'Match orders to payments and review missing or changed rows.', 'compare-spreadsheets-offline', 'M3 4h18v16H3zM3 9h18M3 14h18M12 4v16']
]
</script>

<template>
  <main class="welcome">
    <section class="intro" aria-labelledby="welcome">
      <div class="intro-copy">
        <p class="eyebrow">Free and open source</p>
        <h1 id="welcome">Everyday file tools.<br><span>All on your computer.</span></h1>
        <p class="lead">Edit PDFs, compress images, write Markdown, compare spreadsheets and convert media. QuireHut works offline, without an account.</p>
        <div class="actions">
          <a :href="withBase('/start.html')">
            <svg width="18" height="18" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v12m-5-5 5 5 5-5M4 16v5h16v-5"/></svg>
            Download QuireHut
          </a>
          <a :href="withBase('/tools.html')">Explore tools <span aria-hidden="true">→</span></a>
        </div>
        <p class="platforms">Desktop app for Windows, macOS and Linux</p>
      </div>
      <figure class="tour">
        <a class="preview" :href="current[1]" target="_blank" rel="noopener" :aria-label="'Open full-size ' + current[0] + ' screenshot in a new tab'">
          <img :src="current[1]" :alt="current[2]" width="2880" height="1800" fetchpriority="high">
          <svg width="32" height="32" viewBox="0 0 24 24" aria-hidden="true"><path d="M4 10V4h6m4 0h6v6m0 4v6h-6m-4 0H4v-6"/></svg>
        </a>
        <figcaption>
          <div ref="controls" role="group" aria-label="Choose a tool preview" @keydown="select">
            <button v-for="view in views" :key="view[0]" :aria-pressed="current === view" @click="current = view">{{ view[0] }}</button>
          </div>
          <a :href="withBase('/help.html#' + current[3])" aria-live="polite">{{ current[0] }} guide <span aria-hidden="true">→</span></a>
        </figcaption>
      </figure>
    </section>
    <section class="tasks" aria-labelledby="what-would-you-like-to-do">
      <h2 id="what-would-you-like-to-do">What would you like to do?</h2>
      <div class="task-grid">
        <a v-for="[title, detail, id, icon] in tasks" :key="id" :href="withBase('/tools.html#' + id)">
          <svg width="24" height="24" viewBox="0 0 24 24" aria-hidden="true"><path :d="icon" /></svg>
          <strong>{{ title }}</strong>
          <span>{{ detail }}</span>
        </a>
      </div>
      <a class="more" :href="withBase('/tools.html')">All step-by-step guides <span aria-hidden="true">→</span></a>
    </section>
    <Content class="vp-doc" />
  </main>
</template>
