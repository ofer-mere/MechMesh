import { defineConfig } from '@playwright/test'

export default defineConfig({
  testDir: 'tests/window',
  outputDir: '../.cache/playwright-results',
  workers: 1, // one window at a time: the pictures must not compete
  timeout: 90_000,
  reporter: 'list',
})
