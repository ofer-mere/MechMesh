// The report page in the real window, with a stand-in engine (tests/stand-in/faults.mjs).
import { expect as plain, test, type Page } from '@playwright/test'
import type { Report } from '../../src/shared/control.gen'
import { samplesOf } from '../samples'
import { EMPTY, play, press, THINGS } from './scene'

const expect = plain.configure({ timeout: 15_000 })
const LONG = { bad_wifi: 600e9 }
const sample = (name: string) => samplesOf('report/report', 'good').find((s) => s.name.endsWith(`/${name}.json`))?.value as Report
const top = async (page: Page, selector: string) => page.locator(selector).first().evaluate((e) => e.getBoundingClientRect().top)

/** Runs the scene, stops it, and opens the report. */
async function reportOf(name: string, report: Partial<Report>, meanwhile?: (page: Page) => Promise<void>) {
  const opened = await play(name, { scenarios: LONG, things: THINGS, report: { ...EMPTY, ...report } })
  const { page } = opened
  await press(page, 'Run')
  await press(page, 'Report')
  await expect(page.locator('.report-page')).toHaveText('The report comes when the run has ended.')
  if (meanwhile) { await press(page, 'Map'); await meanwhile(page); await press(page, 'Report') }
  expect(opened.sent('report')).toEqual([])
  await press(page, 'Stop')
  await expect(page.locator('.report-page h2')).toBeVisible()
  return opened
}

test('what was not modelled, the stand-ins and the invalid tests stand before every result', async () => {
  const everything = sample('everything')
  const { app, page, complaints } = await reportOf('first', {
    ...everything,
    tests: [...everything.tests, { name: 'fall', result: 'invalid', text: 'left.velocity was never told.', looks: 0, needs: [] }],
    realism: { parts: { drive_left: { modelled: 'traffic', not_modelled: ['heat'] }, gps: { modelled: 'traffic', not_modelled: ['heat', 'rain'] } }, links: { drive_can: { modelled: 'traffic', not_modelled: ['noise'] } } },
    not_broken: [{ link: 'power_24v', why: 'It is checked, not simulated.' }], too_late: sample('generated').too_late ?? [], generated: sample('generated').generated ?? { stretches: [] },
  })
  const first = page.locator('.report-page .first')
  for (const words of ['computer', 'fall: left.velocity was never told.', '1 test is invalid', 'heat: drive_left, gps', 'rain: gps', 'noise: drive_can', 'power_24v: It is checked, not simulated.', 'The moment of this event lies after the end', 'They do not react to the drives.']) await expect(first).toContainText(words)
  await expect(first.locator('[data-part-of="stand-ins"]')).toHaveText('Stand-insThis computer did not run your programs, but a written list:computer')
  await expect(first.locator('[data-part-of="notes"]')).toContainText('a.led is on no link: 1 thing that was sent there is lost')
  await expect(page.getByTestId('report-reason')).toHaveText('test-failed')
  await expect(page.locator('[data-report-link="can"]')).toContainText('yes') // no word about it means that it works
  const results = ['section[aria-label="Tests"]', 'section[aria-label="Events"]', 'section[aria-label="Links"]', 'section[aria-label="Parts that are gone"]']
  const end = await first.evaluate((e) => e.getBoundingClientRect().bottom)
  for (const r of results) expect(await top(page, `.report-page ${r}`), r).toBeGreaterThanOrEqual(end)
  await expect(page.getByTestId('test-counts')).toHaveText('1 failed, 1 invalid, 1 passed')
  await expect(page.locator('[data-test]').first()).toHaveAttribute('data-test', 'stopped') // what failed is first
  await expect(page.getByTestId('report-verdict')).toHaveText('Failed: The test stopped failed at 5.2 s.')
  await expect(page.locator('section[aria-label="Events"]')).toContainText('repaired')
  // A name leads back to the map.
  await first.getByRole('button', { name: 'gps' }).first().click()
  await expect(page.locator('.report-page')).toHaveCount(0)
  await expect(page.locator('.card')).toContainText('gps')
  expect(complaints).toEqual([])
  await app.close()
})

test('a run that did not finish never counts as passed', async () => {
  const { app, page } = await reportOf('unfinished', sample('did-not-finish'))
  await expect(page.getByTestId('report-verdict')).toHaveText('Not finished. The recording has no last line, so this run does not count as passed.')
  await expect(page.getByTestId('report-verdict')).not.toHaveClass(/passed/)
  await expect(page.locator('.first')).toContainText('There were no tests, so nothing was judged.')
  await app.close()
})

test('text of a stranger stays text, and a label that the page does not know is shown', async () => {
  const evil = '<img src=x onerror="window.broken=1"><b>bold</b>\u202e'
  const shown = '<img src=x onerror="window.broken=1"><b>bold</b>[U+202E]'
  const { app, page, complaints } = await reportOf('stranger', {
    verdict: 'failed', text: evil, scenario: evil, stand_ins: [evil], notes: [evil], findings: [evil], program: evil, about_paths: evil,
    project: { name: evil, files: EMPTY.project.files, seed: '1' }, not_broken: [{ link: evil, why: evil }],
    tests: (['failed', 'invalid', 'passed'] as const).map((result) => ({ name: evil, result, text: evil, looks: 1, needs: [evil] })),
    realism: { parts: { [evil]: { modelled: 'made-of-cheese', checked: evil, not_modelled: [evil] } }, links: {} },
    links: { [evil]: { delivered: 0, in_flight: 0, lost: 0, sent: 0, outputs: { load: { text: evil } } } },
    lives: [{ part: evil, time_ns: 1, what: 'crashed', kind: 'ValueError', text: evil }], by_hand: [`- { at: 1ns, note: "${evil}" }`],
  })
  const all = await page.locator('.report-page').innerText()
  expect(all.split(shown).length).toBeGreaterThan(18)
  expect(all).not.toContain('\u202e')
  expect(all).toContain('made-of-cheese')
  await expect(page.locator('.report-page img, .report-page b')).toHaveCount(0)
  expect(await page.evaluate(() => 'broken' in window)).toBe(false)
  await expect(page.locator('.by-hand')).toContainText('U+202E') // the lines are copied as they are, so the page warns
  expect(complaints).toEqual([])
  await app.close()
})

test('what was done by hand is copied as lines for the project file', async () => {
  const { app, page } = await reportOf('copy', {}, async (p) => {
    await p.locator('.faults .chooser select').selectOption('link:drive_can')
    await p.getByRole('button', { name: 'Cut the link' }).click()
    await expect(p.locator('[data-change]')).toHaveCount(1)
  })
  const lines = await page.locator('.by-hand textarea').inputValue()
  expect(lines).toMatch(/^- \{ at: \d+ns, cut: drive_can \}$/)
  await app.evaluate(({ clipboard }) => { clipboard.clear() })
  await page.getByRole('button', { name: 'Copy these lines' }).click()
  await expect(page.locator('.by-hand [role="status"]')).toHaveText('Copied.')
  expect(await app.evaluate(({ clipboard }) => clipboard.readText())).toBe(lines)
  await app.close()
})

test('ten thousand tests: the page comes soon, tells how many are not shown, and can show them', async () => {
  const tests: Report['tests'] = Array.from({ length: 10_000 }, (_, i) => ({ name: `test_${i}`, result: i % 1000 === 7 ? 'failed' : i % 500 === 3 ? 'invalid' : 'passed', text: `drive_${i}.velocity was below ${i} deg/s.`, looks: i, needs: [] }))
  const { app, page } = await play('ten-thousand', { scenarios: LONG, report: { ...EMPTY, verdict: 'failed', text: 'x', tests } })
  await press(page, 'Run')
  await press(page, 'Report')
  const from = Date.now()
  await press(page, 'Stop')
  await expect(page.getByTestId('test-counts')).toHaveText('10 failed, 20 invalid, 9,970 passed')
  const shown = Date.now() - from
  const rows = page.locator('[data-test]')
  await expect(rows).toHaveCount(100)
  expect(await rows.evaluateAll((all) => all.slice(0, 31).map((e) => e.getAttribute('class')))).toEqual([...new Array<string>(10).fill('failed'), ...new Array<string>(20).fill('invalid'), 'passed'])
  const more = page.locator('section[aria-label="Tests"] .more button')
  await expect(more).toHaveText('Show 1,000 more of 9,900 that are not shown')
  const times: number[] = []
  while ((await more.count()) > 0) {
    const t = Date.now()
    const n = await rows.count()
    await more.click()
    await expect.poll(() => rows.count()).toBeGreaterThan(n)
    times.push(Date.now() - t)
  }
  await expect(rows).toHaveCount(10_000)
  console.log(`10,000 tests: the page stood ${shown} ms after Stop; each thousand more took at most ${Math.max(...times)} ms.`)
  expect(shown).toBeLessThan(5000)
  await app.close()
})
