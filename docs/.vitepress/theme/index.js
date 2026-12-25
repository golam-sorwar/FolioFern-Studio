import DefaultTheme from 'vitepress/theme'
import { defineAsyncComponent, h, inject, onMounted, onUnmounted } from 'vue'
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

export default {
  extends: DefaultTheme,
  Layout: () => h(DefaultTheme.Layout, null, { 'nav-screen-content-before': () => h(MobileMenuFocus) }),
  enhanceApp({ app, router }) {
    app.component('Welcome', defineAsyncComponent(() => import('./Welcome.vue')))
    app.component('Downloads', defineAsyncComponent(() => import('./Downloads.vue')))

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
