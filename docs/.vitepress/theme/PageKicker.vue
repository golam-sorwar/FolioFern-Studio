<script setup>
import { computed } from 'vue'
import { useData } from 'vitepress'

const kickers = {
  help: 'Manual',
  tools: 'Guides',
  developers: 'For developers',
  privacy: 'Trust',
  start: 'Get the app'
}
const { page } = useData()
const kicker = computed(() => kickers[page.value.relativePath.replace(/\.md$/, '')])
</script>

<template>
  <p v-if="kicker" class="q-kicker">{{ kicker }}</p>
</template>
