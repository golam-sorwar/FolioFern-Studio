<script setup>
import { computed } from 'vue'
import { useData, withBase } from 'vitepress'
import Icon from './Icon.vue'
import { href } from './nav.js'

// Shortcuts under the heading of the four main sections. Every claim here is made again in the page itself.
const pages = {
  help: [
    ['pdf', 'Edit a PDF', 'Change text, pages and pictures', '/help#edit-a-pdf'],
    ['image', 'Compress a picture', 'Smaller files with a preview', '/help#compress-a-picture'],
    ['text', 'Markdown Studio', 'Write, preview and export', '/help#markdown-studio'],
    ['table', 'Data Studio', 'Find what changed', '/help#data-studio']
  ],
  tools: [
    ['pdf', 'Compress to 500 KB', 'For portals with an upload limit', '/tools#compress-a-pdf-to-500-kb'],
    ['sign', 'Fill and sign', 'No printer needed', '/tools#fill-and-sign-a-pdf'],
    ['scan', 'Searchable scans', 'Find names and numbers', '/tools#make-a-scan-searchable'],
    ['table', 'Compare spreadsheets', 'Orders against payments', '/tools#compare-spreadsheets-offline']
  ],
  developers: [
    ['mail', 'Email Sandbox', 'Capture test mail locally', '/developer-tools#test-emails-locally'],
    ['terminal', 'Command line', 'Automate with quirehut-cli', '/cli'],
    ['layers', 'Architecture', 'Rust, Tauri and Vue', '/architecture'],
    ['code', 'Contribute', 'Build it and send a fix', '/developers#choose-a-first-contribution']
  ],
  privacy: [
    ['lock', 'No account', 'Nothing to sign up for', '/privacy#before-opening-sensitive-material'],
    ['disk', 'On your disk', 'Know what is kept, and clear it', '/privacy#what-can-remain-on-disk'],
    ['globe', 'Network off by default', 'Update checks are your choice', '/privacy#network-access'],
    ['share', 'Share safely', 'Redact, save, then verify', '/privacy#share-a-file-safely']
  ]
}
const { page } = useData()
const cards = computed(() => pages[page.value.relativePath.replace(/\.md$/, '')])
</script>

<template>
  <ul v-if="cards" class="q-cards">
    <li v-for="[icon, title, detail, link] in cards" :key="link">
      <a :href="withBase(href(link))">
        <span class="q-chip"><Icon :name="icon" /></span>
        <strong>{{ title }}</strong>
        <small>{{ detail }}</small>
      </a>
    </li>
  </ul>
</template>
