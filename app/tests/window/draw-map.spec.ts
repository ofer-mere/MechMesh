// Drawing on the map: verdicts, connecting, plugging elsewhere, moving, the parts list, "Connect to…".
import { cpSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect, test, type Page } from '@playwright/test'
import type { SystemView } from '../../src/shared/system-view.gen'
import { fixtures, read } from '../fixtures'
import { APP, drawingGround, hold, middle, pictures, REAL, settled, spots, start } from './open'

mkdirSync(pictures, { recursive: true })
const robot = fixtures.find((f) => f.name === 'ground-robot')
if (!robot) throw new Error('no fixture')
const { ok: library } = read(APP, 'prepared/library.json') as { ok: Record<string, unknown> & { parts: Record<string, unknown>[] } }
const bare: SystemView = { ...robot.view, layout: { parts: [], links: [] } }
const plain = { view: bare, findings: robot.findings, library }

const WIRE = 'lib/x-wire'
const link_types = [{ type: WIRE, name: 'Test wire', shape: 'cable' }]
const port = (path: string, verdict: string, text: string | null = null) => ({ on: { kind: 'port', path }, verdict, types: verdict === 'no' ? [] : [WIRE], text })
const link = (path: string, verdict: string, text: string | null = null) => ({ ...port(path, verdict, text), on: { kind: 'link', path } })
/** Made-up verdicts, one of each kind for ports, a bus, and ports that are folded away. The app must only repeat them. */
const ends = [
  port('camera.usb', 'fits'),
  port('safety_board.uart1', 'mistake', 'baud must be the same everywhere: 9600 here, 57600 there'),
  port('laptop.uart0', 'no', 'laptop.uart0 is already on another cable'),
  port('computer.uart0', 'fits'),
  port('computer.uart1', 'mistake', 'the levels differ'),
  port('computer.gpio1', 'no', 'No link joins both'),
  link('drive_can', 'fits'),
  link('sensor_i2c', 'no', 'This bus joins other ports'),
]
const FROM = 'gps.uart'
const at = (path: string) => `[data-port="${path}"]`
const tip = (page: Page) => page.locator('.pull-words')
const sign = (page: Page, inside: string) => page.locator(`${inside} .sign`).first()
const head = (path: string) => `[data-part="${path}"] .head strong`
const shift = (p: { x: number; y: number }, x: number, y: number) => ({ x: p.x + x, y: p.y + y })

async function open(name: string, answers: Record<string, unknown> | null = plain, fill?: (folder: string) => void) {
  const ground = drawingGround(name, answers)
  fill?.(ground.folder)
  const opened = await start(ground.folder, ground.env)
  await settled(opened.page)
  await expect(opened.page.locator('.library')).toBeVisible()
  return { ...ground, ...opened }
}

test('each verdict has its own sign and its sentence, and a drop does what the verdict allows', async () => {
  const { page, app, edits, complaints } = await open('verdicts', { ...plain, fits: { [FROM]: { link_types, ends } } })
  const from = await middle(page, at(FROM))
  const shows = async (over: string, verdict: string, words: string, picture: string) => {
    await hold(page, from, await middle(page, over))
    await expect(sign(page, over)).toHaveAttribute('data-verdict', verdict)
    await expect(tip(page).locator('.sign')).toHaveAttribute('data-verdict', verdict)
    await expect(tip(page)).toContainText(words)
    await page.screenshot({ path: `${pictures}draw-${picture}.png` })
    await page.mouse.up()
    await expect(page.locator('.pulling')).toHaveCount(0)
    await expect(page.locator('.react-flow .part .sign')).toHaveCount(0)
  }
  await shows(at('camera.usb'), 'fits', 'Can be joined', 'fits')
  await expect.poll(edits).toEqual([[{ connect: { ports: [{ kind: 'port', path: FROM }, { kind: 'port', path: 'camera.usb' }], type: WIRE } }]])
  await shows(at('safety_board.uart1'), 'mistake', 'baud must be the same everywhere: 9600 here, 57600 there', 'mistake')
  await expect.poll(async () => (await Promise.resolve(edits())).length).toBe(2)
  await shows(at('laptop.uart0'), 'no', 'laptop.uart0 is already on another cable', 'no')
  await expect(page.locator('.said')).toContainText('Not joined. laptop.uart0 is already on another cable')
  await shows('[data-link="drive_can"]', 'fits', 'Can be joined', 'fits-a-bus')
  await expect.poll(() => edits().at(-1)).toEqual([{ connect: { port: { kind: 'port', path: FROM }, link: { kind: 'link', path: 'drive_can' } } }])
  expect(edits()).toHaveLength(3) // the drop on "no" asked for nothing

  // The three signs are different shapes, so nobody needs their colour.
  await hold(page, from, await middle(page, '.react-flow__background'))
  const shape = async (over: string) => sign(page, over).evaluate((e) => e.innerHTML)
  await expect(sign(page, at('camera.usb'))).toBeVisible()
  expect(new Set([await shape(at('camera.usb')), await shape(at('safety_board.uart1')), await shape(at('laptop.uart0'))]).size).toBe(3)
  // The ports that are folded away open over the map, and no box moves.
  const before = await spots(page)
  const more = '[data-part="computer"] .more'
  await expect(page.locator(more)).toContainText('2 of 3 unused ports can be joined')
  const m = await middle(page, more)
  await page.mouse.move(m.x, m.y, { steps: 4 })
  await expect(page.locator('.unfolded li.verdict')).toHaveText(['uart0', 'uart1'])
  const u = await middle(page, `.unfolded ${at('computer.uart0')}`)
  await page.mouse.move(u.x, u.y, { steps: 3 })
  await expect(tip(page)).toContainText('Can be joined')
  await page.screenshot({ path: `${pictures}draw-folded-ports.png` })
  expect(await spots(page)).toEqual(before)
  await page.mouse.up()
  await expect.poll(() => edits().at(-1)).toMatchObject([{ connect: { ports: [{ path: FROM }, { path: 'computer.uart0' }] } }])
  // A click is no drag: it still opens the card. Escape ends a line.
  await page.mouse.click(from.x, from.y)
  await expect(page.locator('.card')).toBeVisible()
  await hold(page, from, await middle(page, at('camera.usb')))
  await page.keyboard.press('Escape')
  await expect(page.locator('.pulling')).toHaveCount(0)
  await page.mouse.up()
  expect(edits()).toHaveLength(4)
  // A line that ends where it began is no click either.
  await page.keyboard.press('Escape')
  await expect(page.locator('.card')).toHaveCount(0)
  await hold(page, from, shift(from, 9, 2))
  await page.keyboard.press('Escape')
  await page.mouse.up()
  await page.waitForTimeout(200)
  await expect(page.locator('.card')).toHaveCount(0)
  await page.mouse.click(from.x, from.y) // and the next click is one again
  await expect(page.locator('.card')).toBeVisible()
  expect(complaints).toEqual([])
  await app.close()
})

test('a drop waits for the answer, and an old answer does not colour a new line', async () => {
  const slow = { link_types, ends: [port('camera.usb', 'no', 'an old answer'), port('laptop.uart0', 'fits')], delay: 1500 }
  const { page, app, calls, edits } = await open('waiting', { ...plain, fits: { [FROM]: { link_types, ends, delay: 1200 }, 'lidar.eth': slow } })
  await hold(page, await middle(page, at(FROM)), await middle(page, at('camera.usb')))
  await page.mouse.up()
  await expect(tip(page)).toContainText('Asking the checker…')
  await page.screenshot({ path: `${pictures}draw-waiting.png` })
  expect(edits()).toEqual([])
  await expect.poll(edits, { timeout: 6000 }).toHaveLength(1)
  await expect(page.locator('.pulling')).toHaveCount(0)

  // The first line is let go over nothing while its question is on its way; the second one starts at once.
  const empty = await middle(page, '.react-flow__background')
  await hold(page, await middle(page, at('lidar.eth')), empty)
  await page.mouse.up()
  await expect(page.locator('.pulling')).toHaveCount(0)
  await hold(page, await middle(page, at(FROM)), await middle(page, at('camera.usb')))
  const seen = new Set<string>()
  for (const until = Date.now() + 4000; Date.now() < until; ) {
    for (const v of await page.locator(`${at('camera.usb')} .sign`).evaluateAll((all) => all.map((e) => e.getAttribute('data-verdict') ?? ''))) seen.add(v)
    await page.waitForTimeout(40)
  }
  expect([...seen]).toEqual(['fits'])
  expect(calls().filter((c) => c.fits).map((c) => c.fits)).toEqual([FROM, 'lidar.eth', FROM])
  await page.mouse.up()
  await app.close()
})

test('the end of a cable is plugged elsewhere', async () => {
  const cable = bare.links.find((l) => l.path === 'gps_cable')
  const [leaves, stays] = (cable?.ends ?? []).map((e) => `${e.part}.${e.port}`)
  if (!cable || !leaves || !stays) throw new Error('no cable')
  const own = { link_types: [{ type: cable.type, name: 'This cable', shape: 'cable' }, ...link_types], ends: [{ ...port('laptop.uart0', 'fits'), types: [cable.type] }, port('camera.usb', 'fits'), link('drive_can', 'fits')] }
  const { page, app, calls, edits } = await open('replug', { ...plain, fits: { [stays]: own } })
  for (let i = 0; i < 2; i++) await page.getByRole('button', { name: 'Zoom in' }).click()
  await page.locator(`[data-label="link:${cable.path}"]`).click()
  const grip = await middle(page, `[data-line="link:${cable.path}"] .grip[data-end="${leaves}"]`)
  await page.keyboard.press('Escape')
  await hold(page, grip, await middle(page, at('camera.usb')))
  // Something could join these two, but not this cable.
  await expect(tip(page)).toContainText('Another type of link could join these two, but not this one (This cable)')
  const to = await middle(page, at('laptop.uart0')).catch(() => null)
  if (!to) throw new Error('the port is not in sight')
  await page.mouse.move(to.x, to.y, { steps: 5 })
  await expect(tip(page)).toContainText('Can be joined')
  await page.screenshot({ path: `${pictures}draw-plug-elsewhere.png` })
  await page.mouse.up()
  await expect.poll(edits).toEqual([[{ replug: { link: { kind: 'link', path: cable.path }, from: { kind: 'port', path: leaves }, to: { kind: 'port', path: 'laptop.uart0' } } }]])
  expect(calls().filter((c) => c.fits)).toEqual([{ fits: stays, without: cable.path }])
  await app.close()
})

async function drag(page: Page, part: string, x: number, y: number) {
  const from = await middle(page, head(part))
  await hold(page, from, shift(from, x, y))
  await page.mouse.up()
}

test('a moved box stays at once, moves no other, and a second move is not lost while the program is slow', async () => {
  const { page, app, edits, folder, complaints } = await open('moving', { ...plain, edit: { delay: 1500 } })
  const before = await spots(page)
  await drag(page, 'lidar', 60, 90)
  const one = await spots(page)
  expect(Object.keys(before).filter((id) => before[id] !== one[id])).toEqual(['part:lidar'])
  // The program still works; the window does not wait for it.
  await drag(page, 'camera', 90, 60)
  const two = await spots(page)
  expect(Object.keys(before).filter((id) => before[id] !== two[id]).sort()).toEqual(['part:camera', 'part:lidar'])
  await page.locator(head('gps')).click()
  await expect(page.locator('.card h2')).toHaveText('gps')
  expect(edits().length).toBeLessThan(2)

  await expect.poll(() => edits().length, { timeout: 8000 }).toBe(2)
  const layout = resolve(folder, 'project.layout.yaml')
  await expect.poll(() => readFileSync(layout, 'utf8').length, { timeout: 8000 }).toBeGreaterThan(0)
  await page.waitForTimeout(2500) // both are done
  expect(await spots(page)).toEqual(two)
  const [first, second] = edits() as { place: { places: { on: { path: string } }[] } }[][]
  const boxes = [...bare.parts.filter((p) => p.inside === null), ...bare.links.filter((l) => l.inside === null && (l.shape !== 'cable' || l.ends.length !== 2))]
  expect(first?.[0]?.place.places.map((p) => p.on.path).sort()).toEqual(boxes.map((b) => b.path).sort())
  expect(second?.[0]?.place.places.map((p) => p.on.path)).toEqual(['camera'])

  await page.getByRole('button', { name: 'Arrange again' }).click()
  await expect.poll(() => edits().at(-1), { timeout: 8000 }).toEqual([{ place: { forget: true } }])
  await expect.poll(() => spots(page), { timeout: 8000 }).toEqual(before)
  expect(complaints).toEqual([])
  await app.close()
})

test('a box goes back when its place is refused', async () => {
  const { page, app, edits } = await open('refused', { ...plain, edit: { delay: 700, refuse: 1 } })
  const before = await spots(page)
  await drag(page, 'lidar', 60, 90)
  expect(await spots(page)).not.toEqual(before)
  await expect.poll(() => spots(page), { timeout: 6000 }).toEqual(before)
  expect(edits()).toHaveLength(1)
  await app.close()
})

test('the parts list: search, drag to the map, Enter beside the chosen part', async () => {
  const evil = '<img src=x onerror="document.title=1"><b>part</b>'
  const strange = { ...library.parts[0], type: 'lib/x-strange', name: evil, summary: evil, group: 'x-new-group' }
  const { page, app, edits, complaints } = await open('parts', { ...plain, library: { ...library, parts: [...library.parts, strange] } })
  await page.screenshot({ path: `${pictures}draw-parts-list.png` })
  const search = page.getByLabel('Search the parts')
  await expect(page.locator('.type')).toHaveCount(library.parts.length + 1)
  await search.fill('img')
  await expect(page.locator('.type strong')).toHaveText([evil])
  await expect(page.locator('.types h3')).toHaveText('X new group') // a group that nobody knew before
  await expect(page.locator('.library img')).toHaveCount(0)
  expect(await page.title()).toBe('MechMesh')

  // Dropped on the area of a body, so it sits on that body.
  const area = await page.locator('[data-body="operator"]').boundingBox()
  if (!area) throw new Error('no body')
  const row = await middle(page, '.type')
  await page.mouse.move(row.x, row.y)
  await page.mouse.down()
  await page.mouse.move(row.x + 20, row.y + 10, { steps: 3 })
  const spot = { x: area.x + area.width - 60, y: area.y + 14 }
  await page.mouse.move(spot.x, spot.y, { steps: 8 })
  await page.mouse.up()
  await expect(page.locator('[data-part="x_strange"]')).toBeVisible()
  const [ops] = edits()
  expect(ops?.[0]).toEqual({ 'add-part': { type: 'lib/x-strange', name: 'x_strange', body: 'operator' } })
  expect((ops?.[1] as { place: { places: { on: { path: string } }[] } }).place.places[0]?.on.path).toBe('x_strange')
  const box = await page.locator('[data-part="x_strange"]').boundingBox()
  if (!box) throw new Error('not drawn')
  expect(Math.abs(box.x + box.width / 2 - spot.x)).toBeLessThan(12)

  // Enter: beside the chosen part, on the same body, on no other box. The name is free.
  await page.locator(head('gps')).click()
  await search.press('Enter')
  await expect(page.locator('[data-part="x_strange2"]')).toBeAttached()
  expect(edits()[1]?.[0]).toEqual({ 'add-part': { type: 'lib/x-strange', name: 'x_strange2', body: bare.parts.find((p) => p.path === 'gps')?.body } })
  // Twice in a row, faster than the program: two parts at two places.
  await search.press('Enter')
  await search.press('Enter')
  await expect(page.locator('[data-part="x_strange4"]')).toBeAttached()
  const all = await spots(page)
  const strangers = Object.keys(all).filter((id) => id.startsWith('part:x_strange'))
  expect(strangers).toHaveLength(4)
  expect(new Set(strangers.map((id) => all[id])).size).toBe(4)
  await page.getByRole('button', { name: 'Parts', exact: true }).click()
  await expect(search).toHaveCount(0)
  expect(complaints).toEqual([])
  await app.close()
})

test('“Connect to…” with the keyboard only', async () => {
  const evil = '<img src=x onerror="document.title=1">'
  const labels = { ...bare, parts: bare.parts.map((p) => (p.path === 'gps' ? { ...p, label: evil } : p)), links: bare.links.map((l) => (l.path === 'gps_cable' || l.path === 'drive_can' ? { ...l, label: evil } : l)) }
  const { page, app, edits, complaints } = await open('keyboard', { ...plain, view: labels, fits: { [FROM]: { link_types, ends: [...ends, port('bumper.contact', 'no', evil)] } } })
  await expect(page.locator(head('gps'))).toHaveText(evil) // a label is text, whatever is in it
  await expect(page.locator('[data-link="drive_can"]')).toContainText(evil)
  await expect(page.locator('.react-flow img')).toHaveCount(0)
  await page.locator('.react-flow__node[data-id="part:gps"]').focus()
  await page.keyboard.press('c')
  const list = page.locator('dialog.connect')
  await expect(list).toBeVisible()
  await list.getByLabel('Port').selectOption(FROM)
  await list.getByLabel('Search').focus()
  await expect(list.locator('li').first()).toHaveAttribute('data-end-of', 'camera.usb') // what fits stands first
  await expect(list.locator('li .sign')).toHaveCount(ends.length + 1)
  await expect(list.locator('img')).toHaveCount(0)
  await expect(list).toContainText(evil)
  await page.screenshot({ path: `${pictures}draw-connect-list.png` })
  await page.keyboard.type('laptop')
  await page.keyboard.press('Enter') // it cannot be joined: the list stays, with its reason
  await expect(list).toBeVisible()
  expect(edits()).toEqual([])
  await list.getByLabel('Search').fill('')
  await page.keyboard.press('ArrowDown')
  await page.keyboard.press('Enter')
  await expect(list).toHaveCount(0)
  await expect.poll(edits).toEqual([[{ connect: { ports: [{ kind: 'port', path: FROM }, { kind: 'port', path: 'computer.uart0' }], type: WIRE } }]])
  expect(complaints).toEqual([])
  await app.close()
})

test('the list says that it waits, also when something else went wrong before', async () => {
  const { page, app } = await open('list-waits', { ...plain, edit: { refuse: 1 }, fits: { [FROM]: { link_types, ends, delay: 1500 } } })
  await drag(page, 'lidar', 60, 90)
  await page.waitForTimeout(800) // refused, and the message stays
  await page.locator('.react-flow__node[data-id="part:gps"]').focus()
  await page.keyboard.press('c')
  await expect(page.locator('dialog.connect')).toContainText('Asking the checker…')
  await expect(page.locator('dialog.connect li').first()).toBeVisible()
  await app.close()
})

test('a prepared example can only be looked at', async () => {
  const { app, page, complaints } = await start(`${APP}fixtures/ground-robot`)
  await settled(page)
  await expect(page.locator('.library')).toHaveCount(0)
  await expect(page.getByRole('button', { name: 'Connect to…' })).toHaveCount(0)
  const before = await spots(page)
  await drag(page, 'lidar', 60, 90)
  await hold(page, await middle(page, at(FROM)), await middle(page, at('camera.usb')))
  await expect(page.locator('.pulling')).toHaveCount(0)
  await page.mouse.up()
  expect(await spots(page)).toEqual(before)
  expect(complaints).toEqual([])
  await app.close()
})

// ---- with the real program

const REPO = resolve(APP, '..')
const example = (folder: string) => {
  cpSync(resolve(REPO, 'examples/ground-robot'), folder, { recursive: true })
}

test('the real program: a move, a cable plugged elsewhere, a new part', async () => {
  test.skip(REAL === undefined, 'There is no real mechmesh program: name one in MECHMESH_REAL_BIN.')
  const { page, app, folder, complaints } = await open('real', null, example)
  const yaml = () => readFileSync(resolve(folder, 'project.yaml'), 'utf8')
  const start = yaml()
  const before = await spots(page)
  await drag(page, 'laptop', 90, 20)
  const moved = await spots(page)
  expect(Object.keys(before).filter((id) => before[id] !== moved[id])).toEqual(['part:laptop'])
  await expect(page.getByRole('button', { name: 'Arrange again' })).toBeEnabled()
  await page.getByRole('button', { name: 'Check again' }).click()
  await expect(page.locator('.when')).toContainText('Checked at')
  await page.waitForTimeout(800)
  expect(await spots(page)).toEqual(moved)
  expect(yaml()).toBe(start) // a move never touches the project itself

  for (let i = 0; i < 2; i++) await page.getByRole('button', { name: 'Zoom in' }).click()
  await page.locator('[data-label="link:gps_cable"]').click()
  const grip = await middle(page, '[data-line="link:gps_cable"] .grip[data-end^="gps_bridge"]')
  await page.keyboard.press('Escape')
  const more = await middle(page, '[data-part="computer"] .more')
  await hold(page, grip, more)
  const target = `.unfolded ${at('computer.uart0')}`
  await expect(page.locator(target)).toBeVisible()
  const to = await middle(page, target)
  await page.mouse.move(to.x, to.y, { steps: 3 })
  await page.mouse.up()
  await expect.poll(yaml).toMatch(/gps_cable:.*computer\.uart0/)
  await expect(page.locator(`[data-part="computer"] ${at('computer.uart0')}`)).toBeVisible() // it is used now, so it is no longer folded away

  // A port to a port, with the list: the end that has just become free.
  await page.locator('.react-flow__node[data-id="part:gps_bridge"]').focus()
  await page.keyboard.press('c')
  const list = page.locator('dialog.connect')
  await list.getByLabel('Port').selectOption('gps_bridge.serial')
  await list.getByLabel('Search').fill('computer.uart1')
  await expect(list.locator('li')).toHaveCount(1)
  await expect(list.locator('li .sign')).not.toHaveAttribute('data-verdict', 'no')
  await list.getByLabel('Search').press('Enter')
  await expect.poll(() => yaml().split('\n').find((l) => l.includes('gps_bridge.serial'))).toMatch(/computer\.uart1/)
  // A port to a bus, with the mouse.
  await page.getByRole('button', { name: 'Show everything' }).click()
  await page.waitForTimeout(400)
  await hold(page, await middle(page, at('barometer.power')), await middle(page, '[data-link="power_5v"]'))
  await expect(tip(page).locator('.sign')).not.toHaveAttribute('data-verdict', 'no')
  await page.mouse.up()
  await expect.poll(yaml).toMatch(/power_5v:.*barometer\.power/)

  const lines = yaml().split('\n').length
  await page.getByLabel('Search the parts').press('Enter')
  await expect.poll(() => yaml().split('\n').length).toBe(lines + 1)
  expect(complaints).toEqual([])
  await app.close()
})

/** 60 switches with 4 sensors on each, as in scripts/measure-edit.sh. */
function threeHundred(folder: string) {
  const sixty = Array.from({ length: 60 }, (_, i) => i + 1)
  const lines = ['format: 1', 'kind: project', 'name: parts-300', 'libraries: { lib: core }', 'world: { start: "2026-06-01T10:00:00Z", seed: 1 }', 'bodies: { base: { motion: fixed } }', 'components:']
  for (const g of sixty) {
    lines.push(`  switch${g}: { type: lib/ethernet-switch, body: base }`)
    for (const n of [1, 2, 3, 4]) lines.push(`  lidar${g}_${n}: { type: lib/ethernet-lidar, body: base, ports: { eth: { address: 10.0.${g}.${n}/24 } } }`)
  }
  lines.push('links:')
  for (const g of sixty) for (const n of [1, 2, 3, 4]) lines.push(`  cable${g}_${n}: { cable: lib/ethernet-cable, ports: [switch${g}.p${n}, lidar${g}_${n}.eth] }`)
  writeFileSync(resolve(folder, 'project.yaml'), `${lines.join('\n')}\n`)
}

for (const { what, fill, from, limit } of [
  { what: 'ground robot', fill: example, from: 'gps.uart', limit: 250 },
  { what: '300 parts', fill: threeHundred, from: 'switch1.p1', limit: 600 },
]) {
  test(`from the beginning of a line until the verdicts are drawn: ${what}`, async () => {
    test.skip(REAL === undefined, 'There is no real mechmesh program: name one in MECHMESH_REAL_BIN.')
    test.setTimeout(180_000)
    const { page, app } = await open(`times-${what.replace(' ', '-')}`, null, fill)
    const spot = await middle(page, at(from))
    const times: number[] = []
    for (let i = 0; i < 20; i++) {
      await page.mouse.move(spot.x, spot.y)
      await page.mouse.down()
      const time = page.evaluate(
        () =>
          new Promise<number>((done) => {
            addEventListener('pointermove', () => {
              const began = performance.now()
              const look = () => {
                if (document.querySelector('.react-flow .sign')) requestAnimationFrame(() => { done(performance.now() - began) })
                else requestAnimationFrame(look)
              }
              look()
            }, { once: true, capture: true })
          }),
      )
      await page.waitForTimeout(100) // the listener is there
      await page.mouse.move(spot.x + 9, spot.y + 9)
      times.push(await Promise.race([time, page.waitForTimeout(9000).then(() => { throw new Error('no verdicts') })]))
      await page.keyboard.press('Escape')
      await page.mouse.up()
      await expect(page.locator('.react-flow .sign')).toHaveCount(0)
    }
    times.sort((a, b) => a - b)
    const half = Math.round(times[Math.floor(times.length / 2)] ?? NaN)
    console.log(`verdicts, ${what}: 20 times, middle ${half} ms, largest ${Math.round(times.at(-1) ?? NaN)} ms, limit ${limit + 100} ms`)
    if (!process.env['CI']) expect(half).toBeLessThan(limit + 100) // a machine of GitHub only reports
    await app.close()
  })
}
