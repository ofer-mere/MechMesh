// What an independent reader found in the window (27 December 2026), one test for each finding, with the real program.
import { readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect, test, type Page } from '@playwright/test'
import { drawingGround, REAL, shut, start } from './open'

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
const field = (page: Page, name: string) => page.locator(`[data-field="${name}"] input`)

test('B2: a large project closes only when everything is written, also while the page stands still', async () => {
  test.setTimeout(180_000)
  const g = many('b2', 600)
  const { app, page } = await start(g.folder, g.env)
  await expect(page.locator('.react-flow__node').first()).toBeVisible({ timeout: 60_000 })
  await page.locator('.bar .project').click()
  // The question of the system cannot be clicked by a test. That it came is enough: then nothing was lost in silence.
  await app.evaluate(({ dialog }) => {
    dialog.showMessageBox = (() => Promise.resolve({ response: 0, checkboxChecked: false })) as unknown as typeof dialog.showMessageBox
  })
  await field(page, 'world.seed').fill('5')
  await page.keyboard.press('Tab')
  await field(page, 'description').fill('typed and not left')
  const alive = await shut(app)
  await expect.poll(alive, { timeout: 120_000 }).toBe(false)
  expect(g.text()).toContain('seed: 5')
  expect(g.text()).toContain('typed and not left')
})
