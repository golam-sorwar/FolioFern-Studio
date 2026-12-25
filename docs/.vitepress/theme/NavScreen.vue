<script setup>
import { inject } from 'vue'
import { withBase } from 'vitepress'
import ChevronIcon from './ChevronIcon.vue'
import { href, sections } from './nav.js'

const close = inject('close-screen')
</script>

<template>
  <nav class="q-screen" aria-label="Main">
    <a class="q-nav-download" :href="withBase('/start.html')" @click="close">Download QuireHut</a>
    <details v-for="section in sections" :key="section.id">
      <summary>{{ section.text }}<ChevronIcon :size="16" /></summary>
      <a v-for="[title, , link] in section.items" :key="link" :href="withBase(href(link))" @click="close">
        {{ title }}
      </a>
    </details>
  </nav>
</template>
