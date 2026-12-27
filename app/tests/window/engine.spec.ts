// The run controls on the real engine: the real window, the real mechmesh program, the projects of examples/.
// The program is MECHMESH_REAL_BIN, else .cache/bin/mechmesh.exe on Windows. Without one that has an engine, these tests are skipped.
// If MECHMESH_REAL_BIN is set, nothing is skipped: then a program without an engine is a failure.
import { execFileSync, spawn } from 'node:child_process'
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect as plain, test, type ElectronApplication, type Page } from '@playwright/test'
import type { LinkRecord } from '../../src/shared/run'
import { APP, pictures, settled, start } from './open'

const REPO = resolve(APP, '..')
const NAMED = process.env['MECHMESH_REAL_BIN']
const REAL = NAMED ?? resolve(REPO, '.cache/bin/mechmesh.exe')
const hasEngine = () => {
  try {
    return execFileSync(REAL, ['--help']).toString().includes('\n  engine ')
  } catch {
    return false
  }
}
test.skip(NAMED === undefined && !hasEngine(), 'There is no real mechmesh program with an engine: name one in MECHMESH_REAL_BIN.')
const expect = plain.configure({ timeout: 30_000 })
test.describe.configure({ timeout: 120_000 })
mkdirSync(pictures, { recursive: true })

function ground(name: string) {
  const root = resolve(REPO, '.cache/tmp/engine', name)
  rmSync(root, { recursive: true, force: true })
  const data = resolve(root, 'app-data')
  mkdirSync(data, { recursive: true })
  const env = { MECHMESH_BIN: REAL, MECHMESH_USER_DATA: data, MECHMESH_CONFIG: resolve(root, 'config') }
  const recorded = () => (existsSync(resolve(data, 'runs')) ? readdirSync(resolve(data, 'runs')) : []).sort().map((r) => resolve(data, 'runs', r))
  return { root, env, recorded }
}
const button = (page: Page, name: string) => page.locator('.run-bar').getByRole('button', { name, exact: true })
const phase = (page: Page) => page.getByTestId('phase')
const time = async (page: Page) => Number((await page.getByTestId('time').innerText()).replace(/[^\d.]/g, ''))
const linkRecords = (run: string) =>
  readFileSync(resolve(run, 'recording.jsonl'), 'utf8').trim().split('\n').map((l) => JSON.parse(l) as LinkRecord | { end: object }).filter((r): r is LinkRecord => 'tx' in r || 'rx' in r)
const hexOnScreen = async (page: Page) => (await page.locator('[data-row="sent"] .hex').allInnerTexts()).join(' ').trim().split(/\s+/)
const notShown = async (page: Page) => (await page.getByTestId('missing').count()) === 0 ? 0 : Number(/[\d,]+/.exec(await page.getByTestId('missing').innerText())?.[0].replaceAll(',', ''))

/** Sends the calls one after the other, and tells of each answer: its code, or the names of what it holds, with the phase. */
async function answers(file: string, args: string[], core: string, folder: string, out: string, env: Record<string, string>) {
  const child = spawn(file, [...args, 'engine', '--core', core, folder], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, ...env } })
  let text = ''
  const waiting = new Map<number, (line: { ok?: Record<string, unknown>; error?: { code: string } }) => void>()
  child.stdout.on('data', (d: Buffer) => {
    text += d.toString('utf8')
    for (let end; (end = text.indexOf('\n')) >= 0; text = text.slice(end + 1)) {
      const line = JSON.parse(text.slice(0, end)) as { id?: number; ok?: Record<string, unknown> }
      if (line.id !== undefined) waiting.get(line.id)?.(line)
    }
  })
  const begin = (name: string, more: object) => ({ start: { scenario: 'ten_seconds', speed: 1, paused: true, out: resolve(out, name), ...more } })
  const calls: object[] = [
    { state: {} }, { pause: {} }, { resume: {} }, { stop: {} }, { step: { instant: true } }, { speed: { speed: 2 } }, { watch_link: { link: 'cable', limit: 9 } }, { unwatch_link: { link: 'cable' } },
    { act: { cut: 'cable' } }, { actions: {} }, { report: {} }, // new in contract number 1. When the program can do them, the stand-in must follow
    { hello: { version: 7 } }, { hello: { version: 0 } }, begin('a', { scenario: 'nope' }), begin('a', {}), begin('b', {}), { resume: {} }, { step: { instant: true } }, { pause: {} }, { pause: {} },
    { watch_link: { link: 'nope', limit: 9 } }, { step: { to_ns: 6e8 } }, { watch_link: { link: 'cable', limit: 9 } }, // after the step: how far the run came between resume and pause is up to the PC
    { act: { cut: 'cable' } }, { actions: {} }, { report: {} },
    { speed: { speed: 'max' } }, { unwatch_link: { link: 'cable' } }, { stop: {} },
    { state: {} }, { pause: {} }, { resume: {} }, { step: { instant: true } }, { speed: { speed: 1 } }, { watch_link: { link: 'cable', limit: 9 } }, { stop: {} }, begin('c', {}), { stop: {} },
  ]
  const told: string[] = []
  for (const [id, call] of calls.entries()) {
    const answer = await new Promise<{ ok?: Record<string, unknown>; error?: { code: string } }>((done) => {
      waiting.set(id, done)
      child.stdin.write(JSON.stringify({ id, call }) + '\n')
    })
    told.push(`${JSON.stringify(call).slice(0, 40)}: ${answer.error?.code ?? `${Object.keys(answer.ok ?? {}).sort().join(' ')} ${JSON.stringify([answer.ok?.['phase'], answer.ok?.['verdict'], Boolean((answer.ok?.['records'] as unknown[] | undefined)?.length)])}`}`)
  }
  child.stdin.end()
  await new Promise((done) => child.once('close', done))
  return told
}

test('the stand-in of our other tests answers like the real engine', async () => {
  const { root, env } = ground('same')
  const core = resolve(REPO, 'library')
  const real = await answers(REAL, [], core, resolve(REPO, 'examples/first-run'), resolve(root, 'real'), env)
  const standIn = await answers(process.execPath, [resolve(APP, 'tests/stand-in/engine.mjs')], core, resolve(APP, 'tests/stand-in/examples/first-run'), resolve(root, 'stand-in'), env)
  expect(standIn).toEqual(real)
})

test('first-run on the real engine: step, run, pause, speed, end, and the bytes on the screen are those of the recording', async () => {
  const { root, env, recorded } = ground('walk')
  const { app, page, complaints } = await start(undefined, env)
  await page.locator('[data-runnable="first-run"]').click()
  await settled(page)
  await button(page, 'Start paused').click()
  await expect(phase(page)).toHaveText('Paused')
  await page.locator('[data-label="link:cable"]').click()

  // Four steps: the start, the sensor sends, the first byte has left, it has arrived.
  const counters = page.getByTestId('counters')
  for (let i = 0; i < 4; i++) await button(page, 'Step').click()
  await expect(counters).toHaveText('6 sent, 1 arrived, 0 lost, 5 on the way')
  await expect(page.locator('[data-row="sent"] .hex')).toHaveText('68')
  await expect(page.locator('[data-outputs="reader"]')).toContainText('bytes_received')
  await page.screenshot({ path: `${pictures}engine-first-byte.png` })

  // Run at real time, and pause.
  await button(page, 'Resume').click()
  await expect(phase(page)).toHaveText('Running')
  await expect.poll(() => time(page)).toBeGreaterThan(1)
  await expect(page.locator('.speed-words small')).toContainText('measured')
  await button(page, 'Pause').click()
  await expect(phase(page)).toHaveText('Paused')
  const paused = await page.getByTestId('time').innerText()
  await page.waitForTimeout(700) // longer than the time between two lines: only gives a mistake the time to show itself
  expect(await page.getByTestId('time').innerText()).toBe(paused)

  // Five times faster, to the end.
  await page.getByRole('slider').focus()
  await page.keyboard.press('ArrowRight')
  await page.keyboard.press('ArrowRight')
  await expect(page.getByTestId('speed')).toHaveText('5 times faster than real time')
  await button(page, 'Resume').click()
  await expect(phase(page)).toHaveText('Ended. Passed')
  await expect(page.getByTestId('time')).toHaveText('10.000 000 000 s')

  // The last bytes on the screen are the last ones of the recording, and shown and not shown make all of them.
  const [run = ''] = recorded()
  const records = linkRecords(run)
  const bytes = records.flatMap((r) => ('tx' in r && 'bytes' in r.tx.item ? r.tx.item.bytes.data : []))
  expect(bytes.length).toBe(120)
  await expect.poll(async () => (await hexOnScreen(page)).at(-1)).toBe(bytes.at(-1))
  await expect.poll(async () => (await notShown(page)) + 200).toBe(records.length)
  const shown = await hexOnScreen(page)
  expect(shown).toEqual(bytes.slice(-shown.length))
  expect(shown.length).toBe(100)
  await page.screenshot({ path: `${pictures}engine-ended.png` })

  // Steps, a pause and the speed leave no trace: it is the recording that the command line makes.
  const plainRun = resolve(root, 'plain')
  execFileSync(REAL, ['run', resolve(REPO, 'examples/first-run'), '--core', resolve(REPO, 'library'), '--out', plainRun], { env: { ...process.env, ...env } })
  execFileSync(REAL, ['compare', run, plainRun]) // its exit code says that they are equal
  expect(readFileSync(resolve(run, 'recording.jsonl'), 'utf8')).toBe(readFileSync(resolve(plainRun, 'recording.jsonl'), 'utf8'))
  expect(complaints).toEqual([])
  await app.close()
})

test('first-run on the real engine: as fast as possible, stop, run again', async () => {
  const { env, recorded } = ground('again')
  const { app, page, complaints } = await start(resolve(REPO, 'examples/first-run'), env)
  await settled(page)
  await page.locator('[data-label="link:cable"]').click()
  await button(page, 'Run').click()
  await expect(phase(page)).toHaveText('Running')
  await button(page, 'Stop').click()
  await expect(phase(page)).toHaveText('Ended. Stopped by you')
  await page.getByLabel('As fast as possible').check()
  await button(page, 'Run again').click()
  await expect(phase(page)).toHaveText('Ended. Passed')
  await expect.poll(async () => (await hexOnScreen(page)).length).toBeGreaterThan(1)
  expect(recorded()).toHaveLength(2)
  expect(linkRecords(recorded()[1] ?? '')).toHaveLength(240)
  expect(complaints).toEqual([])
  await app.close()
})

test('a project with a part in Python: the real trust question, on Linux; on Windows a sentence', async () => {
  const { root, env, recorded } = ground('python')
  const folder = resolve(root, 'my robot & co')
  cpSync(resolve(REPO, 'examples/first-run-python'), folder, { recursive: true })
  const { app, page, complaints } = await start(folder, env)
  await settled(page)
  const answer = (a: ElectronApplication, response: number) =>
    a.evaluate(({ dialog }, r) => {
      const seen: string[] = []
      ;(globalThis as unknown as { asked: string[] }).asked = seen
      dialog.showMessageBox = ((_window: unknown, options: { detail: string }) => {
        seen.push(options.detail)
        return Promise.resolve({ response: r, checkboxChecked: false })
      }) as unknown as typeof dialog.showMessageBox
    }, response)
  const asked = () => app.evaluate(() => (globalThis as unknown as { asked: string[] }).asked)
  await page.getByLabel('As fast as possible').check()

  await answer(app, 0)
  await button(page, 'Run').click()
  if (process.platform === 'win32') {
    await expect(page.locator('.run-problem')).toBeVisible()
    console.log('on Windows it says:', await page.locator('.run-problem p').innerText())
    expect(await asked()).toEqual([])
    expect(recorded()).toEqual([])
    await app.close()
    return
  }
  await expect(page.locator('.run-problem')).toContainText('you did not allow the code of this project to run')
  const [detail] = await asked()
  for (const words of [folder, 'python3 behaviours/read_lines.py', '/python3']) expect(detail).toContain(words)

  await answer(app, 1)
  await button(page, 'Run').click()
  await expect(phase(page)).toHaveText('Ended. Passed')
  expect(await asked()).toHaveLength(1)
  await button(page, 'Run again').click() // the yes is remembered
  await expect.poll(() => recorded().length).toBe(2)
  await expect(phase(page)).toHaveText('Ended. Passed')
  expect(await asked()).toHaveLength(1)
  await page.screenshot({ path: `${pictures}engine-python.png` })
  expect(complaints).toEqual([])
  await app.close()
})
