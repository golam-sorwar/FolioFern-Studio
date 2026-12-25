<script setup>
import localSearchIndex from '@localSearchIndex'
import MiniSearch from 'minisearch'
import { useData, useRouter, withBase } from 'vitepress'
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { technical } from '../audience.mjs'
import Icon from './Icon.vue'
import { href } from './nav.js'
import { excerpt, groups, pieces, preferTool } from './search.js'

const emit = defineEmits(['close'])
const { theme } = useData()
const router = useRouter()

const popular = [
  ['pdf', 'Compress a PDF', 'Meet the size limit of an upload form', '/tools#compress-a-pdf-to-500-kb'],
  ['sign', 'Fill and sign a PDF', 'Complete a form without printing it', '/tools#fill-and-sign-a-pdf'],
  ['scan', 'Make a scan searchable', 'Find words in scanned pages', '/tools#make-a-scan-searchable'],
  ['table', 'Compare spreadsheets', 'See missing and changed rows', '/tools#compare-spreadsheets-offline'],
  ['media', 'Convert or cut a video', 'Change the format or take out the sound', '/tools#convert-video-or-extract-audio'],
  ['download', 'Download and install', 'For Windows, macOS and Linux', '/start']
]

const dialog = ref()
const field = ref()
const list = ref()
const query = ref('')
const index = shallowRef()
const failed = ref(false)
const found = shallowRef([])
const answered = ref('')
const chosen = ref(0)

const wanted = computed(() => query.value.trim())
const rows = computed(() => wanted.value ? found.value.flatMap(group => group.rows) : popular.map(([, , , link]) => ({ id: withBase(href(link)) })))
const place = computed(() => new Map(rows.value.map((row, at) => [row.id, at])))
const nothing = computed(() => wanted.value && answered.value === wanted.value && !rows.value.length)
const said = computed(() => {
  if (failed.value) return 'Search could not be loaded.'
  if (!wanted.value || answered.value !== wanted.value) return ''
  return rows.value.length ? `${rows.value.length} ${rows.value.length === 1 ? 'result' : 'results'}` : 'No results'
})

function look() {
  if (!index.value || !wanted.value) return
  // Every word should be there. Only when that finds nothing, any of them will do.
  let hits = index.value.search(wanted.value, { combineWith: 'AND' })
  if (!hits.length) hits = index.value.search(wanted.value)
  found.value = groups(preferTool(hits, wanted.value), technical)
  answered.value = wanted.value
  chosen.value = 0
  nextTick(() => list.value?.scrollTo({ top: 0 }))
}
watch([wanted, index], look)
watch(wanted, now => { if (!now) chosen.value = 0 })

function move(step) {
  const count = rows.value.length
  if (!count) return
  chosen.value = (chosen.value + step + count) % count
  nextTick(() => list.value?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' }))
}

function open() {
  const row = rows.value[chosen.value]
  if (!row || (wanted.value && answered.value !== wanted.value)) return
  close()
  router.go(row.id)
}

function follow(event) {
  // A new tab leaves the search open.
  if (!event.ctrlKey && !event.metaKey && !event.shiftKey) close()
}

function clear() {
  query.value = ''
  field.value.focus()
}

// The dialog gives the focus back to where it was.
const close = () => dialog.value?.close()
const back = () => close()

onMounted(async () => {
  dialog.value.showModal()
  field.value.focus()
  // The back button of a phone closes the search instead of leaving the page.
  history.pushState(null, '', null)
  addEventListener('popstate', back)
  try {
    const options = theme.value.search.options.miniSearch
    const data = await localSearchIndex.root()
    index.value = MiniSearch.loadJSON(data.default, { fields: ['title', 'titles', 'text'], ...options.options, searchOptions: options.searchOptions })
  } catch {
    failed.value = true
  }
})
onBeforeUnmount(() => removeEventListener('popstate', back))
</script>

<template>
  <Teleport to="body">
    <dialog ref="dialog" class="q-search" aria-label="Search" @close="emit('close')" @click.self="close">
      <div class="q-search-box">
        <form class="q-search-bar" role="search" @submit.prevent="open">
          <Icon name="search" :size="22" />
          <input
            ref="field" v-model="query" type="text" role="combobox" aria-label="Search the guides" placeholder="Search the guides"
            aria-autocomplete="list" aria-controls="q-search-list" :aria-expanded="rows.length ? 'true' : 'false'"
            :aria-activedescendant="rows.length ? 'q-search-' + chosen : undefined"
            autocapitalize="off" autocomplete="off" autocorrect="off" spellcheck="false" enterkeyhint="go" maxlength="64"
            @keydown.down.prevent="move(1)" @keydown.up.prevent="move(-1)"
          >
          <button v-if="query" type="button" class="q-search-clear" @click="clear">Clear</button>
          <button type="button" class="q-search-close" aria-label="Close search" @click="close"><kbd aria-hidden="true">esc</kbd><Icon name="close" :size="20" /></button>
        </form>

        <p class="visually-hidden" role="status">{{ said }}</p>

        <div ref="list" class="q-search-list">
          <p v-if="failed" class="q-search-none"><strong>Search could not be loaded</strong>Check your connection and reload the page.</p>
          <div v-else-if="nothing" class="q-search-none">
            <Icon name="search" :size="28" />
            <strong>Nothing found for “{{ wanted }}”</strong>
            Try fewer or simpler words, or look in the <a :href="withBase('/help.html')" @click="follow">user manual</a>.
          </div>
          <p v-else-if="wanted && !index" class="q-search-wait">Searching…</p>
          <div v-show="rows.length && !failed" id="q-search-list" role="listbox" aria-label="Results">
            <div v-if="!wanted" role="group" aria-labelledby="q-search-popular">
              <p id="q-search-popular" class="q-search-group">Popular guides</p>
              <a
                v-for="([icon, title, hint, link], at) in popular" :id="'q-search-' + at" :key="link" role="option" tabindex="-1"
                class="q-search-row" :href="withBase(href(link))" :aria-selected="chosen === at" @click="follow" @mousemove="chosen = at"
              >
                <span class="q-chip"><Icon :name="icon" /></span>
                <span class="q-search-text"><b>{{ title }}</b><span>{{ hint }}</span></span>
                <Icon class="q-search-go" name="arrow" :size="18" />
              </a>
            </div>
            <template v-else>
              <div v-for="group in found" :key="group.page" role="group" :aria-labelledby="'q-search-of-' + group.page">
                <p :id="'q-search-of-' + group.page" class="q-search-group"><Icon :name="group.icon" :size="16" />{{ group.name }}<em v-if="group.technical">Technical</em></p>
                <a
                  v-for="row in group.rows" :id="'q-search-' + place.get(row.id)" :key="row.id" role="option" tabindex="-1"
                  class="q-search-row" :href="row.id" :aria-selected="chosen === place.get(row.id)" @click="follow" @mousemove="chosen = place.get(row.id)"
                >
                  <span class="q-search-text">
                    <b><template v-for="(part, n) in pieces(row.title, row.terms)" :key="n"><mark v-if="part.hit">{{ part.text }}</mark><template v-else>{{ part.text }}</template></template></b>
                    <span v-if="row.text"><template v-for="(part, n) in pieces(excerpt(row.text, row.terms), row.terms)" :key="n"><mark v-if="part.hit">{{ part.text }}</mark><template v-else>{{ part.text }}</template></template></span>
                  </span>
                  <Icon class="q-search-go" name="arrow" :size="18" />
                </a>
              </div>
            </template>
          </div>
        </div>

        <p class="q-search-keys" aria-hidden="true"><span><kbd>↑</kbd><kbd>↓</kbd> move</span><span><kbd>↵</kbd> open</span><span><kbd>esc</kbd> close</span></p>
      </div>
    </dialog>
  </Teleport>
</template>
