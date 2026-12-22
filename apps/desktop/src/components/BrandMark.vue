<script setup lang="ts">
withDefaults(defineProps<{ size?: number }>(), { size: 28 });
</script>
<template>
  <!-- A folded sheet with a fern frond growing along its fold. -->
  <svg :width="size" :height="size" viewBox="0 0 64 64" aria-hidden="true">
    <path d="M12 8h28l14 14v34a4 4 0 0 1-4 4H12a4 4 0 0 1-4-4V12a4 4 0 0 1 4-4z" fill="#116449" />
    <path d="M40 8l14 14H43a3 3 0 0 1-3-3z" fill="#79d6ac" />
    <path d="M19 52c1-15 7-25 19-31" fill="none" stroke="#eafaf2" stroke-width="2.600" stroke-linecap="round" />
    <g fill="#bfeed8">
      <path
        d="M20.500 43c-5-1-7-4-7-8 5 0 7.500 3 7 8zM24 36c-5-2-6.500-5.500-6-9.500 5 .8 7 4.500 6 9.500zM29 29.500c-4-2.500-5-6-3.500-9.500 4.500 1.500 5.500 5.500 3.500 9.500z"
      />
      <path
        d="M20.500 44.500c4 2.800 8 2.300 11-.8-3.500-3.400-8-3.200-11 .8zM23.500 37.500c4 2.500 8.200 1.700 10.800-1.800-3.800-3-8.200-2.300-10.800 1.800zM28.500 31c3.700 2 7.300 1 9.500-2.300-3.600-2.400-7.300-1.500-9.500 2.300z"
      />
    </g>
  </svg>
</template>
