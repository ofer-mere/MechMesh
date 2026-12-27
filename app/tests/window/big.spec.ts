import { mkdirSync, writeFileSync } from 'node:fs'
import { expect, test } from '@playwright/test'
import { bigProject } from '../fixtures'
import { pictures, settled, start } from './open'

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
