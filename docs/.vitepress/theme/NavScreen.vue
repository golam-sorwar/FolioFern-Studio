<script setup>
import { inject } from 'vue'
import { withBase } from 'vitepress'
import Icon from './Icon.vue'
import { href, sections } from './nav.js'

const close = inject('close-screen')
</script>

<template>
  <nav class="q-screen" aria-label="Main">
    <a class="q-nav-download" :href="withBase('/start.html')" @click="close"><Icon name="download" :size="16" />Download QuireHut</a>
    <details v-for="section in sections" :key="section.id">
      <summary>{{ section.text }}<Icon name="chevron" :size="16" /></summary>
      <a v-for="[icon, title, , link] in section.items" :key="link" :href="withBase(href(link))" @click="close">
        <Icon :name="icon" :size="18" />{{ title }}
      </a>
    </details>
  </nav>
</template>
