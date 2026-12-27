// The panel in the real window. Tests with "real" use the real mechmesh program and are skipped without it.
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import type { Operation } from '../../src/shared/editing'
import { APP, pictures, settled, STAND_IN, start } from './open'

const REPO = resolve(APP, '..')
const named = process.env['MECHMESH_REAL_BIN'] ?? (process.platform === 'win32' ? resolve(REPO, '.cache/bin/mechmesh.exe') : undefined)
const REAL = named !== undefined && existsSync(named) ? named : undefined

function ground(name: string) {
  const root = resolve(REPO, '.cache/tmp/draw-panel', name)
  rmSync(root, { recursive: true, force: true })
  const folder = resolve(root, 'rover')
  mkdirSync(resolve(root, 'app-data'), { recursive: true })
  mkdirSync(folder)
  const file = resolve(folder, 'project.yaml')
  return { root, folder, file, env: { MECHMESH_USER_DATA: resolve(root, 'app-data') }, text: () => readFileSync(file, 'utf8') }
}

/** A project for the stand-in, which behaves as `how` says. */
function pretend(name: string, how: Record<string, unknown>) {
  const g = ground(name)
  writeFileSync(g.file, 'format: 1\n')
  const steer = (next: Record<string, unknown>) => {
    writeFileSync(resolve(g.folder, 'stand-in.json'), JSON.stringify({ fixture: 'arm', ...next }))
  }
  steer(how)
  const sent = () =>
    readFileSync(resolve(g.folder, 'stand-in-calls.jsonl'), 'utf8')
      .trim()
      .split('\n')
      .map((l) => JSON.parse(l) as { argv: string[]; stdin: string })
  const edits = () => sent().flatMap((c) => (c.stdin === '' ? [] : [(JSON.parse(c.stdin) as { ops?: Operation[] }).ops ?? 'take_back']))
  return { ...g, steer, sent, edits }
}

/** A script between the app and a program, so that a test can change or slow down what the program says. */
function between(root: string, code: string) {
  const file = resolve(root, 'between.mjs')
  writeFileSync(file, code)
  return file
}
const slowly = (root: string, milliseconds: number) =>
  between(
    root,
    `import { spawnSync } from 'node:child_process'
const input = process.argv.includes('--request') ? (await import('node:fs')).readFileSync(0) : ''
if (process.argv[2] === 'edit') await new Promise((done) => setTimeout(done, ${milliseconds}))
const env = { ...process.env }
delete env.ELECTRON_RUN_AS_NODE
const r = spawnSync(${JSON.stringify(REAL ?? '')}, process.argv.slice(2), { input, env, maxBuffer: 1 << 28 })
process.stdout.write(r.stdout)
process.stderr.write(r.stderr)
process.exitCode = r.status
`,
  )

const alive = (pid: number) => {
  try {
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}
/** Closes the window as its button does. Playwright's own close waits for the programs too. */
const shut = async (app: ElectronApplication) => {
  const pid = await app.evaluate(({ BrowserWindow }) => {
    setTimeout(() => BrowserWindow.getAllWindows()[0]?.close())
    return process.pid
  })
  return () => alive(pid)
}
const field = (page: Page, name: string) => page.locator(`[data-field="${name}"]`)
const input = (page: Page, name: string) => field(page, name).locator('input')
const quiet = (page: Page) => expect(page.getByText('Saving…')).toHaveCount(0)
const undo = (page: Page) => page.getByRole('button', { name: 'Undo', exact: true })
const project = (page: Page) => page.locator('.bar .project')
const part = (page: Page, name: string) => page.locator(`[data-part="${name}"] .head`)
const menu = (app: ElectronApplication, id: string) =>
  app.evaluate(({ Menu }, item) => {
    Menu.getApplicationMenu()?.getMenuItemById(item)?.click()
  }, id)

const SMALL = `# keep this line
format: 1
kind: project
name: rover
libraries: { lib: core }
world: { start: "2026-06-01T10:00:00Z", seed: 1 }
bodies:
  box: { motion: fixed }
components:
  gps: { type: lib/gps-receiver, body: box }   # the receiver
  bridge: { type: lib/serial-to-ethernet }
links:
  cable: { cable: lib/serial-cable, ports: [gps.uart, bridge.serial] }
scenarios:
  cut: { duration: 10s, events: [ { at: 1s, cut: cable } ] }
`

test.describe('with the stand-in', () => {
  test('a value follows undo and redo, by button, key and menu; a text input keeps its own Ctrl+Z', async () => {
    const p = pretend('undo', { mark: '<img src=x>' })
    const { app, page, complaints } = await start(p.folder, p.env)
    await settled(page)
    await project(page).click()
    const seed = input(page, 'seed') // the stand-in gives this value: the number of edits in the file
    await expect(seed).toHaveValue('0')
    await expect(undo(page)).toBeDisabled()
    await seed.fill('77')
    await seed.press('Enter')
    await quiet(page)
    await expect(seed).toHaveValue('1') // what the project says, not what was typed
    await expect(undo(page)).toHaveAttribute('title', 'Undo: Do set <img src=x> (Ctrl+Z)')
    expect(await page.locator('.app img').count()).toBe(0)

    // In the input: the letters come back, the project stays.
    await seed.focus()
    await page.keyboard.press('End')
    await page.keyboard.type('5')
    await expect(seed).toHaveValue('15')
    await page.keyboard.press('Control+z')
    await expect(seed).toHaveValue('1')
    expect(p.text()).toContain('# edit')
    expect(p.edits()).toHaveLength(1)
    await page.keyboard.press('Escape') // drops what may be typed
    await project(page).focus()

    await page.keyboard.press('Control+z')
    await expect(seed).toHaveValue('0')
    expect(p.text()).toBe('format: 1\n')
    await page.keyboard.press('Control+Shift+Z')
    await expect(seed).toHaveValue('1')
    await undo(page).click()
    await expect(seed).toHaveValue('0')
    await menu(app, 'redo')
    await expect(seed).toHaveValue('1')
    await menu(app, 'undo')
    await expect(seed).toHaveValue('0')
    expect(p.text()).toBe('format: 1\n')
    expect(complaints).toEqual([])
    await app.close()
  })

  test('a removal with uses asks first, and does nothing until the answer', async () => {
    const p = pretend('uses', { edit: 'has-uses' })
    const { app, page, complaints } = await start(p.folder, p.env)
    await settled(page)
    await expect(undo(page)).toBeVisible()
    await part(page, 'gripper').click()
    await page.keyboard.press('Delete')
    const dialog = page.getByRole('dialog')
    await expect(dialog).toContainText('it is used in 1 place')
    await expect(dialog).toContainText('project.yaml, line 1 a cable ends there')
    await expect(dialog).toContainText('Undo brings these lines back only until you close the project or change the file outside the app.')
    await expect(page.locator('.messages')).toHaveCount(0)
    await page.screenshot({ path: `${pictures}question-uses.png` })
    await expect(dialog.getByRole('button', { name: 'Keep everything' })).toBeFocused()
    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)
    await expect(page.getByRole('alert')).toContainText('it is used in 1 place') // only a person takes it away
    await expect(page.locator('.card h2')).toHaveText('gripper') // Escape closed the question, not the card
    expect(p.text()).toBe('format: 1\n')

    await page.locator('.card .delete').click()
    await dialog.getByRole('button', { name: 'Remove them all' }).click()
    await quiet(page)
    expect(p.text()).toContain('# edit')
    const things = [{ kind: 'part', path: 'gripper' }]
    expect(p.edits()).toEqual([[{ remove: { things } }], [{ remove: { things } }], [{ remove: { things, with_uses: true } }]])
    // A port is not deleted, and neither is its part.
    await page.keyboard.press('Escape') // the card can lie over the port
    await page.locator('[data-port="gripper.bus"]').click()
    await page.keyboard.press('Delete')
    await page.waitForTimeout(300)
    expect(p.edits()).toHaveLength(3)
    expect(complaints).toEqual([])
    await app.close()
  })

  test('a lock: "No" is the usual button; after "Remove" the change is tried again', async () => {
    const p = pretend('lock', { edit: 'busy' })
    const { app, page, complaints } = await start(p.folder, p.env)
    await settled(page)
    await project(page).click()
    await input(page, 'seed').fill('9')
    await page.keyboard.press('Enter')
    const dialog = page.getByRole('dialog')
    await expect(dialog).toContainText('Another MechMesh may be writing this project. Remove the lock?')
    await expect(dialog.getByRole('button', { name: 'No' })).toBeFocused()
    await page.keyboard.press('Enter')
    await expect(dialog).toHaveCount(0)
    expect(p.sent().some((c) => c.argv.includes('--break-lock'))).toBe(false)
    await expect(input(page, 'seed')).toHaveValue('9')
    await expect(field(page, 'seed').locator('.not-saved')).toBeVisible()

    await input(page, 'seed').focus()
    await page.keyboard.press('Enter')
    await expect(dialog).toBeVisible()
    p.steer({ edit: 'ok' })
    await dialog.getByRole('button', { name: 'Remove the lock and try again' }).click()
    await expect(input(page, 'seed')).toHaveValue('1')
    expect(p.sent().filter((c) => c.argv.includes('--break-lock'))).toHaveLength(1)
    await expect(field(page, 'seed').locator('.not-saved')).toHaveCount(0)
    expect(complaints).toEqual([])
    await app.close()
  })

  test('a refusal is said in words, also at the input, and what was typed stays until it is given up', async () => {
    const p = pretend('refused', { edit: 'refused', mark: '<img src=x>' })
    const { app, page, complaints } = await start(p.folder, p.env)
    await settled(page)
    await project(page).click()
    await input(page, 'seed').fill('9')
    await page.keyboard.press('Enter')
    await expect(page.getByRole('alert')).toContainText('the stand-in refuses this <img src=x>')
    const seed = input(page, 'seed')
    const mark = field(page, 'seed').locator('.not-saved')
    await expect(seed).toHaveValue('9')
    await expect(seed).toHaveAttribute('aria-invalid', 'true')
    await expect(mark).toContainText('Not saved. the stand-in refuses this <img src=x>')
    expect(await page.locator('.app img').count()).toBe(0)
    await page.screenshot({ path: `${pictures}refused.png` })
    // It is still there when the card was closed and opened again, and passing by does not send it.
    await page.keyboard.press('Escape')
    await expect(seed).toHaveValue('0')
    await expect(mark).toHaveCount(0)
    await seed.fill('8')
    await page.keyboard.press('Enter')
    await expect(mark).toBeVisible()
    await page.locator('.card').getByRole('button', { name: 'Close' }).click()
    await project(page).click()
    await expect(seed).toHaveValue('8')
    await seed.focus()
    await page.keyboard.press('Tab')
    expect(p.edits()).toHaveLength(2)
    await mark.getByRole('button', { name: 'Back to what the file says' }).click()
    await expect(seed).toHaveValue('0')
    await expect(mark).toHaveCount(0)
    await page.getByRole('alert').getByRole('button', { name: 'Close' }).click()
    await expect(page.getByRole('alert')).toHaveCount(0)
    p.steer({ edit: 'changed-since' })
    await input(page, 'seed').fill('9')
    await page.keyboard.press('Enter')
    await expect(page.getByRole('alert')).toContainText('The file was changed outside.')
    expect(complaints).toEqual([])
    await app.close()
  })

  test('a kind of value that the app does not know is a text input that works', async () => {
    const p = pretend('new-kind', {})
    // The stand-in, but its parts list has a field of a new kind for the one value that it gives.
    const bin = between(
      p.root,
      `const write = process.stdout.write.bind(process.stdout)
if (process.argv[2] === 'library') process.stdout.write = (text) => {
  const answer = JSON.parse(text)
  answer.ok.fields.project = [{ key: ['seed'], kind: 'x-new', help: 'something new', unit: null, default: null, least: null, most: null, choices: [], needed: false }]
  return write(JSON.stringify(answer))
}
await import(${JSON.stringify(pathToFileURL(STAND_IN).href)})
`,
    )
    const { app, page, complaints } = await start(p.folder, { ...p.env, MECHMESH_BIN: bin })
    await settled(page)
    await project(page).click()
    await expect(field(page, 'seed').locator('label')).toHaveAttribute('title', 'something new')
    await input(page, 'seed').fill('anything, really')
    await page.keyboard.press('Tab')
    await quiet(page)
    expect(p.edits()).toEqual([[{ set: { on: { kind: 'project', path: '' }, key: ['seed'], typed: 'anything, really' } }]])
    expect(complaints).toEqual([])
    await app.close()
  })

  test('a prepared example can only be looked at, and says so', async () => {
    const { env } = ground('example')
    const { app, page, complaints } = await start(`${APP}fixtures/ground-robot`, env)
    await settled(page)
    await part(page, 'gps').click()
    await expect(page.locator('.card')).toContainText('This is a prepared example. It can only be looked at.')
    expect(await page.locator('.card input, .card select, .card .rename, .card .delete').count()).toBe(0)
    await expect(undo(page)).toHaveCount(0)
    await page.keyboard.press('Delete')
    await page.keyboard.press('F2')
    await page.keyboard.press('Control+z')
    await page.waitForTimeout(200)
    await expect(page.getByRole('alert')).toHaveCount(0)
    await expect(page.locator('.card h2')).toHaveText('gps')
    expect(complaints).toEqual([])
    await app.close()
  })

  test('"New project" makes one, opens it, and a folder with files is refused in words', async () => {
    const { root, folder, env } = ground('new')
    const choose = (app: ElectronApplication, path: string) =>
      app.evaluate(({ dialog }, chosen) => {
        dialog.showOpenDialog = () => Promise.resolve({ canceled: false, filePaths: [chosen] })
      }, path)
    writeFileSync(resolve(root, 'full.txt'), '')
    const { app, page, complaints } = await start(undefined, env)
    await expect(page.getByText('They are for looking only')).toBeVisible()
    await choose(app, root)
    await page.getByRole('button', { name: 'New project…' }).click()
    await expect(page.getByRole('alert')).toContainText('the folder has files in it')
    writeFileSync(resolve(folder, 'stand-in.json'), JSON.stringify({ fixture: 'arm' }))
    await choose(app, folder)
    await page.getByRole('button', { name: 'New project…' }).click()
    await settled(page)
    await expect(page.locator('.bar .file')).toHaveText(folder)
    expect(complaints).toEqual([])
    await app.close()
  })
})

test.describe('with the real program', () => {
  test.skip(REAL === undefined, 'There is no real mechmesh program: name one in MECHMESH_REAL_BIN.')
  const open = async (name: string, options: { bin?: (root: string) => string; text?: string } = {}) => {
    const g = ground(name)
    writeFileSync(g.file, options.text ?? SMALL)
    const opened = await start(g.folder, { ...g.env, MECHMESH_BIN: options.bin?.(g.root) ?? REAL ?? '', MECHMESH_CORE: resolve(REPO, 'library') })
    await settled(opened.page)
    await expect(undo(opened.page)).toBeVisible()
    return { ...g, ...opened }
  }

  test('type, Tab, type, Tab with a slow program: both values are in the file', async () => {
    const { app, page, text, complaints } = await open('slow', { bin: (root) => slowly(root, 1500) })
    await part(page, 'gps').click()
    await input(page, 'rate').click()
    await page.keyboard.type('10Hz')
    await page.keyboard.press('Tab')
    await expect(input(page, 'accuracy')).toBeFocused()
    await page.keyboard.type('2m')
    await expect(input(page, 'rate')).toHaveValue('10Hz') // it is not written yet, but it does not jump back
    expect(text()).toBe(SMALL)
    // The first answer comes while the person is still in the second input. Nothing there is lost.
    await expect.poll(text, { timeout: 20_000 }).toContain('rate: 10Hz')
    await quiet(page)
    await expect(input(page, 'accuracy')).toBeFocused()
    await expect(input(page, 'accuracy')).toHaveValue('2m')
    await page.keyboard.press('Tab')
    await expect.poll(text, { timeout: 20_000 }).toContain('accuracy: 2m')
    expect(text()).toContain('gps: { type: lib/gps-receiver, body: box, settings: { rate: 10Hz, accuracy: 2m } }   # the receiver')
    // And without waiting between the two.
    await input(page, 'accuracy').fill('3m')
    await page.keyboard.press('Tab')
    await page.keyboard.type('20min')
    await page.keyboard.press('Tab')
    await expect.poll(text, { timeout: 20_000 }).toContain('settings: { rate: 10Hz, accuracy: 3m, drift_time: 20min }')
    expect(complaints).toEqual([])
    await app.close()
  })

  for (const left of [true, false])
    test(`type, Tab, type${left ? ', Tab' : ''}, close at once: both values are in the file`, async () => {
      const { app, page, text } = await open(`close-${String(left)}`, { bin: (root) => slowly(root, 1500) })
      await part(page, 'gps').click()
      await input(page, 'rate').click()
      await page.keyboard.type('10Hz')
      await page.keyboard.press('Tab')
      await page.keyboard.type('2m')
      if (left) await page.keyboard.press('Tab')
      expect(text()).toBe(SMALL)
      const isOpen = await shut(app)
      await expect(page.getByText('2 changes are still being saved. The window closes by itself.')).toBeVisible()
      await expect.poll(isOpen, { timeout: 30_000 }).toBe(false)
      expect(text()).toContain('settings: { rate: 10Hz, accuracy: 2m }')
    })

  test('a value that is refused while the window closes keeps it open, and what was lost stays until it is read', async () => {
    const { app, page, text, file, complaints } = await open('close-refused', { bin: (root) => slowly(root, 1500) })
    await part(page, 'gps').click()
    await input(page, 'rate').click()
    await page.keyboard.type('10Hz')
    await page.keyboard.press('Tab')
    await page.keyboard.type('2m')
    await page.keyboard.press('Tab')
    const theirs = SMALL.replace('# the receiver', '# theirs')
    writeFileSync(file, theirs)
    const isOpen = await shut(app)
    const lost = page.locator('.messages .lost')
    await expect(lost).toHaveCount(2, { timeout: 20_000 })
    await expect(lost.nth(0)).toContainText('The file was changed outside. Earlier steps can no longer be undone here, and this change was not made. 1 further action was not done.')
    await expect(lost.nth(1)).toContainText('The window stayed open, because something that you asked for was not done.')
    await expect(page.getByText('The window closes by itself')).toHaveCount(0)
    expect(isOpen()).toBe(true)
    expect(text()).toBe(theirs)
    // What was typed is still there. One more change that is done takes no message away.
    await expect(input(page, 'rate')).toHaveValue('10Hz')
    await expect(input(page, 'accuracy')).toHaveValue('2m')
    await expect(field(page, 'accuracy').locator('.not-saved')).toContainText('1 further action was not done')
    await input(page, 'rate').focus()
    await page.keyboard.press('Enter')
    await expect.poll(text, { timeout: 20_000 }).toContain('rate: 10Hz')
    await quiet(page)
    await expect(lost).toHaveCount(2)
    await page.screenshot({ path: `${pictures}lost.png` })
    await lost.nth(0).getByRole('button').click()
    await expect(lost).toHaveCount(1)
    await expect(lost).toContainText('The window stayed open')
    await lost.getByRole('button').click()
    await expect(lost).toHaveCount(0)
    expect(complaints).toEqual([])
    await app.close()
  })

  test('a program that breaks down: our sentence, and what it wrote stands behind "Details" as text', async () => {
    const wrote = "thread 'main' panicked at <img src=x>"
    const { app, page, text, complaints } = await open('details', {
      bin: (root) => {
        const file = slowly(root, 0)
        writeFileSync(file, readFileSync(file, 'utf8').replace("if (process.argv[2] === 'edit')", `if (process.argv[2] === 'edit') { process.stderr.write(${JSON.stringify(wrote)}); process.exit(101) }\nif (process.argv[2] === 'edit')`))
        return file
      },
    })
    await part(page, 'gps').click()
    await input(page, 'rate').fill('10Hz')
    await page.keyboard.press('Enter')
    const details = page.locator('.messages details')
    await expect(details).toHaveCount(1)
    await expect(page.getByText(wrote)).toBeHidden()
    await details.getByText('Details').click()
    await expect(details.locator('.as-written')).toHaveText(wrote)
    await expect(page.getByRole('alert')).toHaveCount(1)
    await expect(page.getByRole('alert').locator('p').first()).not.toContainText('panicked')
    expect(await page.locator('.app img').count()).toBe(0)
    await expect(input(page, 'rate')).toHaveValue('10Hz')
    await expect(field(page, 'rate').locator('.not-saved')).toBeVisible()
    await page.screenshot({ path: `${pictures}details.png` })
    expect(text()).toBe(SMALL)
    await page.getByRole('alert').getByRole('button', { name: 'Close' }).click()
    await expect(details).toHaveCount(0)
    expect(complaints).toEqual([])
    await app.close()
  })

  test('an input keeps a sign that cannot be seen, and says so below it', async () => {
    const { app, page, text, complaints } = await open('signs', { text: SMALL.replace('gps: { type', 'gps: { label: "front \\u202Espg", type') })
    await expect(part(page, 'gps')).toContainText('front [U+202E]spg')
    await part(page, 'gps').click()
    await expect(input(page, 'label')).toHaveValue('front \u202espg')
    await expect(field(page, 'label').locator('.unseen')).toHaveText('This holds signs that cannot be seen: front [U+202E]spg')
    await input(page, 'label').fill('front')
    await expect(field(page, 'label').locator('.unseen')).toHaveCount(0)
    await page.keyboard.press('Enter')
    await expect.poll(text).toMatch(/label: "?front"?,/)
    expect(complaints).toEqual([])
    await app.close()
  })

  test('every kind of input; a wrong value stands with its finding; back to the usual value', async () => {
    const { app, page, text, complaints } = await open('kinds')
    await part(page, 'gps').click()
    // A quantity. A wrong one is written, and the finding stands at the input.
    await expect(input(page, 'rate')).toHaveValue('')
    await expect(input(page, 'rate')).toHaveAttribute('placeholder', '5Hz')
    await expect(field(page, 'rate')).toContainText('factory value')
    await input(page, 'rate').fill('5V')
    await page.keyboard.press('Enter')
    await expect(field(page, 'rate').locator('.at-field')).toContainText('is a voltage')
    await expect(field(page, 'rate').locator('.origin')).toHaveText('written in the project')
    await page.screenshot({ path: `${pictures}panel-wrong-value.png` })
    await field(page, 'rate').getByRole('button', { name: 'Back to 5Hz' }).click()
    await expect(field(page, 'rate').locator('.at-field')).toHaveCount(0)
    expect(text()).toBe(SMALL)
    // A choice.
    await field(page, 'way').locator('select').selectOption('replay')
    await expect.poll(text).toContain('way: replay')
    // With the arrow keys only the last step counts, and Delete in a list deletes nothing.
    const way = field(page, 'way').locator('select')
    await way.focus()
    await page.keyboard.press('ArrowDown')
    await expect(way).toHaveValue('real')
    await page.keyboard.press('Delete')
    await page.waitForTimeout(400)
    expect(text()).toContain('way: replay')
    await expect(page.getByRole('dialog')).toHaveCount(0)
    await expect(page.locator('.card h2')).toHaveText('gps')
    await page.keyboard.press('Enter')
    await expect.poll(text).toContain('way: real')
    // A switch, a position, a text: behind "more values".
    await page.locator('.card .more-values').first().click()
    await input(page, 'at').fill('1m, 0m, 0.5m')
    await page.keyboard.press('Enter')
    await expect.poll(text).toContain('at: [1m, 0m, 0.5m]')
    await input(page, 'label').fill('<b>front</b>')
    await page.keyboard.press('Enter')
    await expect(page.locator('.card h2')).toHaveText('<b>front</b>')
    await field(page, 'powered').locator('select').selectOption('false')
    await expect.poll(text).toContain('powered: false')
    // A new body: one step, and one undo takes it back.
    const before = text()
    await field(page, 'body').locator('select').selectOption({ label: 'New body…' })
    await page.getByLabel('Name of the new body').fill('mast')
    await page.keyboard.press('Enter')
    await expect(field(page, 'body').locator('select')).toHaveValue('mast')
    await expect.poll(text).toContain('  mast: { motion: fixed }')
    await quiet(page)
    await undo(page).click()
    await expect(field(page, 'body').locator('select')).toHaveValue('box')
    expect(text()).toBe(before)
    // The value of a port, and a value that cannot be set, with its reason.
    await page.locator('.card summary', { hasText: 'power' }).click()
    await expect(page.locator('.card details[open]', { hasText: 'power' })).toContainText('the role of this port is fixed (sink).')
    // The type of a link.
    await page.locator('[data-label="link:cable"]').click()
    await field(page, 'type').locator('select').selectOption('lib/can-bus')
    await expect.poll(text).toContain('cable: { bus: lib/can-bus')
    expect(complaints).toEqual([])
    await app.close()
  })

  test('the place on Earth is one request; the finding about it leads there', async () => {
    const { app, page, text, complaints } = await open('earth')
    await part(page, 'gps').click()
    await page.locator('.mine').getByRole('button', { name: 'Set world.origin' }).first().click()
    await expect(page.locator('.card .kind')).toHaveText('The whole project')
    await input(page, 'world.origin.latitude').fill('52deg')
    await page.keyboard.press('Tab')
    await page.waitForTimeout(400)
    expect(text()).toBe(SMALL) // half of a place is not sent
    await page.keyboard.type('4deg')
    await page.keyboard.press('Enter')
    await expect.poll(text).toContain('origin: { latitude: 52deg, longitude: 4deg }')
    await expect(page.getByRole('alert')).toHaveCount(0)
    await page.locator('.together').first().getByRole('button', { name: 'Take them out' }).click()
    await expect.poll(text).toBe(SMALL)
    // One alone is refused by the program, in its words.
    await input(page, 'world.origin.latitude').fill('52deg')
    await page.keyboard.press('Enter')
    await expect(page.getByRole('alert')).toContainText('could not be read')
    expect(text()).toBe(SMALL)
    // The half stays, and is sent together with the other half.
    await expect(input(page, 'world.origin.latitude')).toHaveValue('52deg')
    await expect(field(page, 'world.origin.latitude').locator('.not-saved')).toBeVisible()
    await input(page, 'world.origin.longitude').fill('4deg')
    await page.keyboard.press('Enter')
    await expect.poll(text).toContain('origin: { latitude: 52deg, longitude: 4deg }')
    await expect(page.locator('.card .not-saved')).toHaveCount(0)
    expect(complaints).toEqual([])
    await app.close()
  })

  test('rename with F2 follows the thing; delete shows what goes; undo gives every byte back', async () => {
    const { app, page, text, complaints } = await open('rename')
    await page.locator('[data-port="gps.uart"]').click()
    await page.keyboard.press('F2')
    await page.keyboard.type('front')
    await page.keyboard.press('Enter')
    await expect(page.locator('.card h2')).toHaveText('front')
    await expect(page.locator('.card details[open] summary')).toContainText('uart') // the same port is still chosen
    expect(text()).toContain('ports: [front.uart, bridge.serial]')
    await expect(page.getByRole('status').filter({ hasText: 'luck and order' })).toBeVisible()
    await page.locator('.card .rename').click()
    await page.keyboard.type('not used')
    await page.keyboard.press('Escape')
    await expect(page.locator('.card h2')).toHaveText('front')
    await page.locator('.card .rename').click()
    await page.keyboard.type('bridge')
    await page.keyboard.press('Enter')
    await expect(page.getByRole('alert')).toContainText('bridge')
    await expect(page.getByLabel('New name')).toHaveValue('bridge')
    await expect(page.locator('.card .not-saved')).toContainText('bridge')
    await page.keyboard.press('F2')
    await page.keyboard.press('Escape')
    await expect(page.locator('.card h2')).toHaveText('front')
    await undo(page).click()
    await expect.poll(text).toBe(SMALL)

    await page.locator('[data-label="link:cable"]').click()
    await page.keyboard.press('Delete')
    await expect(page.getByRole('dialog')).toContainText('project.yaml, line 15')
    await page.getByRole('button', { name: 'Remove them all' }).click()
    await expect.poll(text).not.toContain('cable:')
    await expect(page.locator('.card')).toHaveCount(0)
    await undo(page).click()
    await expect.poll(text).toBe(SMALL)
    expect(complaints).toEqual([])
    await app.close()
  })

  test('a refused rename is not followed later', async () => {
    const { app, page, text, complaints } = await open('follow')
    await part(page, 'gps').click()
    await page.keyboard.press('F2')
    await page.keyboard.type('bridge')
    await page.keyboard.press('Enter')
    await expect(page.getByRole('alert')).toContainText('bridge')
    await page.keyboard.press('Delete')
    await page.getByRole('button', { name: 'Remove them all' }).click()
    await expect.poll(text).not.toContain('gps:')
    await quiet(page)
    await expect(page.locator('[data-part="gps"]')).toHaveCount(0)
    await expect(page.locator('.card')).toHaveCount(0)
    expect(complaints).toEqual([])
    await app.close()
  })

  test('one copy, or all copies of a counted part', async () => {
    const counted = SMALL.replace('  bridge:', '  joint: { type: lib/can-motor-drive, count: 3 }\n  bridge:')
    const { app, page, text, complaints } = await open('copies', { text: counted })
    await part(page, 'joint2').click()
    await input(page, 'max_torque').fill('5Nm')
    await page.keyboard.press('Enter')
    await expect.poll(text).toContain('joint2: { settings: { max_torque: 5Nm } }')
    await page.getByRole('button', { name: 'All copies of joint' }).click()
    await expect(input(page, 'count')).toHaveValue('3')
    await input(page, 'max_torque').fill('7Nm')
    await page.keyboard.press('Enter')
    await expect.poll(text).toContain('count: 3, copies: { joint2: { settings: { max_torque: 5Nm } } }, settings: { max_torque: 7Nm }')
    await page.getByRole('button', { name: 'Only joint2' }).click()
    await expect(input(page, 'max_torque')).toHaveValue('5Nm')
    await page.getByRole('button', { name: 'All copies of joint' }).click()
    await page.keyboard.press('F2')
    await page.keyboard.type('axis')
    await page.keyboard.press('Enter')
    await expect.poll(text).toContain('axis: { type: lib/can-motor-drive')
    await expect(page.locator('[data-part="axis2"]')).toBeVisible()
    await expect(page.locator('.card')).toContainText('number 2 of axis')
    expect(complaints).toEqual([])
    await app.close()
  })

  test('coming back to the window reads a file that was changed outside, and says so', async () => {
    const { app, page, file, complaints } = await open('focus')
    await part(page, 'gps').click()
    await expect(input(page, 'rate')).toHaveValue('')
    writeFileSync(file, SMALL.replace('body: box }', 'body: box, settings: { rate: 2Hz } }'))
    await expect(input(page, 'rate')).toHaveValue('') // the app does not watch the file
    await page.evaluate(() => window.dispatchEvent(new Event('focus'))) // a test cannot take the focus of the system
    await expect(input(page, 'rate')).toHaveValue('2Hz')
    await expect(page.locator('.messages .lost')).toHaveCount(1)
    expect(complaints).toEqual([])
    await app.close()
  })

  test('a file that was changed outside between two edits is not written over', async () => {
    const { app, page, text, file, complaints } = await open('outside')
    await part(page, 'gps').click()
    await input(page, 'rate').fill('10Hz')
    await page.keyboard.press('Enter')
    await expect.poll(text).toContain('rate: 10Hz')
    await expect(undo(page)).toBeEnabled()
    const theirs = text().replace('rate: 10Hz', 'rate: 2Hz')
    writeFileSync(file, theirs)
    await input(page, 'accuracy').fill('2m')
    await page.keyboard.press('Enter')
    await expect(page.getByRole('alert')).toContainText('The file was changed outside')
    expect(text()).toBe(theirs)
    await expect(input(page, 'rate')).toHaveValue('2Hz')
    await expect(undo(page)).toBeDisabled()
    await expect(input(page, 'accuracy')).toHaveValue('2m')
    await expect(field(page, 'accuracy').locator('.not-saved')).toContainText('changed outside')
    await input(page, 'accuracy').focus()
    await page.keyboard.press('Enter')
    await expect.poll(text).toContain('rate: 2Hz, accuracy: 2m')
    expect(complaints).toEqual([])
    await app.close()
  })
})
