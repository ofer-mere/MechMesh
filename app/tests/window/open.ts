import { resolve, sep } from 'node:path'
import { _electron, expect, type ElectronApplication, type Page } from '@playwright/test'

export const APP = resolve(__dirname, '../..') + sep
export const pictures = `${APP}screenshots/`

export interface Opened {
  app: ElectronApplication
  page: Page
  /** Everything that the page complained about: errors, and rules of the page that were broken. */
  complaints: string[]
}

/** The stand-in for the mechmesh program. No test uses a real one. */
export const STAND_IN = `${APP}tests/stand-in/mechmesh.mjs`

/** Starts the real app. `folder`: a project folder, as on the command line. */
export async function start(folder?: string, more: Record<string, string> = {}): Promise<Opened> {
  const all: Record<string, string | undefined> = { ...process.env, MECHMESH_BIN: STAND_IN, MECHMESH_CORE: '', ...more }
  const env = Object.fromEntries(Object.entries(all).filter((e): e is [string, string] => e[1] !== undefined && e[0] !== 'ELECTRON_RUN_AS_NODE'))
  const extra = (process.env['MECHMESH_TEST_ARGS'] ?? '').split(' ').filter(Boolean)
  const app = await _electron.launch({ cwd: APP, env, args: [...extra, ...(env['MECHMESH_USER_DATA'] ? [`--user-data-dir=${env['MECHMESH_USER_DATA']}`] : []), '.', ...(folder ? [folder] : [])] })
  const page = await app.firstWindow()
  const complaints: string[] = []
  page.on('console', (m) => {
    if (m.type() === 'error' || m.type() === 'warning') complaints.push(m.text())
  })
  page.on('pageerror', (e) => complaints.push(String(e)))
  await page.emulateMedia({ colorScheme: 'light', reducedMotion: 'reduce' })
  await page.waitForSelector(folder ? '.app' : '.start li')
  return { app, page, complaints }
}

export async function settled(page: Page) {
  await expect(page.locator('.react-flow__node').first()).toBeVisible()
  await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))))
}
