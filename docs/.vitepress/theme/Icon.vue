<script setup>
const paths = {
  book: 'M4 4h6a2 2 0 0 1 2 2v14a3 3 0 0 0-3-2H4zM20 4h-6a2 2 0 0 0-2 2v14a3 3 0 0 1 3-2h5z',
  keys: 'M3 6h18v12H3zM7 10h1m3 0h1m3 0h2M8 14h8',
  help: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3q-1 .5-1 1.7m0 3v.1',
  pdf: 'M14 3H6v18h12V7zm0 0v4h4M9 12h6m-6 4h6',
  sign: 'M3 17l1-4L15 2l4 4L8 17l-5 1zM12 5l4 4M3 22h18',
  image: 'M3 4h18v16H3zM3 16l5-5 5 5 3-3 5 5M15 8.5v.1',
  scan: 'M3 8V3h5m8 0h5v5m0 8v5h-5m-8 0H3v-5M8 9h8m-4 0v7',
  table: 'M3 4h18v16H3zM3 9h18M3 14h18M12 4v16',
  text: 'M4 3h16v18H4zM8 8h8M8 12h8M8 16h4',
  media: 'M3 5h18v14H3zM10 9l5 3-5 3z',
  mail: 'M3 5h18v14H3zM3 6l9 7 9-7',
  terminal: 'M3 4h18v16H3zM7 9l3 3-3 3m6 0h4',
  layers: 'M12 3l9 5-9 5-9-5zM3 13l9 5 9-5',
  code: 'M8 7l-5 5 5 5m8-10l5 5-5 5M14 4l-4 16',
  gauge: 'M4 18a9 9 0 1 1 16 0M12 14l4-5',
  lock: 'M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0v3',
  shield: 'M12 3l8 3v6c0 5-4 8-8 9-4-1-8-4-8-9V6zM9 12l2 2 4-4',
  disk: 'M4 5c0-3 16-3 16 0v14c0 3-16 3-16 0zM4 5c0 3 16 3 16 0M4 12c0 3 16 3 16 0',
  globe: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M3 12h18M12 3c5 5 5 13 0 18-5-5-5-13 0-18',
  share: 'M12 16V3m-5 5 5-5 5 5M5 13v8h14v-8',
  download: 'M12 3v12m-5-5 5 5 5-5M4 16v5h16v-5',
  search: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14M16 16l5 5',
  close: 'M6 6l12 12M18 6L6 18',
  arrow: 'M5 12h14m-5-5 5 5-5 5',
  chevron: 'M6 9l6 6 6-6',
  pause: 'M9 6v12m6-12v12',
  play: 'M8 5l11 7-11 7z',
  copy: 'M9 9h11v11H9zM5 15H4V4h11v1',
  pen: 'M4 20l1-5L16 4l4 4L9 19zM13 7l4 4',
  record: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6',
  chat: 'M4 4h16v12h-8l-5 4v-4H4z'
}
defineProps({ name: { type: String, required: true }, size: { type: Number, default: 20 } })
</script>

<template>
  <svg class="q-icon" :width="size" :height="size" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path :d="paths[name]" />
  </svg>
</template>
