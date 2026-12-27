// What an independent reader found in the window (27 December 2026), one test for each finding, with the real program.
import { chmodSync, cpSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect, test, type Page } from '@playwright/test'
import { between, drawingGround, hold, middle, REAL, settled, shut, slowly, start } from './open'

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
  // The page stands still for 3 s when the first answer is on the screen, as it did with this size before S5 was repaired.
  await page.evaluate(() => {
    const bar = document.querySelector('.bar')
    const wait = new MutationObserver(() => {
      if (!document.querySelector('[title^="Undo: "]')) return
      wait.disconnect()
      for (const end = performance.now() + 3000; performance.now() < end; );
    })
    if (bar) wait.observe(bar, { subtree: true, attributes: true, childList: true })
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

for (const how of ['Escape', 'a click elsewhere', 'nothing'] as const)
  test(`S3: a line that was let go before the verdict came, and then ${how}`, async () => {
    const g = ground(`s3-${how.replaceAll(' ', '-')}`)
    const text = ROBOT.slice(0, ROBOT.indexOf('links:'))
    writeFileSync(g.file, text)
    const { page } = await start(g.folder, { ...g.env, MECHMESH_BIN: slowly(resolve(g.folder, '..'), 2500, 'fits') })
    await settled(page)
    // Both boxes show all their ports, so that the line can end at one before the verdict is there.
    for (const part of ['gps', 'computer']) await page.locator(`[data-part="${part}"] .more`).click()
    await page.getByRole('button', { name: 'Show everything' }).click()
    await settled(page)
    await hold(page, await middle(page, '[data-port="gps.uart"]'), await middle(page, '[data-port="computer.uart0"]'))
    await page.mouse.up()
    const words = page.locator('.pull-words')
    await expect(words).toContainText('Escape or a click gives this line up')
    await expect(page.getByTestId('waits')).toBeVisible()
    if (how === 'Escape') await page.keyboard.press('Escape')
    if (how === 'a click elsewhere') await page.mouse.click(400, 740)
    await expect(words).toHaveCount(0, { timeout: 10_000 })
    await page.waitForTimeout(3000) // the verdict comes now, and an edit would be made
    await quiet(page)
    if (how === 'nothing') expect(g.text()).toContain('gps_computer')
    else expect(g.text()).toBe(text)
  })

test('S2: Ctrl+Z more often than there are steps does nothing, and Ctrl+Y after it is done', async () => {
  const g = robot('s2')
  const { page } = await start(g.folder, g.env)
  await settled(page)
  await page.locator('.bar .project').click()
  await field(page, 'world.seed').fill('5')
  await page.keyboard.press('Enter')
  await quiet(page)
  await page.locator('.bar .project').focus()
  for (let i = 0; i < 5; i++) await page.keyboard.press('Control+z')
  await page.keyboard.press('Control+y')
  await quiet(page)
  await expect.poll(g.text).toContain('seed: 5')
  await expect(page.getByRole('alert')).toHaveCount(0)
})

const WRONG = 'format: 1\nkind: layout\ncomponents:\n  gps:\n    at: ["a", {}]\n'
const offer = (page: Page) => page.getByRole('button', { name: 'Throw the drawing away and arrange again' })

test('S4: a drawing that cannot be read: the window says which file and why, and asks before it gives the drawing up', async () => {
  const g = robot('s4')
  writeFileSync(g.layout, WRONG)
  const { page } = await start(g.folder, g.env)
  await settled(page)
  const trouble = page.locator('.layout-trouble')
  await expect(trouble).toContainText("project.layout.yaml, line 5: components.gps.at.0: 'a' is not of type 'number'")
  await expect(page.locator('.findings')).toContainText('Line 5 of project.layout.yaml')
  await offer(page).click()
  const question = page.locator('dialog.question')
  await expect(question).toContainText('Nothing of the project itself changes.')
  await question.getByRole('button', { name: 'Keep the file' }).click()
  await expect(question).toHaveCount(0)
  expect(readFileSync(g.layout, 'utf8')).toBe(WRONG)
  // The program of 27 December 2026 refuses to forget what it cannot read. Its sentence is shown, and nothing is lost.
  // When it can do it, this ends in the same state as the next test, and these lines go.
  await offer(page).click()
  await question.getByRole('button', { name: 'Throw it away' }).click()
  await expect(page.locator('.messages .refused', { hasText: 'project.layout.yaml cannot be read' })).toHaveCount(1)
  expect(readFileSync(g.layout, 'utf8')).toBe(WRONG)
  expect(g.text()).toBe(ROBOT)
})

test('S4: with a program that can forget such a drawing, the boxes can be moved again', async () => {
  const g = robot('s4-forgets')
  writeFileSync(g.layout, WRONG)
  // Stands for that program: it puts a drawing there that can be read, and then lets the real one forget it.
  const bin = between(
    resolve(g.folder, '..'),
    `import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { readFileSync, writeFileSync } from 'node:fs'
let input = process.argv.includes('--request') ? readFileSync(0, 'utf8') : ''
if (input.includes('"forget":true')) {
  const good = 'format: 1\\nkind: layout\\ncomponents:\\n  gps: { at: [1, 2] }\\n'
  writeFileSync(${JSON.stringify(g.layout)}, good)
  const request = JSON.parse(input)
  request.made_for['project.layout.yaml'] = 'sha256:' + createHash('sha256').update(good).digest('hex')
  input = JSON.stringify(request)
}
const env = { ...process.env }
delete env.ELECTRON_RUN_AS_NODE
const r = spawnSync(${JSON.stringify(REAL ?? '')}, process.argv.slice(2), { input, env, maxBuffer: 1 << 28 })
process.stdout.write(r.stdout)
process.stderr.write(r.stderr)
process.exitCode = r.status
`,
  )
  const { page } = await start(g.folder, { ...g.env, MECHMESH_BIN: bin })
  await settled(page)
  await offer(page).click()
  await page.locator('dialog.question').getByRole('button', { name: 'Throw it away' }).click()
  await expect(page.locator('.layout-trouble')).toHaveCount(0)
  await expect(page.locator('.findings')).not.toContainText('project.layout.yaml')
  await quiet(page)
  const at = await middle(page, '[data-part="gps"] .head')
  await hold(page, at, { x: at.x + 200, y: at.y + 60 })
  await page.mouse.up()
  await expect.poll(() => existsSync(g.layout) && readFileSync(g.layout, 'utf8')).toContain('gps')
  expect(g.text()).toBe(ROBOT)
})

test('S5: a project of 2,000 parts is on the map in less than a minute, and the window says that it is large', async () => {
  // The minute is the rule on a developer's PC. A machine of GitHub is several times slower and only shows that the map
  // comes at all and says what it is doing (the first run there did not reach the first sentence within the minute).
  const limit = process.env['CI'] ? 300_000 : 60_000
  test.setTimeout(240_000 + 3 * limit)
  const g = many('s5', 2000)
  const { page, app } = await start(g.folder, g.env)
  // The sentence 'Drawing 2000 parts.' is on the screen only while the map is being drawn. Whether a test sees it depends
  // on which is faster, the program or the start of the test: on a machine of GitHub it was missed in two runs of three,
  // also with five minutes to wait. So it is not asked here; what stays on the screen is asked. A test that shows the
  // sentence with a program that is slow on purpose is still owed.
  await expect(page.locator('.react-flow__node').first()).toBeVisible({ timeout: limit }) // it was 131 s before
  await expect(page.getByText('This project is large: every change takes several seconds.')).toBeVisible()
  await expect.poll(await shut(app), { timeout: 60_000 }).toBe(false)
})

test('N1: a refused text that differs from the file only in a space keeps its mark and stays in the input', async () => {
  const g = robot('n1')
  writeFileSync(g.file, ROBOT.replace('name: rover', 'name: rover\ndescription: ab'))
  const { page } = await start(g.folder, g.env)
  await settled(page)
  await page.locator('.bar .project').click()
  chmodSync(g.file, 0o444)
  try {
    await field(page, 'description').fill('a b')
    await page.keyboard.press('Enter')
    await expect(page.locator('[data-field="description"] .not-saved')).toContainText('Not saved')
    await quiet(page)
    await expect(field(page, 'description')).toHaveValue('a b')
  } finally {
    chmodSync(g.file, 0o644)
  }
})

test('N3: a project that can only be looked at says so in the bar', async () => {
  const g = robot('n3')
  const root = resolve(g.folder, '..')
  // An example is a folder in "examples" beside the program. This is a program of the test, with such a folder.
  const bin = slowly(root, 0)
  const example = resolve(root, 'examples/rover')
  mkdirSync(example, { recursive: true })
  cpSync(g.file, resolve(example, 'project.yaml'))
  const { page } = await start(example, { ...g.env, MECHMESH_BIN: bin })
  await settled(page)
  await expect(page.getByTestId('look-only')).toHaveText('Can only be looked at')
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toHaveCount(0)
})

test('N4: a project that cannot be read shows nothing to change it with, until it can be read', async () => {
  const g = robot('n4')
  writeFileSync(g.file, `${ROBOT}  : [\n`)
  const { page } = await start(g.folder, g.env)
  await expect(page.getByText('There is no map yet')).toBeVisible()
  await expect(page.getByTestId('look-only')).toBeVisible()
  for (const name of ['Undo', 'Redo', 'Rename']) await expect(page.getByRole('button', { name, exact: true })).toHaveCount(0)
  await expect(page.getByPlaceholder(/Enter adds the marked part/)).toHaveCount(0)
  writeFileSync(g.file, ROBOT)
  await page.getByRole('button', { name: 'Check again' }).click()
  await settled(page)
  await expect(page.getByTestId('look-only')).toHaveCount(0)
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeVisible()
  await expect(page.getByPlaceholder(/Enter adds the marked part/)).toBeVisible()
})
