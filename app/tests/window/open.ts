import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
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

// ---- drawing on the map

/** Answers from a file in the project, see its first lines. */
const DRAWING = `${APP}tests/stand-in/drawing.mjs`
const named = process.env['MECHMESH_REAL_BIN']
/** The real program, only if it is named: an old build that lies around may not know `edit` and `fits`. */
export const REAL = named !== undefined && existsSync(named) ? named : undefined

export interface Call {
  edit?: Record<string, unknown>[]
  fits?: string
  without?: string | null
}

/** A folder of one test for a project, and what to start the app with. `answers`: for the stand-in; null: the real program. */
export function drawingGround(name: string, answers: Record<string, unknown> | null) {
  const root = resolve(APP, '../.cache/tmp/draw', name)
  rmSync(root, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 })
  const folder = resolve(root, 'project')
  mkdirSync(folder, { recursive: true })
  if (answers) {
    writeFileSync(resolve(folder, 'project.yaml'), 'format: 1\n')
    writeFileSync(resolve(folder, 'answers.json'), JSON.stringify(answers))
  }
  const calls = () => {
    const file = resolve(folder, 'calls.jsonl')
    return existsSync(file) ? readFileSync(file, 'utf8').trim().split('\n').map((l) => JSON.parse(l) as Call) : []
  }
  return {
    folder,
    env: { MECHMESH_USER_DATA: resolve(root, 'app-data'), MECHMESH_BIN: answers ? DRAWING : (REAL ?? '') },
    calls,
    edits: () => calls().flatMap((c) => (c.edit ? [c.edit] : [])),
  }
}

/** The middle of a thing on the screen. */
export async function middle(page: Page, selector: string): Promise<{ x: number; y: number }> {
  const box = await page.locator(selector).first().boundingBox()
  if (!box) throw new Error(`${selector} is not on the page`)
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 }
}

/** Takes something with the mouse and holds it over another place. The mouse stays down. */
export async function hold(page: Page, from: { x: number; y: number }, to: { x: number; y: number }) {
  await page.mouse.move(from.x, from.y)
  await page.mouse.down()
  await page.mouse.move(from.x + 6, from.y + 6)
  await page.mouse.move(to.x, to.y, { steps: 6 })
}

/** Where every box stands on the map, whatever part of it is in sight. */
export const spots = (page: Page) =>
  page.locator('.react-flow__node:not(.react-flow__node-body)').evaluateAll((all) => Object.fromEntries(all.map((e) => [e.getAttribute('data-id') ?? '', (e as HTMLElement).style.transform])))

/** A script between the app and a program, so that a test can change or slow down what the program says. */
export function between(root: string, code: string) {
  const file = resolve(root, 'between.mjs')
  writeFileSync(file, code)
  return file
}
export const slowly = (root: string, milliseconds: number, command = 'edit') =>
  between(
    root,
    `import { spawnSync } from 'node:child_process'
const input = process.argv.includes('--request') ? (await import('node:fs')).readFileSync(0) : ''
if (process.argv[2] === '${command}') await new Promise((done) => setTimeout(done, ${milliseconds}))
const env = { ...process.env }
delete env.ELECTRON_RUN_AS_NODE
const r = spawnSync(${JSON.stringify(REAL ?? '')}, process.argv.slice(2), { input, env, maxBuffer: 1 << 28 })
process.stdout.write(r.stdout)
process.stderr.write(r.stderr)
process.exitCode = r.status
`,
  )

export const alive = (pid: number) => {
  try {
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}
/** Closes the window as its button does. Playwright's own close waits for the programs too. */
export const shut = async (app: ElectronApplication) => {
  const pid = await app.evaluate(({ BrowserWindow }) => {
    setTimeout(() => BrowserWindow.getAllWindows()[0]?.close())
    return process.pid
  })
  return () => alive(pid)
}
