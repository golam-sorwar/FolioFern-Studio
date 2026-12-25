<script setup>
import { withBase } from 'vitepress'
import Icon from './Icon.vue'
</script>

<template>
  <p class="q-technical"><Icon name="code" :size="18" /><span><strong>Technical page</strong> for developers and IT. For everyday help, see the <a :href="withBase('/help.html')">user manual</a>.</span></p>
</template>
