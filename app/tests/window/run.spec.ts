// The run controls in the real window, with the stand-in engine (tests/stand-in/engine.mjs).
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect as plain, test, type ElectronApplication, type Page } from '@playwright/test'
import type { LinkRecord } from '../../src/shared/run'
import { APP, pictures, settled, start } from './open'
import { itemKinds, leavesOf, sampleItems, sentItem } from '../samples'

mkdirSync(pictures, { recursive: true })
// Every wait here is for a state. So a slow machine only takes longer.
const expect = plain.configure({ timeout: 30_000 })
test.describe.configure({ timeout: 240_000 })
/** Ten minutes of the run's own time: such a run does not end by itself while a test looks at it. */
const LONG = { scenarios: { ten_seconds: 600e9 } }
const ENGINE = resolve(APP, 'tests/stand-in/engine.mjs')
const EXAMPLE = resolve(APP, 'tests/stand-in/examples/first-run')

/** Folders of one test: projects for the stand-in, and a data folder of its own for the app. */
function ground(name: string) {
  const root = resolve(APP, '../.cache/tmp/run', name)
  rmSync(root, { recursive: true, force: true })
  const data = resolve(root, 'app-data')
  mkdirSync(data, { recursive: true })
  const project = (mode: string, more: object = {}, folder = 'my robot & co') => {
    const path = resolve(root, folder)
    cpSync(EXAMPLE, path, { recursive: true })
    writeFileSync(resolve(path, 'engine.json'), JSON.stringify({ mode, ...more }))
    return path
  }
  return { data, project, env: { MECHMESH_BIN: ENGINE, MECHMESH_USER_DATA: data } }
}
/** A line that the engine could not read stays in the list: it did reach the engine. */
const parsed = (line: string): Record<string, unknown> => {
  try {
    const x: unknown = JSON.parse(line)
    if (typeof x === 'object' && x !== null) return x as Record<string, unknown>
  } catch {
    // told below
  }
  return { raw: line }
}
const log = (folder: string) => (existsSync(resolve(folder, 'engine-calls.jsonl')) ? readFileSync(resolve(folder, 'engine-calls.jsonl'), 'utf8').trim().split('\n').map(parsed) : [])
const pidOf = (folder: string) => log(folder).filter((l) => 'pid' in l).at(-1)?.['pid'] as number
const calls = (folder: string) => log(folder).filter((l) => !('pid' in l)).map((l) => Object.keys((l['call'] ?? { 'no call': 0 }))[0] ?? '')
const alive = (pid: number) => {
  try {
    process.kill(pid, 0)
    // On Linux a process that has ended keeps its number (state Z) until somebody asks for its end.
    return process.platform !== 'linux' || !/\) Z /.test(readFileSync(`/proc/${pid}/stat`, 'utf8'))
  } catch {
    return false
  }
}
const button = (page: Page, name: string) => page.locator('.run-bar').getByRole('button', { name, exact: true })
const phase = (page: Page) => page.getByTestId('phase')
const fast = (page: Page) => page.getByLabel('As fast as possible')
const chooseCable = (page: Page) => page.locator('[data-label="link:cable"]').click()
/** A number that is written with separators: 12,345 */
const numberIn = async (page: Page, id: string) => (await page.getByTestId(id).count()) === 0 ? 0 : Number(/[\d,]+/.exec(await page.getByTestId(id).innerText())?.[0].replaceAll(',', ''))

/** The trust question of the system cannot be clicked by a test, so it answers by itself. What it showed is kept. */
const questionAnswers = (app: ElectronApplication, response: number) =>
  app.evaluate(({ dialog }, r) => {
    const seen: unknown[] = []
    ;(globalThis as unknown as { asked: unknown[] }).asked = seen
    dialog.showMessageBox = ((_window: unknown, options: unknown) => {
      seen.push(options)
      return Promise.resolve({ response: r, checkboxChecked: false })
    }) as unknown as typeof dialog.showMessageBox
  }, response)
const asked = (app: ElectronApplication) => app.evaluate(() => (globalThis as unknown as { asked: { detail: string; buttons: string[]; defaultId: number; cancelId: number }[] }).asked)

test('the first example is a real folder: step, watch the bytes, and run to the end', async () => {
  const { env, data } = ground('walk')
  const { app, page, complaints } = await start(undefined, env)
  await expect(page.locator('.runnable .path')).toHaveText(EXAMPLE)
  await page.screenshot({ path: `${pictures}run-first-page.png` })
  await page.locator('[data-runnable="first-run"]').click()
  await settled(page)
  await expect(phase(page)).toHaveText('Not started')
  await expect(page.locator('.run-panel')).toHaveCount(0)
  await expect(page.getByTestId('speed')).toHaveText('real time')

  await button(page, 'Start paused').click()
  await expect(phase(page)).toHaveText('Paused')
  await expect(page.locator('.traffic')).toContainText('Choose a cable or another link')
  await chooseCable(page)
  await expect(page.locator('.traffic h2')).toContainText('Traffic of cable')

  // Step by step: six bytes are given to the cable, the first leaves, the first arrives.
  await button(page, 'Step').click()
  await expect(page.getByTestId('counters')).toHaveText('6 sent, 0 arrived, 0 lost, 6 on the way')
  const label = page.locator('[data-label="link:cable"]')
  const sign = () => label.evaluate((e) => getComputedStyle(e, '::after').content)
  await expect.poll(sign).toBe('"● 6 on the way"')
  await button(page, 'Step').click()
  await expect(page.getByTestId('time')).toHaveText('0.001 041 666 s')
  await expect(page.locator('[data-row="sent"]')).toHaveCount(1)
  await expect(page.locator('[data-row="sent"]')).toContainText('on the way, expected 0.001 042 666 s')
  await page.screenshot({ path: `${pictures}run-on-the-way.png` })
  await button(page, 'Step').click()
  await expect(page.locator('[data-row="sent"]')).toContainText('arrived 0.001 042 666 s')
  await expect(page.getByTestId('counters')).toHaveText('6 sent, 1 arrived, 0 lost, 5 on the way')

  // Speed: the control moves in exact places, and the engine is told.
  const slider = page.getByRole('slider')
  await slider.focus()
  await page.keyboard.press('Home')
  await expect(page.getByTestId('speed')).toHaveText('10000 times slower than real time')
  await page.keyboard.press('End')
  await expect(page.getByTestId('speed')).toHaveText('1000 times faster than real time')
  // Slow enough that the ten seconds are not over before the test presses Pause.
  for (let i = 0; i < 12; i++) await page.keyboard.press('ArrowLeft')
  await expect(page.getByTestId('speed')).toHaveText('10 times slower than real time')
  await button(page, 'Resume').click()
  await expect(phase(page)).toHaveText('Running')
  await expect(page.locator('.speed-words small')).toContainText('measured')
  await expect(button(page, 'Step')).toBeDisabled()
  await expect(page.locator('[data-text="reader"]')).toContainText('I am <b onclick="x()">here</b>') // HTML from a part is text
  expect(await page.locator('.run-panel b').count()).toBe(0)
  await button(page, 'Pause').click()
  await expect(phase(page)).toHaveText('Paused')
  const at = await page.getByTestId('time').innerText()
  await page.waitForTimeout(400) // only gives a mistake the time to show itself
  expect(await page.getByTestId('time').innerText()).toBe(at)
  await page.screenshot({ path: `${pictures}run-paused.png` })
  await page.emulateMedia({ colorScheme: 'dark' })
  await page.screenshot({ path: `${pictures}run-paused-dark.png` })

  await fast(page).check()
  await button(page, 'Resume').click()
  await expect(phase(page)).toHaveText('Ended. Passed')
  await expect(page.getByTestId('time')).toHaveText('10.000 000 000 s')
  await expect(page.locator('[data-outputs="reader"]')).toContainText('last_line')
  expect(await label.evaluate((e) => getComputedStyle(e, '::after').content)).toContain('on the way') // the line at the last moment
  await expect(button(page, 'Run again')).toBeEnabled()
  expect(readdirSync(resolve(data, 'runs'))).toHaveLength(1)
  expect(complaints).toEqual([])
  await app.close()
})

test('the bytes on the screen are those of the recording', async () => {
  const { env, data, project } = ground('bytes')
  const { app, page, complaints } = await start(project('good', { scenarios: { ten_seconds: 1e9 } }), env)
  await settled(page)
  await button(page, 'Start paused').click()
  await expect(phase(page)).toHaveText('Paused')
  await chooseCable(page)
  await fast(page).check()
  await button(page, 'Resume').click()
  await expect(phase(page)).toHaveText('Ended. Passed')
  const [run] = readdirSync(resolve(data, 'runs'))
  const records = readFileSync(resolve(data, 'runs', run ?? '', 'recording.jsonl'), 'utf8').trim().split('\n').map((l) => JSON.parse(l) as LinkRecord | { end: object })
  const sent = records.flatMap((r) => ('tx' in r && 'bytes' in r.tx.item ? [r.tx.item.bytes.data] : []))
  const lost = records.flatMap((r) => ('rx' in r && r.rx.lost.length > 0 ? [r.rx.n] : []))
  expect(sent.length).toBeGreaterThan(55)
  expect(lost.length).toBeGreaterThan(0)
  await expect.poll(async () => (await page.locator('[data-row="sent"] .hex').allInnerTexts()).join(' ')).toBe(sent.join(' '))
  expect((await page.locator('[data-row="sent"] .hex del').allInnerTexts()).map((t) => t.trim())).toEqual(lost.map((n) => sent[n]))
  await expect(page.locator('.missing')).toHaveCount(0)
  await page.locator('.rows').evaluate((e) => { e.scrollTop = 0 })
  await page.screenshot({ path: `${pictures}run-ended.png` })
  expect(complaints).toEqual([])
  await app.close()
})

test('an item of every kind is on the screen, with the name of its kind and all its values', async () => {
  const items = sampleItems().filter((i) => !('bytes' in i))
  expect(new Set(items.flatMap((i) => Object.keys(i))).size).toBe(itemKinds().length - 1)
  const long = { ethernet: { frame: { data: 'ab'.repeat(1514) }, starts_ns: 1, ends_ns: 2 } }
  const all = [...items, long]
  const lost = (n: number) => ({ rx: { time_ns: 1000 * n + 5, link: 'cable', n, to: 'b.x', lost: n % 2 ? [0] : [] } })
  const events = [{ traffic: { link: 'cable', records: all.flatMap((item, n) => [sentItem(n, item), lost(n)]), skipped: 0 } }]
  const { env, project } = ground('kinds')
  const { app, page, complaints } = await start(project('good', { events }), env)
  await settled(page)
  await button(page, 'Start paused').click()
  await expect(phase(page)).toHaveText('Paused')
  await chooseCable(page)
  const rows = page.locator('[data-row="item"]')
  await expect(rows).toHaveCount(all.length)
  for (const [n, item] of all.entries()) {
    await expect(rows.nth(n).locator('strong')).toHaveText(Object.keys(item)[0] ?? '')
    expect(await rows.nth(n).locator('dd').allInnerTexts()).toEqual(leavesOf(item).map((v) => (v === '' ? '""' : v)))
    const words = n % 2 ? 'lost, it would have arrived' : 'arrived'
    await expect(rows.nth(n).locator('td').last()).toHaveText(new RegExp(`^${words} 0\\.0`))
  }
  expect(await page.locator('.rows').evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(0)
  await page.locator('.rows').evaluate((e) => { e.scrollTop = 0 })
  await page.screenshot({ path: `${pictures}run-kinds.png` })
  expect(complaints).toEqual([])
  await app.close()
})

test('a run does not touch the map: zoom and place stay', async () => {
  const { env, project } = ground('zoom')
  const { app, page } = await start(project('good', LONG), env)
  await settled(page)
  const place = () => page.locator('.react-flow__viewport').evaluate((e) => getComputedStyle(e).transform)
  const whole = await place()
  await page.getByRole('button', { name: 'Zoom in' }).click()
  await page.mouse.move(420, 250) // an empty place of the map
  await page.mouse.down()
  await page.mouse.move(480, 200, { steps: 5 })
  await page.mouse.up()
  const mine = await place()
  expect(mine).not.toBe(whole)
  await page.locator('.react-flow').evaluate((e) => { e.setAttribute('data-mine', 'yes') })
  await button(page, 'Start paused').click()
  await expect(phase(page)).toHaveText('Paused')
  await expect(page.locator('.run-panel')).toBeVisible()
  await settled(page)
  expect(await place()).toBe(mine)
  await expect(page.locator('.react-flow')).toHaveAttribute('data-mine', 'yes') // it is the same map, not a new one
  await button(page, 'Resume').click()
  await expect(phase(page)).toHaveText('Running')
  await button(page, 'Stop').click()
  await expect(phase(page)).toHaveText('Ended. Stopped by you')
  expect(await place()).toBe(mine)
  await app.close()
})

test('a part that crashes: its name, its reason as text, and a failed run', async () => {
  const { env, project } = ground('crash')
  const { app, page, complaints } = await start(project('crash'), env)
  await settled(page)
  await fast(page).check()
  await button(page, 'Run').click()
  await expect(phase(page)).toHaveText('Ended. Failed: The part reader crashed, and nothing in the project expects that.')
  await expect(page.locator('[data-life="reader"]')).toContainText('(FileNotFoundError)')
  await expect(page.locator('[data-life="reader"]')).toContainText('FileNotFoundError: <i>map.txt</i>')
  expect(await page.locator('.run-panel i').count()).toBe(0)
  await page.screenshot({ path: `${pictures}run-crash.png` })
  await page.locator('[data-life="reader"]').getByRole('button', { name: 'reader' }).click()
  await expect(page.locator('.card h2')).toHaveText('reader')
  expect(complaints).toEqual([])
  await app.close()
})

test('a flood of records: the window stays usable, the memory small, and the number right', async () => {
  const { env, project } = ground('flood')
  const flood = 300_000 // thirty seconds, or more on a slow machine
  const folder = project('floods', { flood })
  const { app, page, complaints } = await start(folder, env)
  await settled(page)
  const memory = () => app.evaluate(({ app: a }) => a.getAppMetrics().reduce((sum, m) => sum + m.memory.workingSetSize, 0) / 1024)
  await button(page, 'Run').click()
  await expect(phase(page)).toHaveText('Running')
  const before = await memory()
  await chooseCable(page)
  await expect.poll(() => numberIn(page, 'missing')).toBeGreaterThan(5000)

  // While it pours: the page answers to clicks, and pictures keep coming.
  const longest = await page.evaluate(async () => {
    let last = performance.now()
    let most = 0
    for (const end = last + 3000; last < end; ) {
      await new Promise((done) => {
        requestAnimationFrame(done)
      })
      const now = performance.now()
      most = Math.max(most, now - last)
      last = now
    }
    return most
  })
  const clicked = Date.now()
  await page.locator('[data-part="sensor"] .head').click()
  await expect(page.locator('.card h2')).toHaveText('sensor')
  const click = Date.now() - clicked
  expect(await phase(page).innerText()).toBe('Running') // the flood was still on
  expect(await page.locator('[data-row]').count()).toBeLessThanOrEqual(200)
  await page.screenshot({ path: `${pictures}run-flood.png` })

  const looks: number[] = []
  while ((await phase(page).innerText()) === 'Running') {
    looks.push(Math.round(await memory()))
    await page.waitForTimeout(1000)
  }
  await expect(phase(page)).toHaveText('Ended. Passed')
  const shown = (await page.locator('[data-row="sent"] .hex').allInnerTexts()).join(' ').trim().split(/\s+/).length // one byte in each record
  const missing = await numberIn(page, 'missing')
  // Each event of the stand-in holds at most ten records and says that it left out 7 more.
  const own = shown + missing - flood
  expect(own % 7).toBe(0)
  expect(own).toBeGreaterThanOrEqual((flood / 10) * 7)
  const after = await memory()
  console.log(`flood: longest time between two pictures ${Math.round(longest)} ms, a click ${click} ms, memory ${Math.round(before)} to ${Math.round(after)} MB (${looks.join(', ')}), ${shown} shown, ${missing} not shown`)
  // Far from what was measured (under 0.2 s, 1.5 s and 160 MB): these find a window that hangs, not a slow machine.
  expect(longest).toBeLessThan(3000)
  expect(click).toBeLessThan(15_000)
  expect(after - before).toBeLessThan(600)
  expect(complaints).toEqual([])
  await app.close()
})

test('code of the project’s own runs only after a click on “Run” in the shell’s question', async () => {
  const { env, project } = ground('trust')
  const folder = project('not-trusted', LONG)
  const { app, page, complaints } = await start(folder, env)
  await settled(page)
  await questionAnswers(app, 0)
  await button(page, 'Run').click()
  await expect(page.locator('.run-problem')).toContainText('you did not allow the code of this project to run')
  await expect(phase(page)).toHaveText('Not started')
  expect(calls(folder)).toEqual(['hello'])
  expect(existsSync(resolve(folder, 'started'))).toBe(false)
  const [question] = await asked(app)
  expect(question).toMatchObject({ buttons: ['Do not run', 'Run'], defaultId: 0, cancelId: 0 })
  for (const words of [folder, 'python3 parts/reader.py', '/usr/bin/python3', 'This code runs with your rights.']) expect(question?.detail).toContain(words)

  await questionAnswers(app, 1)
  await button(page, 'Run').click()
  await expect(phase(page)).toHaveText('Running')
  expect(calls(folder).filter((c) => c === 'trust')).toHaveLength(1)
  expect(existsSync(resolve(folder, 'started'))).toBe(true)
  expect(complaints).toEqual([])
  await app.close()
})

test('no channel of the page can cause trust or pass on a line', async () => {
  const { env, project } = ground('channels')
  const folder = project('not-trusted')
  const { app, page } = await start(folder, env)
  await settled(page)
  await questionAnswers(app, 0)

  // The list comes from the code: every channel that the shell answers or listens to, wherever it is written.
  const sources = readdirSync(resolve(APP, 'src/shell')).filter((f) => /\.c?ts$/.test(f)).map((f) => readFileSync(resolve(APP, 'src/shell', f), 'utf8')).join('\n')
  const written = [...sources.matchAll(/(?:\banswer|ipcMain\.(?:handle|on|once|handleOnce))\(\s*['"`]([^'"`]+)/g)].map((m) => m[1] ?? '').sort()
  const live = await app.evaluate(({ ipcMain }) => {
    const all = (ipcMain as unknown as { _invokeHandlers: Map<string, unknown> })._invokeHandlers
    return { answered: [...all.keys()].sort(), heard: ipcMain.eventNames().map(String) }
  })
  expect(live.answered.length).toBeGreaterThan(10)
  // Electron has one channel of its own in every app. Our own code cannot answer it, but the attack tries it too.
  expect(live.answered.filter((c) => c !== 'IMPORT_SHARED_TEXTURE_RELEASE_RENDERER_TO_MAIN')).toEqual(written)
  expect(live.heard).toEqual(['error']) // Electron's own, for faults: not a message of a page

  const schema = JSON.parse(readFileSync(resolve(APP, '../proto/control.schema.json'), 'utf8')) as { $defs: { Call: { properties: { call: { oneOf: { required: [string] }[] } } } } }
  const names = schema.$defs.Call.properties.call.oneOf.map((c) => c.required[0])
  expect(names).toContain('trust')
  const ask = 'secret-5f1c' // as if the page had learned it
  const inputs: unknown[] = names.flatMap((name) => {
    const own = name === 'trust' ? { ask } : name === 'hello' ? { version: 0 } : {}
    const line = { id: 1, call: { [name]: own } }
    return [name, own, { [name]: own }, line, JSON.stringify(line), `${JSON.stringify(line)}\n`, `cable"}}}\n${JSON.stringify(line)}\n`]
  })
  // And good ones, so that calls do get through.
  inputs.push('cable', 2, 'max', { scenario: 'ten_seconds', speed: 'max', paused: false }, { scenario: 'ten_seconds', speed: 'max', paused: false, trust: { ask } }, { scenario: `x\n{"id":9,"call":{"trust":{"ask":"${ask}"}}}`, speed: 1, paused: true })

  /** Calls every channel with every input, straight at the shell, as a page that has been taken over could. */
  const attack = (fresh: boolean) => app.evaluate(async ({ BrowserWindow, dialog, ipcMain }, [all, freshRun]) => {
    dialog.showOpenDialog = () => Promise.resolve({ canceled: true, filePaths: [] })
    const sender = BrowserWindow.getAllWindows()[0]?.webContents
    const handlers = (ipcMain as unknown as { _invokeHandlers: Map<string, (e: unknown, ...a: unknown[]) => Promise<unknown>> })._invokeHandlers
    let count = 0
    for (const [channel, handler] of handlers) {
      // Each channel meets a run that is going on, whatever the channel before it did.
      if (freshRun) await handlers.get('run-start')?.({ sender, senderFrame: sender?.mainFrame }, { scenario: 'ten_seconds', speed: 0.001, paused: false })
      for (const input of all) {
        // "run-next" waits for news, so nobody waits for it.
        await Promise.race([(async () => handler({ sender, senderFrame: sender?.mainFrame }, input, input))().catch(() => undefined), new Promise((done) => setTimeout(done, channel === 'run-next' ? 1 : 30_000))])
        count++
      }
    }
    return count
  }, [inputs, fresh] as const)
  const lines = () => log(folder).filter((l) => !('pid' in l))
  /** Only calls that the shell makes itself, in the form that it gives them. */
  const known = new Set(['hello', 'start', 'pause', 'resume', 'stop', 'step', 'speed', 'watch_link', 'unwatch_link'])

  // First without leave: the question answers "Do not run".
  expect(await attack(false)).toBe(live.answered.length * inputs.length)
  expect(calls(folder).filter((c) => c === 'hello').length).toBeGreaterThan(0) // the attack did reach an engine
  expect(calls(folder)).not.toContain('trust')
  expect(existsSync(resolve(folder, 'started'))).toBe(false)

  // Then against an engine that runs, so that the calls of a run get through too.
  writeFileSync(resolve(folder, 'engine.json'), JSON.stringify({ mode: 'good' }))
  await attack(true)
  expect([...new Set(calls(folder))].sort()).toEqual([...known].sort())
  expect(calls(folder)).not.toContain('trust')
  for (const line of lines()) {
    expect(Object.keys(line)).toEqual(['id', 'call'])
    expect(known).toContain(Object.keys(line['call'] as object)[0])
  }
  await app.close()
})

test('no engine is left behind: project closed, window closed, app ended hard', async () => {
  const { env, project } = ground('ends')
  const folder = project('good', LONG)
  const run = async (page: Page) => {
    await settled(page)
    await button(page, 'Run').click()
    await expect(phase(page)).toHaveText('Running')
    const pid = pidOf(folder)
    expect(alive(pid)).toBe(true)
    return pid
  }
  const { app, page } = await start(folder, env)
  let pid = await run(page)
  await page.getByRole('button', { name: 'Check again' }).click()
  await expect(page.getByText('Checking…')).toHaveCount(0)
  expect(alive(pid)).toBe(true) // a check does not end the run
  await page.getByRole('button', { name: 'All projects' }).click()
  await expect.poll(() => alive(pid)).toBe(false)
  await page.locator('[data-recent="my robot & co"]').click()
  await expect(phase(page)).toHaveText('Not started') // nothing of the old run is seen
  await expect(page.locator('.run-panel')).toHaveCount(0)

  // An engine that does not listen when its input is closed is stopped, also when the app closes.
  project('deaf')
  pid = await run(page)
  const closed = Date.now()
  await app.evaluate(({ BrowserWindow }) => { BrowserWindow.getAllWindows()[0]?.close() }).catch(() => undefined)
  await expect.poll(() => alive(pid)).toBe(false)
  // The app gave it its two seconds and then stopped it. (On Windows it would also die with an app that does not wait.)
  expect(Date.now() - closed).toBeGreaterThan(1500)
  await app.close().catch(() => undefined)

  project('good', LONG)
  const second = await start(folder, env)
  pid = await run(second.page)
  const main = await second.app.evaluate(() => process.pid) // app.process() is only the shell around it
  const at = Date.now()
  process.kill(main, 'SIGKILL')
  await expect.poll(() => alive(main)).toBe(false)
  const mainGone = Date.now() - at
  await expect.poll(() => alive(pid)).toBe(false)
  console.log(`ended hard: the app was gone after ${mainGone} ms, the engine after ${Date.now() - at} ms`)
})

test('an engine that breaks off is explained, and the next run works', async () => {
  const { env, project } = ground('broken')
  const folder = project('garbage')
  const { app, page, complaints } = await start(folder, env)
  await settled(page)
  for (const [mode, words] of [['garbage', 'not JSON text'], ['wrong-form', 'in a form that this app does not know'], ['ends-early', 'It said: the stand-in gives up'], ['refuses', 'the part <u>sensor</u> has no behaviour']] as const) {
    project(mode)
    await button(page, 'Run').click()
    await expect(page.locator('.run-problem')).toContainText(words)
    await expect(button(page, 'Run')).toBeEnabled()
    await page.locator('.run-problem').getByRole('button', { name: 'Close' }).click()
  }
  project('good')
  await fast(page).check()
  await button(page, 'Run').click()
  await expect(phase(page)).toHaveText('Ended. Passed')
  expect(complaints).toEqual([])
  await app.close()
})

test('a project that changes during a run: the app says so', async () => {
  const { env, project } = ground('changed')
  const folder = project('good', LONG)
  const { app, page } = await start(folder, env)
  await settled(page)
  await button(page, 'Run').click()
  await expect(phase(page)).toHaveText('Running')
  const words = page.getByText('The project has changed since this run started.')
  await page.getByRole('button', { name: 'Check again' }).click()
  await expect(page.getByText('Checking…')).toHaveCount(0)
  expect(await page.evaluate(() => (window as unknown as { mechmesh: { run: { changed(): Promise<unknown> } } }).mechmesh.run.changed())).toEqual({ ok: false })
  await expect(words).toHaveCount(0)
  writeFileSync(resolve(folder, 'project.yaml'), 'format: 1\n# changed\n')
  await page.evaluate(() => window.dispatchEvent(new Event('focus')))
  await expect(words).toBeVisible()
  await page.screenshot({ path: `${pictures}run-changed.png` })
  await button(page, 'Stop').click()
  await expect(phase(page)).toHaveText('Ended. Stopped by you')
  await button(page, 'Run again').click() // the new run has the new project
  await expect(words).toHaveCount(0)
  await app.close()
})

test('a prepared example has no Run, and says why', async () => {
  const { env } = ground('prepared')
  const { app, page } = await start(`${APP}fixtures/ground-robot`, env)
  await settled(page)
  await expect(page.locator('.run-bar')).toContainText('This is a prepared example for looking only, so it cannot run.')
  await expect(page.locator('.run-bar button')).toHaveCount(0)
  const refused = await page.evaluate(() => (window as unknown as { mechmesh: { run: { start(w: object): Promise<{ error?: string }> } } }).mechmesh.run.start({ duration_ns: 5, speed: 1, paused: false }))
  expect(refused.error).toContain('This is a prepared example.')
  await app.close()
})
