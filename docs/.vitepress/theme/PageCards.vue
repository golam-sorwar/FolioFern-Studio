<script setup>
import { computed } from 'vue'
import { useData, withBase } from 'vitepress'
import { href } from './nav.js'

// Shortcuts under the heading of the four main sections. Every claim here is made again in the page itself.
const pages = {
  help: [
    ['Edit a PDF', 'Change text, pages and pictures', '/help#edit-a-pdf'],
    ['Compress a picture', 'Smaller files with a preview', '/help#compress-a-picture'],
    ['Markdown Studio', 'Write, preview and export', '/help#markdown-studio'],
    ['Data Studio', 'Find what changed', '/help#data-studio']
  ],
  tools: [
    ['Compress to 500 KB', 'For portals with an upload limit', '/tools#compress-a-pdf-to-500-kb'],
    ['Fill and sign', 'No printer needed', '/tools#fill-and-sign-a-pdf'],
    ['Searchable scans', 'Find names and numbers', '/tools#make-a-scan-searchable'],
    ['Compare spreadsheets', 'Orders against payments', '/tools#compare-spreadsheets-offline']
  ],
  developers: [
    ['Email Sandbox', 'Capture test mail locally', '/tools#test-emails-locally'],
    ['Command line', 'Automate with quirehut-cli', '/cli'],
    ['Architecture', 'Rust, Tauri and Vue', '/architecture'],
    ['Contribute', 'Build it and send a fix', '/developers#choose-a-first-contribution']
  ],
  privacy: [
    ['No account', 'Nothing to sign up for', '/privacy#before-opening-sensitive-material'],
    ['On your disk', 'Know what is kept, and clear it', '/privacy#what-can-remain-on-disk'],
    ['Network off by default', 'Update checks are your choice', '/privacy#network-access'],
    ['Share safely', 'Redact, save, then verify', '/privacy#share-a-file-safely']
  ]
}
const { page } = useData()
const cards = computed(() => pages[page.value.relativePath.replace(/\.md$/, '')])
</script>

<template>
  <ul v-if="cards" class="q-cards">
    <li v-for="[title, detail, link] in cards" :key="link">
      <a :href="withBase(href(link))">
        <strong>{{ title }}</strong>
        <small>{{ detail }}</small>
      </a>
    </li>
  </ul>
</template>
