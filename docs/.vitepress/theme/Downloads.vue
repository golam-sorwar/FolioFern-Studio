<script setup>
import { onMounted, ref } from 'vue'

const release = 'https://github.com/golam-sorwar/QuireHut/releases/latest/download/'
const platforms = [
  {
    name: 'Windows',
    requirements: 'Windows 10 or 11 · x64',
    icon: 'M3 4l8-1v8H3zm10-1 8-1v9h-8zM3 13h8v8l-8-1zm10 0h8v9l-8-1z',
    files: [
      ['Windows x64', 'QuireHut-windows-x64-setup.exe', 'Run the installer and follow the steps.']
    ]
  },
  {
    name: 'macOS',
    requirements: 'macOS 12 or later',
    icon: 'M2 3h20v15H2zM3 14h18M10 18l-1 3h6l-1-3M7 21h10',
    files: [
      ['Mac · Apple silicon', 'QuireHut-macos-apple-silicon.dmg'],
      ['Mac · Intel', 'QuireHut-macos-intel.dmg']
    ]
  },
  {
    name: 'Linux',
    requirements: 'x64',
    icon: 'M2 3h20v18H2zM6 8l4 4-4 4m7 0h5',
    files: [
      ['Ubuntu / Debian', 'QuireHut-linux-x64.deb', 'Ubuntu 24.04 or Debian 13 and later. Open with the package installer.'],
      ['Linux AppImage', 'QuireHut-linux-x64.AppImage', 'Other recent Linux distributions. Allow execution in the file properties, then open it.']
    ]
  }
]

const suggested = ref('')
onMounted(() => {
  const agent = navigator.userAgent
  if (/Android|Mobile|iPhone|iPad|iPod/i.test(agent) || (/Macintosh/.test(agent) && navigator.maxTouchPoints > 1)) {
    suggested.value = 'mobile'
  } else if (/Windows NT/.test(agent)) suggested.value = 'Windows'
  else if (/Macintosh/.test(agent)) suggested.value = 'macOS'
  else if (/Linux/.test(agent)) suggested.value = 'Linux'
})
</script>

<template>
  <div class="downloads">
    <p v-if="suggested === 'mobile'">QuireHut runs on desktop computers. Open this page on your computer to install it.</p>
    <p v-else>Choose your computer to download the latest desktop release from GitHub.</p>
    <section v-for="os in platforms" :key="os.name" :aria-label="os.name" :class="{ suggested: suggested === os.name }">
      <div class="platform">
        <svg width="22" height="22" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.6" fill="none" stroke-linejoin="round" aria-hidden="true">
          <path :d="os.icon" />
        </svg>
        <strong>{{ os.name }}</strong>
        <span>{{ os.requirements }}</span>
        <small v-if="suggested === os.name">Likely match</small>
      </div>
      <p v-if="os.name === 'macOS'">
        Check <strong>Apple menu → About This Mac</strong>. Choose Apple silicon for an Apple chip or Intel for an Intel processor.
      </p>
      <div class="options">
        <div v-for="[label, file, steps] in os.files" :key="file">
          <a :href="release + file">
            <svg width="18" height="18" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" fill="none" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M12 3v12m-5-5 5 5 5-5M4 16v5h16v-5" />
            </svg>
            Download {{ label }}
          </a>
          <span class="filename">{{ file }}</span>
          <p v-if="steps">{{ steps }}</p>
        </div>
      </div>
      <p v-if="os.name === 'macOS'">Open the disk image and drag QuireHut to <strong>Applications</strong>. Launch it from there.</p>
    </section>
  </div>
</template>

<style scoped>
.downloads section {
  border: 1px solid var(--vp-c-divider);
  border-radius: 18px;
  padding: 22px;
  margin: 14px 0;
  color: var(--vp-c-text-2);
  font-size: 14px;
}
.downloads section.suggested { border-color: var(--vp-c-brand-1); background: var(--vp-c-brand-soft) }
.downloads section p { line-height: 1.55; margin: 8px 0 0 }
.platform { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 10px }
.platform svg { color: var(--vp-c-brand-1) }
.platform strong { font-size: 18px; color: var(--vp-c-text-1) }
.platform small { margin-left: auto; font-size: 13px; font-weight: 600; color: var(--vp-c-brand-1) }
.options { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 240px), 1fr)); gap: 14px; margin-top: 14px }
.options a {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 10px;
  min-height: 44px;
  background: var(--vp-c-brand-3);
  color: white;
  border-radius: 999px;
  font-weight: 650;
  line-height: 1.4;
  text-align: center;
  text-decoration: none;
}
.options a:hover { color: white; text-decoration: underline }
.options svg { flex: none }
.filename { display: block; font-size: 13px; margin-top: 6px; overflow-wrap: anywhere; text-align: center }
</style>
