<script setup lang="ts">
/** Slow, quiet shapes behind the working pages. Purely decorative. */
</script>
<template>
  <div class="ambient" aria-hidden="true">
    <span class="orb mint"></span>
    <span class="orb amber"></span>
    <span class="orb deep"></span>
    <span class="sheet one"></span>
    <span class="sheet two"></span>
    <span class="sheet three"></span>
    <svg class="ribbon" viewBox="0 0 1200 800" preserveAspectRatio="xMidYMid slice">
      <g fill="none" stroke="currentColor" stroke-width="1.2">
        <path d="M-120 690C80 520 250 630 430 455S740 285 1010 420" />
        <path d="M-120 735C90 565 265 675 452 500S765 330 1045 465" opacity=".75" />
        <path d="M-120 780C100 610 280 720 475 545S790 375 1080 510" opacity=".5" />
      </g>
    </svg>
    <span class="dots"></span>
  </div>
</template>
<style scoped>
.ambient {
  position: absolute;
  inset: 0;
  z-index: 0;
  overflow: hidden;
  pointer-events: none;
}
.orb {
  position: absolute;
  border-radius: 50%;
  filter: blur(64px);
  will-change: transform;
  animation: float 26s ease-in-out infinite alternate;
}
.orb.mint {
  width: 380px;
  height: 380px;
  left: -120px;
  top: -140px;
  background: rgb(78 217 138 / 0.16);
}
.orb.amber {
  width: 300px;
  height: 300px;
  right: 4%;
  bottom: -130px;
  background: rgb(240 154 0 / 0.11);
  animation-duration: 32s;
  animation-delay: -8s;
}
.orb.deep {
  width: 260px;
  height: 260px;
  right: 18%;
  top: -110px;
  background: color-mix(in srgb, var(--action) 10%, transparent);
  animation-duration: 38s;
  animation-delay: -14s;
}
.sheet {
  position: absolute;
  border-radius: 24px;
  border: 1px solid color-mix(in srgb, var(--action) 14%, var(--line));
  background: linear-gradient(
    145deg,
    color-mix(in srgb, var(--tint) 72%, transparent),
    color-mix(in srgb, var(--panel) 82%, transparent)
  );
  box-shadow: var(--shadow-1);
  opacity: 0.55;
  will-change: transform;
  animation: sway 30s ease-in-out infinite alternate;
}
.sheet.one {
  width: 190px;
  height: 240px;
  right: -72px;
  top: 26%;
  transform: rotate(-14deg);
  animation-duration: 34s;
}
.sheet.two {
  width: 136px;
  height: 172px;
  left: -54px;
  bottom: 18%;
  transform: rotate(13deg);
  animation-duration: 38s;
  animation-delay: -9s;
}
.sheet.three {
  width: 96px;
  height: 120px;
  right: 12%;
  bottom: -46px;
  border-radius: 18px;
  border-color: color-mix(in srgb, var(--warn) 20%, var(--line));
  background: linear-gradient(
    145deg,
    color-mix(in srgb, var(--warn-tint) 70%, transparent),
    color-mix(in srgb, var(--panel) 80%, transparent)
  );
  transform: rotate(22deg);
  animation-duration: 29s;
  animation-delay: -16s;
}
.ribbon {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  color: var(--action);
  opacity: 0.12;
  mask-image: linear-gradient(125deg, #000, transparent 72%);
  animation: drift 40s ease-in-out infinite alternate;
}
.dots {
  position: absolute;
  inset: 0;
  background-image: radial-gradient(color-mix(in srgb, var(--line-strong) 55%, transparent) 1px, transparent 1px);
  background-size: 24px 24px;
  opacity: 0.25;
  mask-image: radial-gradient(70% 80% at 15% 35%, #000, transparent 72%);
}
@keyframes float {
  from {
    transform: translate3d(0, 0, 0) scale(1);
  }
  to {
    transform: translate3d(26px, 18px, 0) scale(1.06);
  }
}
@keyframes sway {
  from {
    translate: 0 0;
    rotate: var(--turn, 0deg);
  }
  to {
    translate: 0 -22px;
    rotate: calc(var(--turn, 0deg) + 4deg);
  }
}
@keyframes drift {
  from {
    transform: translate3d(-18px, 10px, 0);
  }
  to {
    transform: translate3d(22px, -14px, 0);
  }
}
/* The whole selector goes inside: what follows a :global() is dropped, and the rule would hide the page. */
:global(:root[data-theme='contrast'] .ambient) {
  display: none;
}
/* Endless movement keeps a computer without a graphics card busy all the time, so it is only for those who ask. */
:global(:root:not([data-motion='full']) .ambient *) {
  animation: none !important;
  will-change: auto !important;
}
@media (max-width: 900px) {
  .sheet.one,
  .sheet.two,
  .orb.mint {
    display: none;
  }
  .orb {
    filter: blur(48px);
  }
}
</style>
