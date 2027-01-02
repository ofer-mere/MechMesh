// Changes by a click in the real window, with a stand-in engine (tests/stand-in/faults.mjs).
import { expect as plain, test, type Page } from '@playwright/test'
import type { Actions } from '../../src/shared/control.gen'
import { EMPTY, play, press, signOf, THINGS } from './scene'

const expect = plain.configure({ timeout: 15_000 })
const BUS = '.react-flow__node[data-id="link:drive_can"]'
const DRIVE = '.react-flow__node[data-id="part:drive_left"]'
const LONG = { bad_wifi: 600e9, long_drive: 600e9 }
const action = (page: Page, label: string) => page.locator('.faults .action').filter({ has: page.getByRole('button', { name: label, exact: true }) })
const pick = (page: Page, thing: string) => page.locator('.faults .chooser select').selectOption(thing)

test('a link is cut for a time, and the map says so in words and in its line', async () => {
  const { app, page, sent, complaints } = await play('cut', { scenarios: LONG, things: THINGS })
  await press(page, 'Run')
  await page.locator(BUS).click()
  const cut = action(page, 'Cut the link')
  expect(await signOf(page, BUS, '::after')).toBe('')
  const before = await page.locator('[data-of="drive_can"] .wire').first().evaluate((e) => getComputedStyle(e).strokeDasharray)
  await cut.locator('.lasts').fill('2s')
  await cut.getByRole('button').click()
  await expect(cut.getByRole('status')).toContainText('Done. It takes effect at')
  await expect.poll(() => signOf(page, BUS, '::after')).toBe('✕ does not work now')
  // Not by colour alone: the line has other dots as well.
  expect(await page.locator('[data-of="drive_can"] .wire').first().evaluate((e) => getComputedStyle(e).strokeDasharray)).not.toBe(before)
  await expect(page.locator('[data-change]').first()).toContainText('by you drive_can: cut')
  await expect.poll(() => signOf(page, BUS, '::after')).toBe('') // its two seconds are over
  await expect(page.locator('[data-change]').first()).toContainText('repaired (its time is over)')
  expect(sent('act')).toEqual([{ cut: 'drive_can', for: '2s' }])
  expect(complaints).toEqual([])
  await app.close()
})

test('a part without power, a pulled plug and a changed value have signs of their own', async () => {
  const { app, page, sent } = await play('signs', { scenarios: LONG, things: THINGS })
  await press(page, 'Run')
  await page.locator(DRIVE).click()
  await action(page, 'Switch off').getByRole('button').click()
  await expect.poll(() => signOf(page, DRIVE, '::after')).toBe('⏻ no power')
  await action(page, 'Pull the plug').getByRole('button').click()
  await expect.poll(() => signOf(page, '[data-port="drive_left.can"]', '::after')).toBe('⏏ pulled out')
  await pick(page, 'part:gps')
  await action(page, 'Mode').locator('select').selectOption('jammed')
  await action(page, 'Mode').getByRole('button').click()
  await expect.poll(() => signOf(page, '.react-flow__node[data-id="part:gps"]', '::after')).toContain('✎ changed at')
  await pick(page, 'part:drive_left')
  await action(page, 'Switch on').getByRole('button').click()
  await expect.poll(() => signOf(page, DRIVE, '::after')).toBe('')
  expect(sent('act')).toEqual([{ power_off: 'drive_left' }, { unplug: 'drive_left.can' }, { set: 'gps.mode', to: 'jammed' }, { power_on: 'drive_left' }])
  // The list is fixed for a run, so it is asked for once, and once more for the next run.
  await page.waitForTimeout(1500)
  expect(sent('actions').length).toBe(1)
  await press(page, 'Stop')
  await press(page, 'Run again')
  await expect.poll(() => sent('actions').length).toBe(2)
  await expect(page.locator('.faults .action').first()).toBeVisible()
  await app.close()
})

test('a refusal is shown in the words of the engine, and an unknown action as text without a button', async () => {
  const { app, page, sent } = await play('refused', { scenarios: LONG, things: THINGS })
  await press(page, 'Run')
  await pick(page, 'link:drive_can')
  const disturb = action(page, 'Disturb frames')
  await disturb.getByRole('button').click()
  await expect(disturb.getByRole('status')).toHaveText('Not done. Type a value first.')
  expect(sent('act')).toEqual([])
  await disturb.locator('input').first().fill('300%')
  await disturb.getByRole('button').click()
  await expect(disturb.getByRole('status')).toHaveText('Not done. 300% is no share <b>from 0% to 100%</b>.')
  await pick(page, 'part:gps')
  const unknown = page.locator('.action.unknown')
  await expect(unknown).toContainText('Heat the part')
  await expect(unknown).toContainText('heat: gps, by: <b>40</b>')
  await expect(unknown.locator('button, b')).toHaveCount(0)
  await app.close()
})

test('a program without this interface runs as before, and the page says why nothing can be changed', async () => {
  const { app, page } = await play('old', { scenarios: LONG })
  await press(page, 'Run')
  await expect(page.locator('.no-faults')).toHaveText('Nothing can be changed by a click in this run: This call is not known.')
  await expect(page.locator('.faults')).toHaveCount(0)
  await expect(page.locator('.run-panel .traffic')).toBeVisible()
  await press(page, 'Stop')
  await press(page, 'Report')
  await expect(page.locator('.report-page [role="alert"]')).toHaveText('There is no report of this run. This call is not known.')
  await app.close()
})

test('the chosen scenario is the one that runs, and news that was left out is told', async () => {
  const { app, page, sent } = await play('scenario', { scenarios: LONG, things: THINGS, skipped: 41, events: [{ at_ns: 1, does: { note: { text: 'it <i>begins</i>' } } }] })
  await page.getByLabel('Scenario').selectOption('long_drive')
  await press(page, 'Run')
  await expect(page.locator('[data-change]')).toContainText('by the scenario Note: it <i>begins</i>')
  await expect(page.getByTestId('changes-missing')).toHaveText('41 not shown here.')
  expect(sent('start')).toMatchObject([{ scenario: 'long_drive' }])
  await app.close()
})

/** Presses Tab until the element is reached, as a person without a mouse does. */
async function tabTo(page: Page, selector: string) {
  for (let i = 0; i < 250; i++) {
    if (await page.evaluate((s) => document.activeElement?.matches(s) ?? false, selector)) return
    await page.keyboard.press('Tab')
  }
  throw new Error(`${selector} cannot be reached with Tab`)
}

test('everything works with the keyboard alone', async () => {
  const { app, page, sent } = await play('keys', { scenarios: LONG, things: THINGS, bodies: 2, report: EMPTY })
  await tabTo(page, '.run-bar .go-on')
  await page.keyboard.press('Enter')
  await expect(page.locator('.faults')).toBeVisible()
  await tabTo(page, '.chooser select')
  await page.keyboard.type('link drive')
  await expect(action(page, 'Cut the link')).toBeVisible()
  await tabTo(page, '.action .lasts')
  await page.keyboard.type('9s')
  await page.keyboard.press('Enter')
  await expect.poll(() => sent('act')).toEqual([{ cut: 'drive_can', for: '9s' }])
  await tabTo(page, '.views button:nth-child(2)')
  await page.keyboard.press('Enter')
  await tabTo(page, '.plane')
  const scale = () => page.locator('.plane svg').getAttribute('data-scale').then(Number)
  const first = await scale()
  await page.keyboard.press('+')
  await expect.poll(scale).toBeGreaterThan(first)
  await page.keyboard.press('0')
  await expect.poll(scale).toBe(first)
  await tabTo(page, '.run-bar .buttons button:nth-child(3)')
  await page.keyboard.press('Enter')
  await tabTo(page, '.views button:nth-child(3)')
  await page.keyboard.press('Enter')
  await expect(page.locator('.report-page h2')).toBeVisible()
  await tabTo(page, '.by-hand textarea')
  await tabTo(page, '.by-hand button')
  await page.keyboard.press('Enter')
  await expect(page.locator('.by-hand [role="status"]')).toHaveText('Copied.')
  await app.close()
})

test('the new channels pass on nothing but what was offered, whatever the page sends', async () => {
  const { app, page, sent } = await play('channels', { scenarios: LONG, things: THINGS })
  await press(page, 'Run')
  await expect(page.locator('.faults')).toBeVisible()
  await page.locator('.faults .chooser select').selectOption('link:drive_can')
  const line = { id: 1, call: { trust: { ask: 'x' } } }
  const answers = await app.evaluate(async ({ BrowserWindow, ipcMain }, bad) => {
    const sender = BrowserWindow.getAllWindows()[0]?.webContents
    const event = { sender, senderFrame: sender?.mainFrame }
    const handlers = (ipcMain as unknown as { _invokeHandlers: Map<string, (e: unknown, ...a: unknown[]) => Promise<unknown>> })._invokeHandlers
    const ask = async (channel: string, ...a: unknown[]) => JSON.stringify(await Promise.resolve(handlers.get(channel)?.(event, ...a)).catch((e: unknown) => ({ error: String(e) })))
    const out: string[] = []
    // The number of the run is right here, so the wish alone decides.
    for (const wish of bad) out.push(await ask('run-act', 1, wish))
    for (const number of [0, 2, '1', null, { call: 'trust' }]) for (const channel of ['run-act', 'run-actions', 'run-results']) out.push(await ask(channel, number, { event: { cut: 'drive_can' } }))
    return { bad: out, good: await ask('run-act', 1, { event: { cut: 'drive_can' } }) }
  }, [line, line.call, { event: line.call }, { event: { trust: 'x' } }, { event: { cut: 'power_24v' } }, { event: { cut: 'drive_can', trust: 'x' } }, { event: { cut: 'drive_can' }, trust: { ask: 'x' } }, { event: { set: 'drive_can.disturbed' }, to: `5%\n${JSON.stringify(line)}` }, JSON.stringify(line), null])
  // What the engine received comes first: an answer alone could be an error of the engine.
  expect(sent('act')).toEqual([{ cut: 'drive_can' }])
  expect(sent('trust')).toEqual([])
  expect(answers.bad.length).toBe(25)
  for (const a of answers.bad) expect(a).toMatch(/^\{"error":"/)
  expect(answers.good).toContain('at_ns') // the same way does lead to the engine
  expect(sent('report')).toEqual([])
  await app.close()
})

test('a part that crashed keeps its sign if "Switch on" starts nothing', async () => {
  const GPS = '.react-flow__node[data-id="part:gps"]'
  const on: Actions['things'][number] = { on: { kind: 'part', path: 'gps' }, actions: [{ event: { power_on: 'gps' }, label: 'Switch on', can_last: false }, { event: { restart: 'gps' }, label: 'Restart', can_last: false }] }
  const { app, page } = await play('dead', { scenarios: LONG, things: [on], lives: [{ part: 'gps', time_ns: 1e8, what: 'crashed', kind: 'ValueError', text: 'x' }] })
  await press(page, 'Run')
  await expect.poll(() => signOf(page, GPS, '::after')).toBe('✕ crashed at 0.1 s')
  await pick(page, 'part:gps')
  await action(page, 'Switch on').getByRole('button').click()
  await expect(page.locator('[data-change]').first()).toContainText('switched on')
  expect(await signOf(page, GPS, '::after')).toBe('✕ crashed at 0.1 s')
  await action(page, 'Restart').getByRole('button').click()
  await expect.poll(() => signOf(page, GPS, '::after')).toBe('')
  await app.close()
})

test('a plug that is pulled among very many changes keeps its sign, and the rest is counted', async () => {
  const note = { at_ns: 1e8, does: { note: { text: 'x' } } }
  const plug = { at_ns: 1e8, does: { port: { port: 'drive_left.can', change: { plug: { inside: false } } } } }
  const { app, page } = await play('burst', { scenarios: LONG, things: THINGS, events: [plug, ...Array.from({ length: 130_000 }, () => note)] })
  await app.evaluate(() => {
    const seen: string[] = []
    ;(globalThis as unknown as { faults: string[] }).faults = seen
    process.on('uncaughtException', (e) => { seen.push(String(e)) })
  })
  await press(page, 'Run')
  await expect(page.getByTestId('changes-missing')).toHaveText('129,801 not shown here.')
  await expect.poll(() => signOf(page, '[data-port="drive_left.can"]', '::after')).toBe('⏏ pulled out')
  expect(await app.evaluate(() => (globalThis as unknown as { faults: string[] }).faults)).toEqual([])
  await app.close()
})

test('a second click that comes too soon is told, and the first one still gets its answer', async () => {
  const { app, page, sent } = await play('two-clicks', { scenarios: LONG, things: THINGS })
  await press(page, 'Run')
  await pick(page, 'part:drive_left')
  await page.evaluate(() => { document.querySelectorAll<HTMLButtonElement>('.faults .action button').forEach((b, i) => { if (i < 2) b.click() }) })
  await expect(action(page, 'Switch off').getByRole('status')).toContainText('Done.')
  await expect(action(page, 'Switch on').getByRole('status')).toHaveText('Not done. The change before this one has no answer yet. Try it again.')
  expect(sent('act')).toEqual([{ power_off: 'drive_left' }])
  await app.close()
})

test('a part that is gone and a plug that is out are shown from the state alone', async () => {
  const GPS = '.react-flow__node[data-id="part:gps"]'
  const PORT = '[data-port="drive_left.can"]'
  // The state says it, and no news came.
  const said = await play('state-says', { scenarios: LONG, state: { parts: { gps: { powered: true, gone: { what: 'no-answer', time_ns: 3e9 } } }, unplugged: ['drive_left.can'] } })
  await press(said.page, 'Run')
  await expect.poll(() => signOf(said.page, GPS, '::after')).toBe('✕ gave no answer at 3 s')
  await expect.poll(() => signOf(said.page, PORT, '::after')).toBe('⏏ pulled out')
  await said.app.close()

  // The news came, and the state says that none of it holds.
  const told = await play('news-says', {
    scenarios: LONG, silent: true,
    lives: [{ part: 'gps', time_ns: 1e8, what: 'crashed', kind: 'ValueError', text: 'x' }],
    events: [{ at_ns: 1e8, does: { port: { port: 'drive_left.can', change: { plug: { inside: false } } } } }],
  })
  await press(told.page, 'Run')
  await expect(told.page.locator('[data-change]')).toContainText('plug pulled out')
  await expect(told.page.locator('.parts')).toContainText('crashed')
  expect([await signOf(told.page, GPS, '::after'), await signOf(told.page, PORT, '::after')]).toEqual(['', ''])
  await told.app.close()
})
