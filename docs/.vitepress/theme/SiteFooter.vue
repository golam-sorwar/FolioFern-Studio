<script setup>
import { onBeforeUnmount, ref } from 'vue'
import { withBase } from 'vitepress'
import Icon from './Icon.vue'
import { href, sections } from './nav.js'

const repo = 'https://github.com/golam-sorwar/QuireHut'
const supportEmail = 'info@golamsorwar.com'
const copyStatus = ref('')
let copyTimer

async function copyEmail() {
  clearTimeout(copyTimer)
  try {
    await navigator.clipboard.writeText(supportEmail)
    copyStatus.value = 'Copied'
  } catch {
    copyStatus.value = 'Select the email to copy it'
  }
  copyTimer = setTimeout(() => {
    copyStatus.value = ''
  }, 2500)
}

onBeforeUnmount(() => clearTimeout(copyTimer))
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
          <a v-for="[, title, , link] in section.items.slice(0, section.id === 'developers' ? 6 : 4)" :key="link" :href="withBase(href(link))">{{ title }}</a>
        </div>
      </div>
      <div class="q-footer-support">
        <span>Feedback &amp; support:</span>
        <a class="q-footer-email" :href="`mailto:${supportEmail}`">{{ supportEmail }}</a>
        <button type="button" class="q-footer-copy" :aria-label="`Copy ${supportEmail}`" @click="copyEmail">
          <Icon name="copy" :size="14" />
          <span aria-live="polite">{{ copyStatus || 'Copy' }}</span>
        </button>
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

<style scoped>
.q-footer-support {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 12px;
  padding: 16px 0 14px;
  border-top: 1px solid #ffffff2e;
  font-size: 13.5px;
  color: #d3eede;
}
.q-footer-email {
  color: #fff;
  font-weight: 600;
  text-decoration: underline;
  text-underline-offset: 3px;
  user-select: all;
}
.q-footer-email:hover {
  color: var(--q-mint);
}
.q-footer-copy {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 30px;
  padding: 0 10px;
  border: 1px solid #ffffff4d;
  border-radius: 999px;
  background: #ffffff14;
  color: #fff;
  font-size: 12.5px;
  font-weight: 600;
  cursor: pointer;
}
.q-footer-copy:hover {
  background: #ffffff26;
  border-color: var(--q-mint);
}
.q-footer-copy:focus-visible {
  outline: 3px solid var(--q-mint);
  outline-offset: 2px;
}
.q-footer-legal {
  padding-top: 14px;
  border-top: 1px solid #ffffff1a;
}
</style>
