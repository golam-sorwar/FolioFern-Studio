import DefaultTheme from 'vitepress/theme'
import { defineAsyncComponent, h, inject, onMounted, onUnmounted } from 'vue'
import NavMenu from './NavMenu.vue'
import NavScreen from './NavScreen.vue'
import PageCards from './PageCards.vue'
import PageKicker from './PageKicker.vue'
import SiteFooter from './SiteFooter.vue'
import TechnicalNote from './TechnicalNote.vue'
import './style.css'

// The mobile menu covers the page. Dismiss it when focus leaves the header.
const MobileMenuFocus = {
  setup() {
    const close = inject('close-screen')
    function escape(event) {
      if (event.key !== 'Escape') return
      close()
      document.querySelector('.VPNavBarHamburger')?.focus()
    }
    function leave(event) {
      if (!event.target.closest('.VPNav')) close()
    }
    onMounted(() => {
      document.addEventListener('keydown', escape)
      document.addEventListener('focusin', leave)
    })
    onUnmounted(() => {
      document.removeEventListener('keydown', escape)
      document.removeEventListener('focusin', leave)
    })
    return () => null
  }
}

// After an update of the site, a page that is still open asks for files that are gone, and search
// would do nothing. Load the new version once, and open search again if that was wanted.
const UPDATED = 'quirehut-updated'
const SEARCH = 'quirehut-open-search'
function followUpdate(event) {
  try {
    if (Date.now() - Number(sessionStorage.getItem(UPDATED)) < 30_000) return
    sessionStorage.setItem(UPDATED, String(Date.now()))
    if (/SearchBox|localSearch/.test(String(event.payload))) sessionStorage.setItem(SEARCH, '1')
  } catch {
    // Without storage, a second failure could not be told from the first.
    return
  }
  event.preventDefault()
  location.reload()
}

export default {
  extends: DefaultTheme,
  setup() {
    onMounted(() => {
      window.addEventListener('vite:preloadError', followUpdate)
      try {
        if (!sessionStorage.getItem(SEARCH)) return
        sessionStorage.removeItem(SEARCH)
        document.querySelector('.VPNavBarSearch button')?.click()
      } catch {
        // The search button still works.
      }
    })
    onUnmounted(() => window.removeEventListener('vite:preloadError', followUpdate))
  },
  Layout: () => h(DefaultTheme.Layout, null, {
    'nav-bar-content-before': () => h(NavMenu),
    'nav-screen-content-before': () => [h(MobileMenuFocus), h(NavScreen)],
    'layout-bottom': () => h(SiteFooter)
  }),
  enhanceApp({ app, router }) {
    app.component('Welcome', defineAsyncComponent(() => import('./Welcome.vue')))
    app.component('Downloads', defineAsyncComponent(() => import('./Downloads.vue')))
    app.component('PageKicker', PageKicker)
    app.component('PageCards', PageCards)
    app.component('TechnicalNote', TechnicalNote)

    // Continue keyboard navigation from the heading chosen in search.
    router.onAfterRouteChange = () => {
      if (typeof window === 'undefined' || !location.hash) return
      requestAnimationFrame(() => {
        const heading = document.getElementById(location.hash.slice(1))
        if (heading instanceof HTMLHeadingElement) heading.focus({ preventScroll: true })
      })
    }
  }
}
