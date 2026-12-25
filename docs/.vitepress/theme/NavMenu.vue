<script setup>
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useData, useRoute, withBase } from 'vitepress'
import Icon from './Icon.vue'
import { href, sections } from './nav.js'

const { page } = useData()
const route = useRoute()
const name = computed(() => page.value.relativePath.replace(/\.md$/, ''))
const open = ref('')
const root = ref()

const show = id => { open.value = id }
const hide = () => { open.value = '' }
const toggle = id => { open.value = open.value === id ? '' : id }
watch(() => [route.path, route.hash], hide)

function hover(event, id) {
  if (event.pointerType === 'mouse') show(id)
}
function leave(event) {
  if (event.pointerType === 'mouse') hide()
}
function focusOut(event) {
  if (!event.currentTarget.contains(event.relatedTarget)) hide()
}
function escape(event) {
  if (event.key !== 'Escape' || !open.value) return
  root.value.querySelector(`[aria-controls="q-panel-${open.value}"]`)?.focus()
  hide()
}
function outside(event) {
  if (!root.value.contains(event.target)) hide()
}
onMounted(() => {
  document.addEventListener('keydown', escape)
  document.addEventListener('pointerdown', outside)
})
onUnmounted(() => {
  document.removeEventListener('keydown', escape)
  document.removeEventListener('pointerdown', outside)
})
</script>

<template>
  <nav ref="root" class="q-nav" aria-label="Main">
    <div
      v-for="section in sections"
      :key="section.id"
      class="q-nav-item"
      :class="{ open: open === section.id, active: section.pages.includes(name) }"
      @pointerenter="hover($event, section.id)"
      @pointerleave="leave"
      @focusout="focusOut"
    >
      <a class="q-nav-link" :href="withBase(href(section.link))" :aria-current="name === section.link.slice(1) ? 'page' : undefined">{{ section.text }}</a>
      <button
        type="button"
        class="q-nav-toggle"
        :aria-expanded="open === section.id"
        :aria-controls="'q-panel-' + section.id"
        :aria-label="section.text + ' menu'"
        @click="toggle(section.id)"
      ><Icon name="chevron" :size="14" /></button>
      <div :id="'q-panel-' + section.id" class="q-panel">
        <div class="q-panel-card">
          <p class="q-panel-summary">{{ section.summary }}</p>
          <ul>
            <li v-for="[icon, title, detail, link] in section.items" :key="link">
              <a :href="withBase(href(link))" @click="hide">
                <span class="q-chip"><Icon :name="icon" /></span>
                <span><strong>{{ title }}</strong><small>{{ detail }}</small></span>
              </a>
            </li>
          </ul>
        </div>
      </div>
    </div>
    <a class="q-nav-download" :href="withBase('/start.html')"><Icon name="download" :size="16" />Download</a>
  </nav>
</template>
