import { mkdirSync } from 'node:fs'
import { expect, test, type Page } from '@playwright/test'
import { countLine } from '../../src/map/words'
import type { Finding } from '../../src/shared/findings.gen'
import type { Link, SystemView } from '../../src/shared/system-view.gen'
import { fixtures } from '../fixtures'
import { APP, pictures, settled, start } from './open'

mkdirSync(pictures, { recursive: true })

// The expected numbers come from the fixture alone, not from the drawing code.
const hasNode = (l: Link) => l.shape !== 'cable' || l.ends.length !== 2
function expected(view: SystemView, scope: (inside: string | null) => boolean) {
  const links = view.links.filter((l) => scope(l.inside))
  return {
    parts: view.parts.filter((p) => scope(p.inside)).length,
    bodies: view.bodies.filter((b) => scope(b.inside)).length,
    nodes: links.filter(hasNode).length,
    lines: links.reduce((n, l) => n + (hasNode(l) ? l.ends.length : 1), 0),
  }
}
const shown = async (page: Page) => ({
  parts: await page.locator('[data-part]').count(),
  bodies: await page.locator('[data-body]').count(),
  nodes: await page.locator('[data-link]').count(),
  lines: await page.locator('[data-line]').count(),
})

/** The thing on the map that must be marked as chosen after a click on a finding. */
const chosenThing = (page: Page, { kind, path }: Finding['on'], view: SystemView) => {
  if (kind === 'project') return page.locator('.project[aria-pressed="true"]')
  if (kind === 'port') return page.locator(`li.chosen[data-port="${path}"]`)
  if (kind === 'part') return page.locator(`.chosen[data-part="${path}"]`)
  if (kind === 'body') return page.locator(`.chosen[data-body="${path}"] .tab`)
  const link = view.links.find((l) => l.path === path)
  return link && hasNode(link) ? page.locator(`.chosen[data-link="${path}"]`) : page.locator(`.wire-label.chosen[data-label="link:${path}"]`)
}

for (const { name, view, findings } of fixtures) {
  test(name, async () => {
    const { app, page, complaints } = await start(`${APP}fixtures/${name}`)
    await expect(page.getByTestId('counts')).toHaveText(countLine(findings.counts))
    expect(await page.locator('[data-finding]').count()).toBe(findings.findings.length)
    if (view.readable) {
      await settled(page)
      expect(await shown(page)).toEqual(expected(view, (inside) => inside === null))
    } else await expect(page.getByText('There is no map yet')).toBeVisible()
    await page.screenshot({ path: `${pictures}${name}.png` })

    // Every finding leads to its own thing, and that thing is in sight and not under the card.
    for (const [number, f] of findings.findings.entries()) {
      await page.locator(`[data-finding="${number}"]`).click()
      const card = page.locator('.card')
      await expect(card.locator('.current')).toContainText(f.text.slice(0, 150))
      const thing = chosenThing(page, f.on, view)
      await expect(thing, `${f.on.kind} ${f.on.path}`).toBeVisible()
      expect(await page.locator('.part.chosen, .hub.chosen, .frame.chosen, li.chosen').count()).toBeLessThanOrEqual(2) // a port and its part
      if (f.on.kind === 'project') continue
      await expect(async () => {
        const [a, b, map] = [await thing.boundingBox(), await card.boundingBox(), await page.locator('main').boundingBox()]
        if (!a || !b || !map) throw new Error('not on the page')
        expect(a.x).toBeGreaterThanOrEqual(map.x)
        expect(a.y).toBeGreaterThanOrEqual(map.y)
        expect(a.y + Math.min(a.height, 60)).toBeLessThanOrEqual(map.y + map.height)
        expect(a.x + Math.min(a.width, 60)).toBeLessThanOrEqual(b.x)
      }).toPass({ timeout: 3000 })
    }

    // Everything opened: every part, body, link and line of the project is there.
    for (let button; await (button = page.getByRole('button', { name: 'Show what is inside' }).and(page.locator('.open')).first()).count(); ) await button.dispatchEvent('click')
    if (view.readable) {
      // The lines are drawn one step after the boxes, when the boxes have been measured. So wait for them:
      // a count taken at once failed one run on a slow machine (0 lines where 2 were expected).
      await settled(page)
      await expect(async () => { expect(await shown(page)).toEqual(expected(view, () => true)); }).toPass({ timeout: 5000 })
    }
    expect(complaints).toEqual([])
    await app.close()
  })
}
