<script setup lang="ts">
withDefaults(defineProps<{ size?: number }>(), { size: 28 });
</script>
<template>
  <img src="../../src-tauri/icons/app.svg" :width="size" :height="size" alt="" />
</template>
