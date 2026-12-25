<script setup>
import Icon from './Icon.vue'

// The four pieces are those of the logo, drawn so large that the words stand inside the house.
// Files drift down both sides and slip behind the window: [name, icon, colour, position, seconds, start].
const sheets = [
  ['PDF', 'pdf', 'forest', '5%', 15, 0],
  ['JPG', 'image', 'amber', '14%', 19, -8],
  ['CSV', 'table', 'navy', '9%', 17, -13],
  ['MP4', 'media', 'forest', '2%', 21, -17],
  ['EML', 'mail', 'amber', '92%', 16, -4],
  ['XLSX', 'table', 'forest', '83%', 18, -11],
  ['MD', 'text', 'navy', '88%', 20, -16],
  ['PNG', 'image', 'forest', '95%', 22, -9]
]
</script>

<template>
  <div class="q-house" aria-hidden="true">
    <svg viewBox="214 508 852 580" fill="none">
      <g class="q-piece q-piece-1"><path fill="#0d5c36" d="M214 467 624 168V405L483 508Q427 550 427 624H214Z" /><path class="q-sheen" fill="#4ed98a" d="M214 467 489 266Q427 324 427 410V624H214Z" /></g>
      <g class="q-piece q-piece-2"><path fill="#4ed98a" d="M656 168 1066 467V624H853Q853 550 797 508L656 405Z" /><path class="q-sheen" fill="#fff" d="M1066 467 791 266Q853 324 853 410V624H1066Z" /></g>
      <g class="q-piece q-piece-3"><path fill="#1b263b" d="M214 656H427V1088H379A165 165 0 0 1 214 923Z" /><path class="q-sheen" fill="#fff" d="M214 727Q232 874 427 890V1088H379A165 165 0 0 1 214 923Z" /></g>
      <g class="q-piece q-piece-4"><path fill="#f09a00" d="M853 656H1066Q1066 960 853 1088Z" /><path class="q-sheen" fill="#c77400" d="M853 790 1010 936Q950 1030 853 1088Z" /></g>
    </svg>
    <span
      v-for="[name, icon, colour, left, seconds, start] in sheets"
      :key="name"
      class="q-sheet"
      :class="'is-' + colour"
      :style="{ left, animationDuration: seconds + 's', animationDelay: start + 's' }"
    ><Icon :name="icon" :size="24" />{{ name }}</span>
  </div>
</template>
