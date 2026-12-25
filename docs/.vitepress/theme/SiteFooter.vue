<script setup>
import { withBase } from 'vitepress'
import Icon from './Icon.vue'
import { href, sections } from './nav.js'

const repo = 'https://github.com/golam-sorwar/QuireHut'
</script>

<template>
  <footer class="q-footer">
    <div class="q-wrap">
      <div class="q-footer-cta">
        <div>
          <p class="q-footer-title">Keep your files at home.</p>
          <p>Free and open source for Windows, macOS and Linux.</p>
        </div>
        <a class="q-button q-button-mint" :href="withBase('/start.html')"><Icon name="download" :size="18" />Get QuireHut</a>
      </div>
      <div class="q-footer-links">
        <div class="q-footer-brand">
          <img :src="withBase('/quirehut.png')" alt="" width="44" height="44">
          <strong>QuireHut</strong>
          <p>Desktop tools for PDFs, pictures, data and media that work offline.</p>
        </div>
        <div v-for="section in sections" :key="section.id">
          <strong>{{ section.text }}</strong>
          <a v-for="[, title, , link] in section.items.slice(0, 4)" :key="link" :href="withBase(href(link))">{{ title }}</a>
        </div>
      </div>
      <p class="q-footer-legal">
        <span>© 2026 QuireHut</span>
        <a :href="repo + '/blob/main/LICENSE'">Apache 2.0 licence</a>
        <a :href="repo">Source on GitHub</a>
        <a :href="repo + '/releases/latest'">Latest release</a>
        <a :href="withBase('/download-safety.html')">Download safety</a>
        <a :href="repo + '/issues/new/choose'">Report a problem / Feedback</a>
        <a :href="repo + '/security/advisories/new'">Security</a>
      </p>
    </div>
  </footer>
</template>
