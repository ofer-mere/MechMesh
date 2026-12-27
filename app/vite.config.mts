import react from '@vitejs/plugin-react'
import { defineConfig } from 'vitest/config'

export default defineConfig({
  root: 'src/window',
  base: './',
  plugins: [react()],
  build: { outDir: '../../dist/window', emptyOutDir: true, modulePreload: { polyfill: false } },
  test: { root: '.', include: ['tests/unit/**/*.test.ts'], testTimeout: 30_000, hookTimeout: 30_000, expect: { poll: { timeout: 10_000 } } },
})
