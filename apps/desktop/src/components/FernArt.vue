<script setup lang="ts">
/** Folded sheets with a fern growing across them, drawn from one leaf rule. */
const stem = (t: number): [number, number, number] => {
  const x = 70 + 250 * t + 40 * t * t,
    y = 300 - 330 * t + 95 * t * t;
  return [x, y, Math.atan2(-330 + 190 * t, 250 + 80 * t)];
};
const leaves = Array.from({ length: 30 }, (_, i) => {
  const t = 0.09 + (i >> 1) * 0.062,
    side = i % 2 ? 1 : -1,
    [x, y, a] = stem(t),
    len = 92 * Math.sin(Math.PI * Math.min(1, 0.22 + t * 0.8)) * (1 - t * 0.35),
    b = a + side * (0.95 - t * 0.25);
  const tip = [x + Math.cos(b) * len, y + Math.sin(b) * len],
    w = len * 0.2,
    nx = -Math.sin(b) * w,
    ny = Math.cos(b) * w,
    mx = x + Math.cos(b) * len * 0.42,
    my = y + Math.sin(b) * len * 0.42;
  return {
    d: `M${x.toFixed(1)} ${y.toFixed(1)}Q${(mx + nx).toFixed(1)} ${(my + ny).toFixed(1)} ${tip[0]!.toFixed(1)} ${tip[1]!.toFixed(1)}Q${(mx - nx).toFixed(1)} ${(my - ny).toFixed(1)} ${x.toFixed(1)} ${y.toFixed(1)}`,
    light: side < 0,
  };
});
const spine = Array.from({ length: 21 }, (_, i) => {
  const [x, y] = stem(i / 20);
  return `${i ? 'L' : 'M'}${x.toFixed(1)} ${y.toFixed(1)}`;
}).join('');
</script>
<template>
  <svg viewBox="0 0 460 300" preserveAspectRatio="xMaxYMax slice" aria-hidden="true">
    <path d="M250 44l170-30 46 262-170 30z" fill="#17614a" />
    <path d="M150 66h152l44 44v210H150z" fill="#e9f6ef" />
    <path d="M302 66l44 44h-38a6 6 0 0 1-6-6z" fill="#a9dcc4" />
    <path d="M302 110l44 0v26z" fill="#cbe9da" />
    <g stroke="#c4ddd1" stroke-width="5" stroke-linecap="round"><path d="M176 104h84M176 126h112M176 148h60" /></g>
    <path v-for="(l, i) in leaves" :key="i" :d="l.d" :fill="l.light ? '#8fe0ba' : '#4fb98c'" />
    <path :d="spine" fill="none" stroke="#d9f7e8" stroke-width="3" stroke-linecap="round" />
  </svg>
</template>
