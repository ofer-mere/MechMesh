// The bodies seen from above, in the real window, with a stand-in engine (tests/stand-in/faults.mjs).
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect as plain, test, type Page } from '@playwright/test'
import { bigProject } from '../fixtures'
import { EMPTY, play, press } from './scene'

const expect = plain.configure({ timeout: 15_000 })
const LONG = { bad_wifi: 600e9 }
const ABOUT = 'The bodies follow <b>written</b> paths.'

/** The middle of each mark in the picture, and the numbers of the list beside it. */
const seen = (page: Page) =>
  page.evaluate(() => {
    const marks = [...document.querySelectorAll('[data-body-mark]')].map((e) => [e.getAttribute('data-body-mark') ?? '', ...(/translate\(([-\d.e]+) ([-\d.e]+)\)/.exec(e.getAttribute('transform') ?? '') ?? []).slice(1).map(Number)] as [string, number, number])
    const rows = [...document.querySelectorAll('[data-body-row]')].map((e) => [e.getAttribute('data-body-row') ?? '', ...[...e.querySelectorAll('td')].map((c) => Number.parseFloat(c.innerText))] as [string, number, number, number, number])
    return { marks, rows, scale: Number(document.querySelector('.plane svg')?.getAttribute('data-scale')) }
  })

test('bodies stand where the engine says, with their paths, a scale and the sentence about the paths', async () => {
  const { app, page, complaints } = await play('from-above', { scenarios: LONG, bodies: 3, about: ABOUT, report: { ...EMPTY, about_paths: ABOUT } })
  await press(page, 'Run')
  await press(page, 'Top view')
  await expect(page.locator('[data-body-mark]')).toHaveCount(3)
  await expect(page.locator('.plane .path')).toHaveCount(3)
  const first = await seen(page)
  await expect.poll(async () => (await seen(page)).rows[0]?.[1]).not.toBe(first.rows[0]?.[1]) // it moves
  await press(page, 'Pause')
  await expect(page.getByTestId('phase')).toHaveText('Paused')
  const { marks, rows, scale } = await seen(page)
  const [a, b] = [marks[0], marks[2]]
  const [ra, rb] = [rows[0], rows[2]]
  if (!a || !b || !ra || !rb) throw new Error('no bodies')
  // East is right and north is up, in the scale of the picture. The list shows two places, so half a centimetre each.
  expect(Math.abs(b[1] - a[1] - (rb[1] - ra[1]) * scale)).toBeLessThan(0.02 * scale)
  expect(Math.abs(a[2] - b[2] - (rb[2] - ra[2]) * scale)).toBeLessThan(0.02 * scale)
  const plane = await page.locator('.plane').boundingBox()
  for (const [, x, y] of marks) expect(x > 0 && y > 0 && x < (plane?.width ?? 0) && y < (plane?.height ?? 0)).toBe(true)
  await expect(page.getByTestId('scale')).toHaveText(/^\d+ (m|km)$/)

  // With the mouse: nearer, back, and a body chosen in the picture.
  await page.getByRole('button', { name: 'Zoom in' }).click()
  await expect.poll(async () => (await seen(page)).scale).toBeGreaterThan(scale)
  await page.locator('.plane').getByRole('button', { name: 'Show everything' }).click()
  await expect.poll(async () => (await seen(page)).scale).toBe(scale)
  await page.locator('[data-body-mark="robot"]').click()
  await expect(page.locator('[data-body-row="robot"]')).toHaveClass('chosen')

  for (const view of ['Map', 'Top view', 'Report']) {
    await press(page, view)
    await expect(page.getByTestId('about-paths')).toHaveText(ABOUT)
    await expect(page.getByTestId('about-paths')).toBeVisible()
  }
  await press(page, 'Stop')
  await expect(page.getByTestId('report-about-paths')).toHaveText(ABOUT)
  expect(complaints).toEqual([])
  await app.close()
})

test('without bodies it says so, and makes no sentence up', async () => {
  const { app, page } = await play('no-bodies', { scenarios: LONG })
  await press(page, 'Run')
  await press(page, 'Top view')
  await expect(page.locator('.top-view .hint').first()).toContainText('The engine tells no places')
  await expect(page.getByTestId('about-paths')).toHaveCount(0)
  await app.close()
})

test('two hundred bodies and ten states a second: the window stays usable', async () => {
  const big = bigProject(200)
  const { app, page } = await play('two-hundred', { scenarios: { drive: 600e9 }, bodies: 200 }, { answers: { ...big, view: { ...big.view, scenarios: ['drive'] } } })
  await press(page, 'Run')
  await press(page, 'Top view')
  await expect(page.locator('[data-body-mark]')).toHaveCount(200)
  const measured = await page.evaluate(async () => {
    const gaps: number[] = []
    const times = new Set<string>()
    const end = performance.now() + 5000
    for (let last = performance.now(); last < end; ) {
      const now = await new Promise<number>((done) => requestAnimationFrame(done))
      gaps.push(now - last)
      last = now
      times.add(document.querySelector('[data-testid="time"]')?.innerHTML ?? '')
    }
    gaps.sort((a, b) => a - b)
    return { frames: gaps.length, median: gaps[gaps.length >> 1] ?? 0, p95: gaps[Math.floor(gaps.length * 0.95)] ?? 0, longest: gaps.at(-1) ?? 0, states: times.size }
  })
  const before = Date.now()
  await press(page, 'Pause')
  await expect(page.getByTestId('phase')).toHaveText('Paused')
  const click = Date.now() - before
  console.log(`200 bodies: ${measured.states} states drawn in 5 s, ${measured.frames} frames, time between two: median ${measured.median.toFixed(0)} ms, 95 % under ${measured.p95.toFixed(0)} ms, longest ${measured.longest.toFixed(0)} ms. A click on Pause took ${click} ms.`)
  expect(measured.states).toBeGreaterThan(35)
  expect(measured.p95).toBeLessThan(200)
  expect(click).toBeLessThan(1500)
  await app.close()
})

test('the paths are in the picture also if the first state comes before them, and what is too far away is told', async () => {
  const { app, page } = await play('early', { scenarios: LONG, bodies: 2, early: true, state: { bodies: { robot: [1, 1, 0, 0], lost: [2e10, 0, 0, 0] } } })
  await press(page, 'Run')
  await press(page, 'Top view')
  await expect(page.locator('.plane .path')).toHaveCount(2)
  await expect(page.locator('[data-body-mark]')).toHaveCount(1)
  await expect(page.locator('.bodies .missing')).toHaveText('1 body is too far away to be drawn.')
  const room = await page.locator('.plane').boundingBox()
  for (const path of await page.locator('.plane .path').all()) {
    const box = await path.boundingBox()
    if (!room || !box) throw new Error('nothing is drawn')
    expect(box.x >= room.x && box.y >= room.y && box.x + box.width <= room.x + room.width && box.y + box.height <= room.y + room.height).toBe(true)
  }
  await app.close()
})

test('Delete and F2 do nothing while the map is hidden', async () => {
  const { app, page, folder } = await play('hidden-map', { scenarios: LONG, bodies: 2, report: EMPTY })
  const file = resolve(folder, 'project.yaml')
  const asked = () => readFileSync(resolve(folder, 'stand-in-calls.jsonl'), 'utf8').split('\n').filter((l) => l.includes('remove') && l.includes('gps')).length
  const before = readFileSync(file, 'utf8')
  await press(page, 'Run')
  await page.locator('.react-flow__node[data-id="part:gps"] .names strong').click()
  await expect(page.locator('.card')).toContainText('gps')
  for (const [view, place] of [['Top view', '.bodies h2'], ['Report', '.report-page']] as const) {
    await press(page, view)
    await page.locator(place).click()
    await page.keyboard.press('Delete')
    await page.keyboard.press('F2')
    await page.waitForTimeout(700)
    expect([asked(), readFileSync(file, 'utf8')], view).toEqual([0, before])
  }
  // On the map the key works as before, and no name is being typed.
  await press(page, 'Map')
  await expect(page.locator('.card input.name, .card .renaming input')).toHaveCount(0)
  await page.locator('.react-flow__node[data-id="part:gps"] .names strong').click()
  await page.keyboard.press('Delete')
  await expect.poll(asked).toBe(1)
  await app.close()
})
