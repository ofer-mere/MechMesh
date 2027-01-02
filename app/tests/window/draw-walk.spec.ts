// The walk that decides what "drawing a project" must be able to do: from "New project" to a small robot with a wrong
// speed that the checker finds, repaired without the text file, and all the way back to the empty project.
// Once with the mouse and the real program, once with the keyboard alone and a stand-in.
import { existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect, test, type Locator, type Page } from '@playwright/test'
import { APP, hold, middle, pictures, REAL, start } from './open'

const WALK = resolve(APP, '../crates/mechmesh/tests/data/walk')
/** The project as it must be after a step. These files are written by hand, for the tests of the program. */
const byHand = (name: string) => readFileSync(resolve(WALK, name), 'utf8')
const STAND_IN = `${APP}tests/stand-in/walk.mjs`

/** The folder has a neutral name of its own, because the window shows it and pictures are taken. */
async function begin(name: string, bin: string, core = '') {
  const root = resolve(APP, '../.cache/tmp/walk', name)
  rmSync(root, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 })
  const folder = resolve(root, 'my-robot')
  mkdirSync(folder, { recursive: true })
  const opened = await start(undefined, { MECHMESH_BIN: bin, MECHMESH_CORE: core, MECHMESH_USER_DATA: resolve(root, 'app-data') })
  await opened.app.evaluate(({ dialog }, chosen) => {
    dialog.showOpenDialog = () => Promise.resolve({ canceled: false, filePaths: [chosen] })
  }, folder)
  const file = resolve(folder, 'project.yaml')
  return { ...opened, folder, text: () => (existsSync(file) ? readFileSync(file, 'utf8') : '') }
}

const field = (page: Page, name: string) => page.locator(`[data-field="${name}"]`)
const part = (path: string) => `[data-part="${path}"]`
const port = (path: string) => `[data-port="${path}"]`
const quiet = (page: Page) => expect(page.getByText('Saving…')).toHaveCount(0)
const rules = (page: Page) => page.locator('.card .mine small')

/** The findings of the project, by the word of their rule: read from the cards, because the list shows only sentences. */
async function rulesNow(page: Page): Promise<string[]> {
  const all: string[] = []
  const list = page.locator('[data-finding]')
  for (let i = 0; i < (await list.count()); i++) {
    await list.nth(i).click()
    all.push(((await page.locator('.card .mine .current small').first().innerText()).split(',')[0] ?? '').trim())
  }
  return all.sort()
}

/** For a picture: the folder of this PC does not belong into it. */
async function picture(page: Page, name: string) {
  await page.evaluate(() => {
    for (const e of document.querySelectorAll('.bar .file')) e.textContent = '~/my-robot'
    for (const e of document.querySelectorAll('.card dd')) if (/project\.yaml$/.test(e.textContent)) e.textContent = '~/my-robot/project.yaml'
  })
  await page.screenshot({ path: `${pictures}${name}.png` })
}

test('the walk with the mouse and the real program', async () => {
  test.skip(REAL === undefined, 'There is no real mechmesh program: name one in MECHMESH_REAL_BIN.')
  test.setTimeout(240_000)
  const { app, page, folder, text, complaints } = await begin('mouse', REAL ?? '', resolve(APP, '../library'))
  const closeCard = async () => {
    const close = page.locator('.card').getByRole('button', { name: 'Close', exact: true })
    if ((await close.count()) > 0) await close.click()
  }
  const wholeMap = async () => {
    await closeCard()
    await page.getByRole('button', { name: 'Show everything' }).click()
    await page.waitForTimeout(400)
  }

  await page.getByRole('button', { name: 'New project…' }).click()
  await expect(page.locator('h1')).toHaveText('my-robot')
  const empty = byHand('01-new.yaml')
  expect(Buffer.byteLength(empty)).toBe(192)
  expect(text()).toBe(empty)

  // Three parts, dragged from the list to the map, with short names.
  const map = await page.locator('.react-flow').boundingBox()
  if (!map) throw new Error('no map')
  let n = 0
  for (const [type, given, name] of [['lib/linux-computer', 'linux_computer', 'computer'], ['lib/gps-receiver', 'gps_receiver', 'gps'], ['lib/battery', 'battery', 'battery']] as const) {
    const row = page.locator(`[data-type="${type}"]`)
    await row.scrollIntoViewIfNeeded()
    const from = await middle(page, `[data-type="${type}"]`)
    await page.mouse.move(from.x, from.y)
    await page.mouse.down()
    await page.mouse.move(from.x + 20, from.y + 10, { steps: 3 })
    await page.mouse.move(map.x + 130 + 230 * n++, map.y + 130, { steps: 8 })
    await page.mouse.up()
    await expect(page.locator(part(given))).toBeVisible()
    if (name === given) continue
    await page.locator(`${part(given)} .head`).click()
    await page.locator('.card .rename').click()
    await page.keyboard.type(name)
    await page.keyboard.press('Enter')
    await expect(page.locator(part(name))).toBeVisible()
    await closeCard()
  }
  await expect.poll(text).toBe(byHand('02-parts.yaml'))
  await expect(page.locator('.findings, [data-finding]').first()).toBeVisible()

  // On one body: a new one for the first part, then the same one for the others.
  await wholeMap()
  await page.locator(`${part('computer')} .head`).click()
  await field(page, 'body').locator('select').selectOption({ label: 'New body…' })
  await page.getByLabel('Name of the new body').fill('robot')
  await page.keyboard.press('Enter')
  await quiet(page)
  for (const name of ['gps', 'battery']) {
    await wholeMap()
    await page.locator(`${part(name)} .head`).click()
    await field(page, 'body').locator('select').selectOption('robot')
    await quiet(page)
  }
  await expect.poll(text).toBe(byHand('03-on-a-body.yaml'))

  // Where on Earth: the finding leads to the place where it is said.
  await wholeMap()
  await page.locator(`${part('gps')} .head`).click()
  await expect(rules(page).filter({ hasText: 'needs-origin' }).first()).toBeVisible()
  await page.getByRole('button', { name: 'Set world.origin' }).first().click()
  await field(page, 'world.origin.latitude').locator('input').fill('52deg')
  await field(page, 'world.origin.longitude').locator('input').fill('5deg')
  await page.keyboard.press('Enter')
  await expect.poll(text).toBe(byHand('04-on-earth.yaml'))

  // Two lines, from port to port.
  await wholeMap()
  const line = async (from: string, to: string) => {
    await wholeMap()
    const more = page.locator(`${part(from.slice(0, from.indexOf('.')))} .more`, { hasText: 'Show' })
    if ((await page.locator(port(from)).count()) === 0) await more.click()
    await hold(page, await middle(page, port(from)), await middle(page, part(to.slice(0, to.indexOf('.')))))
    // Ports that are folded away show in a list while the line is held over the box.
    const target = page.locator(`.unfolded ${port(to)}, ${part(to.slice(0, to.indexOf('.')))} ${port(to)}`).first()
    await expect(target).toBeVisible()
    const box = await target.boundingBox()
    if (!box) throw new Error(to)
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2, { steps: 3 })
    await expect(page.locator('.pull-words .sign')).toHaveAttribute('data-verdict', /fits|mistake/)
    await page.mouse.up()
    await quiet(page)
  }
  await line('gps.uart', 'computer.uart0')
  await expect.poll(text).toContain('ports: [gps.uart, computer.uart0]')
  await line('battery.regulated', 'computer.power')
  await expect.poll(text).toContain('ports: [battery.regulated, computer.power]')
  const cable = /^ {2}(\w+): \{ cable:/m.exec(text())?.[1] ?? ''
  const power = /^ {2}(\w+): \{ bus:/m.exec(text())?.[1] ?? ''
  for (const [now, wanted] of [[cable, 'gps_computer'], [power, 'power']] as const) {
    if (now === wanted) continue
    await wholeMap()
    await page.locator(`[data-label="link:${now}"], [data-link="${now}"]`).first().click()
    await page.locator('.card .rename').click()
    await page.keyboard.type(wanted)
    await page.keyboard.press('Enter')
    await quiet(page)
  }
  await expect.poll(text).toBe(byHand('05-connected.yaml'))

  // The planted mistake. The checker finds it, and the way from the finding to the repair needs no text file.
  await wholeMap()
  await page.locator(port('gps.uart')).click()
  const baud = page.locator('.card details[open]').locator('[data-field="baud"] input')
  await baud.fill('9600')
  await page.keyboard.press('Enter')
  await expect.poll(text).toBe(byHand('06-wrong-speed.yaml'))
  const wrong = page.locator('[data-finding]', { hasText: 'baud must be the same everywhere: gps.uart has 9600' })
  await expect(wrong).toBeVisible()
  await wholeMap()
  await wrong.click()
  await picture(page, 'walk-wrong-speed')
  await page.locator('.card .ends').getByRole('button', { name: 'gps.uart', exact: true }).click()
  await baud.fill('115200')
  await page.keyboard.press('Enter')
  await expect.poll(text).toBe(byHand('07-repaired.yaml'))
  await expect(wrong).toHaveCount(0)
  await quiet(page)
  await picture(page, 'walk-repaired')
  // Exactly the six that cannot be solved in the app yet. Two are silent: the computer without a program, and the battery.
  expect(await rulesNow(page)).toEqual(['cannot-run-yet', 'generic-links', 'generic-parts', 'silent', 'silent', 'sky'])

  // The cable goes into another port. It keeps all that is said about it.
  await wholeMap()
  await page.locator('[data-label="link:gps_computer"]').click()
  const grip = await middle(page, '[data-line="link:gps_computer"] .grip[data-end^="computer"]')
  await closeCard()
  await hold(page, grip, await middle(page, part('computer')))
  const other = page.locator(`.unfolded ${port('computer.uart1')}, ${part('computer')} ${port('computer.uart1')}`).first()
  const box = await other.boundingBox()
  if (!box) throw new Error('no port')
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2, { steps: 3 })
  await page.mouse.up()
  await expect.poll(text).toBe(byHand('08-replugged.yaml'))

  // Another name, and away with it.
  await wholeMap()
  await page.locator(`${part('gps')} .head`).click()
  await page.locator('.card .rename').click()
  await page.keyboard.type('gps_front')
  await page.keyboard.press('Enter')
  await expect.poll(text).toBe(byHand('09-renamed.yaml'))
  await page.locator('.card .delete').click()
  await expect(page.getByRole('dialog')).toContainText('gps_computer')
  await page.getByRole('button', { name: 'Remove them all' }).click()
  await expect.poll(text).toBe(byHand('10-removed.yaml'))

  // All the way back, step by step, and once more to the end and back.
  const undo = page.getByRole('button', { name: 'Undo', exact: true })
  const redo = page.getByRole('button', { name: 'Redo', exact: true })
  const all = async (button: Locator) => {
    let steps = 0
    for (; await button.isEnabled(); steps++) {
      await button.click()
      await quiet(page)
    }
    return steps
  }
  const steps = await all(undo)
  expect(text()).toBe(empty)
  expect(existsSync(resolve(folder, 'project.layout.yaml'))).toBe(false)
  expect(await all(redo)).toBe(steps)
  expect(text()).toBe(byHand('10-removed.yaml'))
  await all(undo)
  expect(text()).toBe(empty)
  console.log(`the walk: ${steps} steps`)
  expect(complaints).toEqual([])
  await app.close()
})

/** Nothing here touches the mouse, and nothing puts the focus anywhere: Tab must lead there. */
async function tabTo(page: Page, target: Locator, back = false) {
  await expect(target).toBeAttached()
  for (let i = 0; i < 250; i++) {
    if (await target.evaluate((e) => e === document.activeElement)) return
    await page.keyboard.press(back ? 'Shift+Tab' : 'Tab')
  }
  throw new Error('Tab does not lead there')
}
const press = async (page: Page, ...keys: string[]) => {
  for (const key of keys) await page.keyboard.press(key)
}

test('the walk with the keyboard alone and a stand-in', async () => {
  test.setTimeout(240_000)
  const { app, page, text, complaints } = await begin('keyboard', STAND_IN)
  const box = (path: string) => page.locator(`.react-flow__node[data-id="part:${path}"]`)
  const card = page.locator('.card h2')
  const choose = async (path: string) => {
    await tabTo(page, box(path))
    await press(page, 'Enter')
    await expect(card).toHaveText(path)
  }
  const rename = async (name: string) => {
    await press(page, 'F2')
    await page.keyboard.type(name)
    await press(page, 'Enter')
    await expect(card).toHaveText(name)
  }

  await tabTo(page, page.getByRole('button', { name: 'New project…' }))
  await press(page, 'Enter')
  await expect(page.locator('h1')).toHaveText('my-robot')
  await expect(page.locator('.type').first()).toBeVisible()
  const empty = text()

  // A part, on a new body. The next parts sit on the body of the chosen one.
  const add = async (words: string, given: string) => {
    const search = page.getByLabel('Search the parts')
    await tabTo(page, search, true)
    await press(page, 'Control+a')
    await page.keyboard.type(words)
    await press(page, 'Enter')
    await expect(box(given)).toBeAttached()
  }
  await add('linux-computer', 'linux_computer')
  await choose('linux_computer')
  await rename('computer')
  const body = field(page, 'body').locator('select')
  await tabTo(page, body)
  await press(page, 'End')
  await page.getByLabel('Name of the new body').waitFor()
  await page.keyboard.type('robot')
  await press(page, 'Enter')
  await expect(body).toHaveValue('robot')
  await add('gps-receiver', 'gps_receiver')
  await add('lib/battery', 'battery')
  await choose('gps_receiver')
  await expect(body).toHaveValue('robot')
  await rename('gps')

  // Where on Earth.
  await tabTo(page, page.getByRole('button', { name: 'Set world.origin' }).first())
  await press(page, 'Enter')
  await tabTo(page, field(page, 'world.origin.latitude').locator('input'))
  await page.keyboard.type('52deg')
  await press(page, 'Tab')
  await page.keyboard.type('5deg')
  await press(page, 'Enter')
  await expect(page.locator('[data-finding]', { hasText: 'where on Earth' })).toHaveCount(0)

  // Two links, with the list "Connect to…".
  const connect = async (from: string, to: string) => {
    await tabTo(page, box(from.slice(0, from.indexOf('.'))))
    await press(page, 'c')
    const list = page.locator('dialog.connect')
    await expect(list).toBeVisible()
    const choice = list.getByLabel('Port')
    await tabTo(page, choice, true)
    await press(page, 'Home')
    for (let i = 0; i < 40 && (await choice.inputValue()) !== from; i++) await press(page, 'ArrowDown')
    await expect(choice).toHaveValue(from)
    await tabTo(page, list.getByLabel('Search'))
    await page.keyboard.type(to)
    await expect(list.locator('li')).toHaveCount(1)
    await press(page, 'Enter')
    await expect(list).toHaveCount(0)
    await quiet(page)
  }
  await connect('gps.uart', 'computer.uart0')
  await connect('battery.regulated', 'computer.power')
  expect(Object.values((JSON.parse(text()) as { links: Record<string, { ports: string[] }> }).links).map((l) => l.ports)).toEqual([
    ['gps.uart', 'computer.uart0'],
    ['battery.regulated', 'computer.power'],
  ])

  // The wrong speed is there already: the two parts have different usual ones. From the finding to the repair.
  const wrong = page.locator('[data-finding]', { hasText: 'baud must be the same everywhere' })
  await expect(wrong).toBeVisible()
  const findings = page.getByRole('listbox', { name: /^Findings/ })
  await tabTo(page, findings, true)
  const marked = async () => (await findings.getAttribute('aria-activedescendant')) === (await wrong.getAttribute('id'))
  for (const key of ['ArrowUp', 'ArrowDown']) for (let i = 0; i < 10 && !(await marked()); i++) await press(page, key)
  await press(page, 'Enter')
  await expect(card).toHaveText('link1')
  await tabTo(page, page.locator('.card .ends').getByRole('button', { name: 'gps.uart', exact: true }))
  await press(page, 'Enter')
  await tabTo(page, page.locator('.card details[open] [data-field="baud"] input'))
  await press(page, 'Control+a')
  await page.keyboard.type('115200')
  await press(page, 'Enter')
  await expect(wrong).toHaveCount(0)

  // The cable goes into another port and keeps what is said about it: its name, and the speed of the end that stays.
  const project = () => JSON.parse(text()) as { links: Record<string, { ports: string[] }>; set: unknown }
  const before = project()
  await tabTo(page, page.locator('.card details[open]').getByRole('button', { name: 'link1' }), true)
  await press(page, 'Enter')
  await expect(card).toHaveText('link1')
  const elsewhere = page.getByRole('button', { name: 'Plug the end at computer.uart0 into another port' })
  await tabTo(page, elsewhere)
  await press(page, 'Enter')
  const list = page.locator('dialog.connect')
  await expect(list).toContainText('the end of link1 at computer.uart0. The other end stays at gps.uart')
  await expect(list.getByLabel('Search')).toBeFocused()
  await expect(list.locator('[data-end-of="computer.uart0"], [data-end-of="gps.uart"]')).toHaveCount(0)
  await press(page, 'Escape') // the cable stays where it is, and the focus goes back
  await expect(list).toHaveCount(0)
  await expect(elsewhere).toBeFocused()
  expect(project()).toEqual(before)
  await press(page, 'Enter')
  await page.keyboard.type('computer.uart1')
  await expect(list.locator('li')).toHaveCount(1)
  await press(page, 'Enter')
  await expect(list).toHaveCount(0)
  await expect(page.locator('.card .ends')).toContainText('computer.uart1')
  await expect(page.getByRole('button', { name: 'Plug the end at computer.uart1 into another port' })).toBeFocused()
  await quiet(page)
  expect(project().links).toEqual({ ...before.links, link1: { ...before.links['link1'], ports: ['gps.uart', 'computer.uart1'] } })
  expect(project().set).toEqual(before.set)

  // In "Connect to…" the arrow keys reach every port of a part, one after another.
  await tabTo(page, box('computer'))
  await press(page, 'c')
  const choice = list.getByLabel('Port')
  await tabTo(page, choice, true)
  await press(page, 'Home')
  const every = await choice.locator('option').evaluateAll((all) => all.map((o) => (o as HTMLOptionElement).value))
  expect(every.length).toBeGreaterThan(3)
  for (const one of every) {
    await expect(choice).toHaveValue(one)
    await press(page, 'ArrowDown')
  }
  await press(page, 'Escape')
  await expect(list).toHaveCount(0)

  await choose('gps')
  await rename('gps_front')
  await press(page, 'Delete')
  await expect(page.getByRole('dialog')).toContainText('is used in 1 place')
  await tabTo(page, page.getByRole('button', { name: 'Remove them all' }))
  await press(page, 'Enter')
  await expect(box('gps_front')).toHaveCount(0)
  expect(text()).not.toContain('gps')

  const undo = page.getByRole('button', { name: 'Undo', exact: true })
  for (let i = 0; i < 60 && (await undo.isEnabled()); i++) {
    await press(page, 'Control+z')
    await quiet(page)
  }
  expect(text()).toBe(empty)
  expect(complaints).toEqual([])
  await app.close()
})
