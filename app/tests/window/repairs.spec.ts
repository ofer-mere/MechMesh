// What an independent reader found in the window (27 December 2026), one test for each finding, with the real program.
import { readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect, test, type Page } from '@playwright/test'
import { drawingGround, REAL, settled, shut, start } from './open'

test.skip(REAL === undefined, 'MECHMESH_REAL_BIN names no real mechmesh program')

function ground(name: string) {
  const g = drawingGround(`repairs-${name}`, null)
  const file = resolve(g.folder, 'project.yaml')
  return { ...g, file, layout: resolve(g.folder, 'project.layout.yaml'), text: () => readFileSync(file, 'utf8') }
}

/** Many computers, every two of them joined by a cable. */
function many(name: string, parts: number) {
  const g = ground(name)
  const c = (i: number) => `c${String(i).padStart(4, '0')}`
  const all = Array.from({ length: parts }, (_, i) => i)
  writeFileSync(
    g.file,
    `format: 1\nkind: project\nname: many\nlibraries:\n  lib: core\nworld:\n  start: "2026-06-01T10:00:00Z"\n  seed: 1\ncomponents:\n${all.map((i) => `  ${c(i)}: { type: lib/linux-computer }\n`).join('')}links:\n${all
      .filter((i) => i % 2 === 0)
      .map((i) => `  k${i}: { cable: lib/serial-cable, ports: [${c(i)}.uart0, ${c(i + 1)}.uart0] }\n`)
      .join('')}`,
  )
  return g
}
const ROBOT = `# keep this line
format: 1
kind: project
name: rover
libraries: { lib: core }
world:
  start: "2026-06-01T10:00:00Z"
  seed: 1
components:
  computer: { type: lib/linux-computer }
  gps: { type: lib/gps-receiver }
links:
  gps_computer: { cable: lib/serial-cable, ports: [gps.uart, computer.uart0] }
`
const robot = (name: string) => {
  const g = ground(name)
  writeFileSync(g.file, ROBOT)
  return g
}
const quiet = (page: Page) => expect(page.getByText('Saving…')).toHaveCount(0)
const field = (page: Page, name: string) => page.locator(`[data-field="${name}"] input`)

test('B2: a large project closes only when everything is written, also while the page stands still', async () => {
  test.setTimeout(180_000)
  const g = many('b2', 600)
  const { app, page } = await start(g.folder, g.env)
  await expect(page.locator('.react-flow__node').first()).toBeVisible({ timeout: 60_000 })
  await page.locator('.bar .project').click()
  // The question of the system cannot be clicked by a test. That it came is enough: then nothing was lost in silence.
  await app.evaluate(({ dialog }) => {
    dialog.showMessageBox = () => Promise.resolve({ response: 0, checkboxChecked: false })
  })
  await field(page, 'world.seed').fill('5')
  await page.keyboard.press('Tab')
  await field(page, 'description').fill('typed and not left')
  const alive = await shut(app)
  await expect.poll(alive, { timeout: 120_000 }).toBe(false)
  expect(g.text()).toContain('seed: 5')
  expect(g.text()).toContain('typed and not left')
})

for (const way of ['the focus', 'Check again', 'nothing'] as const)
  test(`B1: "Remove them all" removes what the question showed, after ${way}`, async () => {
    const g = robot(`b1-${way.replace(' ', '-')}`)
    const { app, page } = await start(g.folder, g.env)
    await settled(page)
    await page.locator('[data-part="gps"] .head').click()
    await page.getByRole('button', { name: 'Delete gps' }).click()
    const question = page.locator('dialog.question')
    await expect(question.locator('li')).toHaveCount(1)
    if (way === 'nothing') {
      await question.getByRole('button', { name: 'Remove them all' }).click()
      await expect(page.locator('[data-part="gps"]')).toHaveCount(0)
      expect(g.text()).not.toContain('gps')
      return
    }
    const more = `${ROBOT}scenarios:\n  cut: { duration: 10s, events: [ { at: 1s, cut: gps_computer } ] }\ntests:\n  gps_ok: { check: gps.uart.dropped, equals: 0 }\n`
    writeFileSync(g.file, more)
    if (way === 'the focus') await page.evaluate(() => { window.dispatchEvent(new Event('focus')) })
    else
      await app.evaluate(({ Menu }) => {
        Menu.getApplicationMenu()?.getMenuItemById('check-again')?.click()
      })
    await expect(question).toHaveCount(0)
    await expect(page.getByText('The project changed while this question was open. Ask again.')).toBeVisible()
    await quiet(page)
    expect(g.text()).toBe(more)
  })

test('B4: "Check again" after a change from outside says that the history is gone', async () => {
  const g = robot('b4')
  const { page } = await start(g.folder, g.env)
  await settled(page)
  await page.locator('.bar .project').click()
  await field(page, 'world.seed').fill('5')
  await page.keyboard.press('Enter')
  await quiet(page)
  writeFileSync(g.file, g.text().replace('seed: 5', 'seed: 7'))
  await page.getByRole('button', { name: 'Check again' }).click()
  await expect(page.getByText('The file was changed outside. Earlier steps can no longer be undone here.')).toBeVisible()
  await expect(page.getByTitle('Nothing to undo')).toBeVisible()
})

test('B3: the window says it once when the oldest of more than 200 steps goes', async () => {
  test.setTimeout(240_000)
  const g = robot('b3')
  const { page } = await start(g.folder, g.env)
  await settled(page)
  await page.locator('.bar .project').click()
  const words = page.getByText('Undo keeps the last 200 changes. Older ones can no longer be undone.')
  for (let i = 1; i <= 202; i++) {
    await field(page, 'world.seed').fill(String(100 + i))
    await page.keyboard.press('Enter')
    await expect.poll(g.text).toContain(`seed: ${100 + i}`)
    await quiet(page)
    if (i === 200) await expect(words).toHaveCount(0)
  }
  await expect(words).toHaveCount(1)
  await expect(words).not.toContainText('times')
})
