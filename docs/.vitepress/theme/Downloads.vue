<script setup>
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { withBase } from 'vitepress'
import Icon from './Icon.vue'
import release from '../release-assets.json'

const downloadBase = 'https://github.com/golam-sorwar/QuireHut/releases/latest/download/'
const feedbackUrl = 'https://github.com/golam-sorwar/QuireHut/issues/new/choose'
const discussionsUrl = 'https://github.com/golam-sorwar/QuireHut/discussions'
const supportEmail = 'info@golamsorwar.com'
const copyStatus = ref('')
let copyTimer

async function copyEmail() {
  clearTimeout(copyTimer)
  try {
    await navigator.clipboard.writeText(supportEmail)
    copyStatus.value = 'Copied'
  } catch {
    copyStatus.value = 'Select the email to copy it'
  }
  copyTimer = setTimeout(() => {
    copyStatus.value = ''
  }, 2500)
}

onBeforeUnmount(() => clearTimeout(copyTimer))

const sizeOf = file => release.assets[file]?.size || ''
const sizeRange = computed(() => {
  const sizes = Object.values(release.assets).map(asset => Math.round(asset.bytes / 1_000_000))
  return `${Math.min(...sizes)}–${Math.max(...sizes)} MB`
})

const platforms = [
  {
    name: 'Windows',
    requirements: 'Windows 10 or 11 · 64-bit (x64)',
    icon: 'M3 4l8-1v8H3zm10-1 8-1v9h-8zM3 13h8v8l-8-1zm10 0h8v9l-8-1z',
    files: [
      {
        label: 'Windows x64',
        file: 'QuireHut-windows-x64-setup.exe',
        steps: 'Run the installer and follow the steps. Larger because it includes the Windows browser display component.'
      }
    ]
  },
  {
    name: 'macOS',
    requirements: 'macOS 12 or later',
    icon: 'M2 3h20v15H2zM3 14h18M10 18l-1 3h6l-1-3M7 21h10',
    files: [
      {
        label: 'Mac · Apple silicon',
        file: 'QuireHut-macos-apple-silicon.dmg',
        steps: 'M1 or later.'
      },
      {
        label: 'Mac · Intel',
        file: 'QuireHut-macos-intel.dmg',
        steps: 'Intel processor.'
      }
    ]
  },
  {
    name: 'Linux',
    requirements: '64-bit (x64)',
    icon: 'M2 3h20v18H2zM6 8l4 4-4 4m7 0h5',
    files: [
      {
        label: 'Ubuntu / Debian (.deb)',
        file: 'QuireHut-linux-x64.deb',
        steps: 'Ubuntu 24.04 or Debian 13 and later. Open with the package installer.'
      },
      {
        label: 'Linux AppImage',
        file: 'QuireHut-linux-x64.AppImage',
        steps: 'Other recent 64-bit Linux distributions. Allow execution in file properties, then open it.'
      }
    ],
    optional: {
      label: 'Optional graphical setup (.tar.gz)',
      file: 'QuireHut-linux-x64-setup.tar.gz',
      steps: 'Optional self-contained setup archive for 64-bit Linux with GTK 3 and Python 3 (PyGObject). Extract it and run the installer inside.'
    }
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
    <div class="release-bar">
      <div class="release-meta">
        <span class="release-badge">{{ release.tag }}</span>
        <span>Published {{ release.publishedAt }}</span>
        <a :href="release.releaseUrl">Release notes</a>
      </div>
      <p v-if="suggested === 'mobile'">QuireHut runs on desktop computers. Open this page on your computer to install it.</p>
      <p v-else>Choose your computer to download the latest release from GitHub. Downloads for {{ release.tag }} are {{ sizeRange }} and include offline document and media tools.</p>
    </div>

    <div class="safety-notice" role="note" aria-label="Before you open the installer">
      <strong>Before you open it: installers are not code-signed yet</strong>
      <p>
        Windows and macOS may show an unknown publisher warning the first time you open QuireHut.
        Check that you downloaded from the official GitHub release, then follow the steps in the
        <a :href="withBase('/download-safety.html')">download safety guide</a> or verify the file against
        <a :href="release.checksumsUrl">SHA256SUMS.txt</a>.
      </p>
    </div>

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
        Check <strong>Apple menu → About This Mac</strong>. Choose Apple silicon for an Apple chip (M1 or later) or Intel for an Intel processor.
      </p>
      <div class="options">
        <div v-for="item in os.files" :key="item.file">
          <a :href="downloadBase + item.file" :aria-label="`Download ${item.label} (${sizeOf(item.file)})`">
            <svg width="18" height="18" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" fill="none" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M12 3v12m-5-5 5 5 5-5M4 16v5h16v-5" />
            </svg>
            <span>Download {{ item.label }}</span>
            <span class="size">{{ sizeOf(item.file) }}</span>
          </a>
          <span class="filename">{{ item.file }}</span>
          <p v-if="item.steps">{{ item.steps }}</p>
        </div>
      </div>
      <div v-if="os.optional" class="optional-option">
        <div class="optional-copy">
          <strong>{{ os.optional.label }}</strong>
          <p>{{ os.optional.steps }}</p>
          <span class="filename optional-filename">{{ os.optional.file }}</span>
        </div>
        <a class="optional-link" :href="downloadBase + os.optional.file" :aria-label="`Download archive · ${sizeOf(os.optional.file)} — ${os.optional.label}`">
          Download archive · {{ sizeOf(os.optional.file) }}
        </a>
      </div>
      <p v-if="os.name === 'macOS'">Open the disk image and drag QuireHut to <strong>Applications</strong>. Launch it from there.</p>
    </section>

    <div class="testing-note">
      <p>
        <strong>Testing status:</strong> Linux has had the most hands-on testing so far. Windows and Mac installers passed automated checks. Feedback from those platforms is welcome.
        If something feels wrong or gets blocked, <a :href="feedbackUrl">open an issue</a>, join <a :href="discussionsUrl">GitHub Discussions</a>, or email
        <a class="email-link" :href="`mailto:${supportEmail}`">{{ supportEmail }}</a>
        <button type="button" class="copy-email" :aria-label="`Copy ${supportEmail}`" @click="copyEmail">
          <Icon name="copy" :size="13" />
          <span aria-live="polite">{{ copyStatus || 'Copy' }}</span>
        </button>
        (no GitHub account needed; use made-up example files only, never private documents).
      </p>
    </div>
  </div>
</template>

<style scoped>
.release-bar {
  margin: 0 0 14px;
  padding: 16px 18px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 16px;
  background: var(--vp-c-bg-soft);
  color: var(--vp-c-text-2);
  font-size: 14px;
}
.release-bar p { margin: 8px 0 0; line-height: 1.55 }
.release-meta { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 14px; font-weight: 600; color: var(--vp-c-text-1) }
.release-badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 10px;
  border-radius: 999px;
  background: var(--vp-c-brand-3);
  color: #fff;
  font-size: 13px;
  font-weight: 700;
}
.release-meta a { color: var(--vp-c-brand-1); text-decoration: underline; text-underline-offset: 2px }

.safety-notice {
  margin: 0 0 16px;
  padding: 16px 18px;
  border: 1px solid color-mix(in srgb, var(--q-amber) 55%, var(--vp-c-divider));
  border-left: 4px solid var(--q-amber);
  border-radius: 14px;
  background: color-mix(in srgb, var(--q-amber) 8%, var(--vp-c-bg));
  color: var(--vp-c-text-1);
  font-size: 14px;
}
.safety-notice strong { display: block; margin-bottom: 4px; color: var(--q-amber-deep) }
.safety-notice p { margin: 0; line-height: 1.55; color: var(--vp-c-text-2) }
.safety-notice a { color: var(--vp-c-brand-1); font-weight: 600; text-decoration: underline; text-underline-offset: 2px }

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
  flex-wrap: wrap;
  align-items: center;
  justify-content: center;
  gap: 6px 8px;
  padding: 10px 14px;
  min-height: 44px;
  background: var(--vp-c-brand-3);
  color: #fff;
  border-radius: 999px;
  font-weight: 650;
  line-height: 1.35;
  text-align: center;
  text-decoration: none;
  transition: none;
}
.options a:hover { color: #fff; background: #0a4c2d; text-decoration: underline }
.dark .options a:hover { color: #0e1626; background: var(--vp-c-brand-2) }
.options a:focus-visible, .optional-link:focus-visible { outline: 2px solid var(--vp-c-brand-1); outline-offset: 2px }
.options svg { flex: none }
.size {
  padding: 1px 8px;
  border-radius: 999px;
  background: #ffffff2e;
  font-size: 12.5px;
  font-weight: 600;
  white-space: nowrap;
}
.filename { display: block; font-size: 13px; margin-top: 6px; overflow-wrap: anywhere; text-align: center }

.optional-option {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 12px 16px;
  margin-top: 16px;
  padding-top: 14px;
  border-top: 1px dashed var(--vp-c-divider);
}
.optional-copy { flex: 1 1 260px }
.optional-copy strong { color: var(--vp-c-text-1); font-size: 14px }
.optional-copy p { margin: 4px 0 0; font-size: 13.5px }
.optional-filename { text-align: left; margin-top: 4px }
.optional-link {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-height: 40px;
  padding: 8px 16px;
  border: 1px solid var(--vp-c-brand-1);
  border-radius: 999px;
  color: var(--vp-c-brand-1);
  font-weight: 600;
  font-size: 13.5px;
  text-decoration: none;
  white-space: nowrap;
}
.optional-link:hover { background: var(--vp-c-brand-soft); text-decoration: underline }

.testing-note {
  margin: 16px 0 0;
  padding: 14px 16px;
  border-radius: 14px;
  border: 1px solid var(--vp-c-divider);
  background: var(--vp-c-bg-soft);
  color: var(--vp-c-text-2);
  font-size: 13.5px;
  line-height: 1.55;
}
.testing-note p { margin: 0 }
.testing-note strong { color: var(--vp-c-text-1) }
.testing-note a { color: var(--vp-c-brand-1); font-weight: 600; text-decoration: underline; text-underline-offset: 2px }
.email-link { user-select: all }
.copy-email {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-height: 26px;
  margin: 0 4px 0 6px;
  padding: 0 9px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 999px;
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font-size: 12px;
  font-weight: 600;
  line-height: 1;
  vertical-align: middle;
  cursor: pointer;
}
.copy-email:hover { border-color: var(--vp-c-brand-1); background: var(--vp-c-brand-soft) }
.copy-email:focus-visible { outline: 2px solid var(--vp-c-brand-1); outline-offset: 2px }
</style>
