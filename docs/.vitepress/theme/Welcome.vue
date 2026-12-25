<script setup>
import { ref } from 'vue'
import { withBase } from 'vitepress'
import pdf from '../../screenshots/edit-pdf.webp'
import markdown from '../../screenshots/markdown.webp'
import data from '../../screenshots/data-studio.webp'
import code from '../../screenshots/developer-tools.webp'
const views = [
  ['PDF editor', pdf, 'Rewriting a paragraph in a PDF', 'edit-a-pdf'],
  ['Markdown', markdown, 'A Markdown document beside its rendered table and diagram', 'markdown-studio'],
  ['Data Studio', data, 'Reviewing differences between orders and payments', 'data-studio'],
  ['Developer Tools', code, 'Generating a TypeScript interface from JSON', 'developer-tools']
]
const current = ref(views[0])
</script>

<template>
  <section class="intro" aria-labelledby="welcome">
    <div class="intro-copy">
      <p class="eyebrow">QuireHut documentation</p>
      <h1 id="welcome">Work with files<br><span>on your terms.</span></h1>
      <p class="lead">Edit a PDF, publish Markdown or compare two spreadsheets. QuireHut processes your files on your computer, without an account.</p>
      <div class="actions">
        <a :href="withBase('/start.html')">Get started <span aria-hidden="true">→</span></a>
        <a :href="withBase('/tools.html')">Browse tools</a>
      </div>
      <p class="platforms">Free and open source · macOS, Windows and Linux</p>
    </div>
    <div class="tour">
      <a :href="withBase('/help.html#' + current[3])" :aria-label="'Read the guide for ' + current[0]">
        <img :src="current[1]" :alt="current[2]" fetchpriority="high">
      </a>
      <div role="group" aria-label="Choose a tool preview">
        <button v-for="view in views" :key="view[0]" :aria-pressed="current[0] === view[0]" @click="current = view">{{ view[0] }}</button>
      </div>
    </div>
  </section>
</template>
