import { mkdirSync, writeFileSync } from 'node:fs'
import { expect, test } from '@playwright/test'
import { bigProject, read } from '../fixtures'
import { APP, drawingGround, hold, middle, pictures, settled, spots, start } from './open'

test('300 parts open, and the map moves smoothly', async () => {
  const folder = test.info().outputPath('big')
  mkdirSync(folder, { recursive: true })
  const { view, findings } = bigProject(300)
  writeFileSync(`${folder}/view.json`, JSON.stringify(view))
  writeFileSync(`${folder}/findings.json`, JSON.stringify(findings))
  const before = Date.now()
  const { app, page, complaints } = await start(folder)
  await settled(page)
  console.log(`start of the program until the map is there: ${Date.now() - before} ms`)
  await page.waitForTimeout(500)
  await page.screenshot({ path: `${pictures}big-300.png` })
  expect(await page.locator('[data-part]').count()).toBe(300) // all of them are in sight at first

  // The time between two pictures on the screen while the mouse drags the map, as the page itself sees it.
  const measure = async (what: string) => {
    await page.evaluate(() => {
      const w = window as unknown as { times: number[]; on: boolean }
      w.times = []
      w.on = true
      const tick = (t: number) => {
        w.times.push(t)
        if (w.on) requestAnimationFrame(tick)
      }
      requestAnimationFrame(tick)
    })
    const place = () => page.locator('.react-flow__viewport').evaluate((e) => getComputedStyle(e).transform)
    const from = await place()
    await page.mouse.move(800, 130) // an empty place of the map, under the run bar
    await page.mouse.down()
    for (let i = 1; i <= 120; i++) await page.mouse.move(800 + 250 * Math.sin(i / 12), 130 + 3 * i)
    await page.mouse.up()
    expect(await place()).not.toBe(from)
    const gaps = await page.evaluate(() => {
      const w = window as unknown as { times: number[]; on: boolean }
      w.on = false
      return w.times.slice(1).map((t, i) => t - (w.times[i] ?? t)).sort((a, b) => a - b)
    })
    const at = (q: number) => Math.round((gaps[Math.floor((gaps.length - 1) * q)] ?? NaN) * 10) / 10
    console.log(`${what}: ${gaps.length} pictures, time between two: middle ${at(0.5)} ms, 95 of 100 under ${at(0.95)} ms, longest ${at(1)} ms`)
    return { middle: at(0.5), most: at(0.95), count: gaps.length }
  }
  const far = await measure('everything in sight')
  for (let i = 0; i < 6; i++) await page.getByRole('button', { name: 'Zoom in' }).click()
  const near = await measure('closer, parts come and go')
  for (const m of [far, near]) {
    expect(m.count).toBeGreaterThan(20)
    // The limits are wide on purpose: they must find a map that became several times slower, not the load of the
    // machine. Measured on 27 December 2026 with other work running: middle 33 to 55 ms on a PC and on two Linux cores.
    expect(m.middle).toBeLessThan(100)
    expect(m.most).toBeLessThan(250)
  }
  expect(complaints).toEqual([])
  await app.close()
})

test('300 parts: a box follows the mouse', async () => {
  const { view, findings } = bigProject(300)
  const { ok: library } = read(APP, 'prepared/library.json') as { ok: unknown }
  const ground = drawingGround('big', { view: { ...view, layout: { parts: [], links: [] } }, findings, library })
  const { app, page, complaints } = await start(ground.folder, ground.env)
  await settled(page)
  await expect(page.locator('.library')).toBeVisible()
  const cable = view.links.find((l) => l.shape === 'cable' && l.ends.length === 2 && l.inside === null)
  const part = cable?.ends[0]?.part // a box with a line, which must follow too
  if (part === undefined) throw new Error('no cable')
  const before = await spots(page)
  const from = await middle(page, `[data-part="${part}"] .head strong`)
  await hold(page, from, { x: from.x + 20, y: from.y + 20 })

  // The page notes the time of every picture, and of those that show the box at a new place. The second is what a person
  // sees as smooth or not, and it is longer: not every picture has something new.
  await page.evaluate((id) => {
    const w = window as unknown as { seen: number[]; all: number[] }
    w.seen = []
    w.all = []
    const box = document.querySelector<HTMLElement>(`.react-flow__node[data-id="${id}"]`)
    let last = ''
    const tick = (t: number) => {
      const now = box?.style.transform ?? ''
      if (now !== last) w.seen.push(t)
      last = now
      if (w.seen.length > 0) w.all.push(t)
      if (w.seen.length <= 60) requestAnimationFrame(tick)
    }
    requestAnimationFrame(tick)
  }, `part:${part}`)
  const seen = () => page.evaluate(() => { const { seen, all } = window as unknown as { seen: number[]; all: number[] }; return { seen, all } })
  // No question to the page between two steps: it would cost a picture each time.
  let step = 0
  const steps = async (n: number) => {
    for (const end = step + n; step < end; step++) await page.mouse.move(from.x + 20 + 200 * Math.sin(step / 10), from.y + 20 + 60 * Math.sin(step / 17))
  }
  await steps(150)
  while (step < 900 && (await seen()).seen.length <= 60) await steps(50)
  const { seen: times, all } = await seen()
  expect(times).toHaveLength(61)
  const during = await spots(page)
  expect(Object.keys(before).filter((id) => before[id] !== during[id])).toEqual([`part:${part}`])
  const between = (at: number[]) => {
    const gaps = at.slice(1).map((t, i) => t - (at[i] ?? t)).sort((a, b) => a - b)
    const round = (x: number | undefined) => Math.round((x ?? NaN) * 10) / 10
    return { middle: round(gaps[Math.floor(gaps.length / 2)]), words: `middle ${round(gaps[Math.floor(gaps.length / 2)])} ms, longest ${round(gaps.at(-1))} ms` }
  }
  const [drawn, places] = [between(all), between(times)]
  console.log(`a box is dragged on 300 parts: ${all.length} pictures, time between two: ${drawn.words}`)
  console.log(`  of these, 60 show the box at a new place, time between two: ${places.words}`)
  await page.mouse.up()
  // A machine of GitHub only reports.
  if (!process.env['CI']) expect(drawn.middle).toBeLessThanOrEqual(50)
  if (!process.env['CI']) expect(places.middle).toBeLessThan(250) // wide on purpose, as above; measured 48 to 64 ms beside a build
  await expect.poll(() => ground.edits().length).toBe(1)
  expect(complaints).toEqual([])
  await app.close()
})
