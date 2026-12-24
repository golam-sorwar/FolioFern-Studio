import vue from '@vitejs/plugin-vue';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

const harness = process.env.FF_HARNESS ?? 'http://127.0.0.1:4801';
export default defineConfig({
  plugins: [vue()],
  resolve: { alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) } },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    proxy: Object.fromEntries(['/call', '/take', '/events', '/shell', '/drop', '/log'].map((p) => [p, harness])),
  },
  build: { target: ['chrome105', 'safari15'], modulePreload: false, assetsInlineLimit: 0 },
  test: { environment: 'happy-dom', include: ['tests/**/*.test.ts'] },
});
