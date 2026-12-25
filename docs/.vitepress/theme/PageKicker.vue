<script setup>
import { computed } from 'vue'
import { useData } from 'vitepress'
import Icon from './Icon.vue'

const kickers = {
  help: ['book', 'Manual'],
  tools: ['layers', 'Guides'],
  developers: ['code', 'For developers'],
  'developer-tools': ['code', 'Desktop guide'],
  privacy: ['lock', 'Trust'],
  start: ['download', 'Get the app']
}
const { page } = useData()
const kicker = computed(() => kickers[page.value.relativePath.replace(/\.md$/, '')])
</script>

<template>
  <p v-if="kicker" class="q-kicker"><Icon :name="kicker[0]" :size="16" />{{ kicker[1] }}</p>
</template>
