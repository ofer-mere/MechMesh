import { mkdirSync, writeFileSync } from 'node:fs'
import { expect, test, type Page } from '@playwright/test'
import { fixtures } from '../fixtures'
import { APP, pictures, settled, start } from './open'

const get = (name: string) => {
  const f = fixtures.find((x) => x.name === name)
  if (!f) throw new Error(`no fixture ${name}`)
  return f
}

test('the first page leads to a project and back', async () => {
  const { app, page, complaints } = await start()
  expect(await page.locator('[data-example]').count()).toBe(fixtures.length)
  await page.screenshot({ path: `${pictures}start.png` })
  await page.locator('[data-example="team"]').click()
  await settled(page)
  await expect(page.locator('h1')).toHaveText(get('team').view.project.name ?? '')
  await page.getByRole('button', { name: 'All projects' }).click()
  await expect(page.locator('[data-example]').first()).toBeVisible()
  expect(complaints).toEqual([])
  await app.close()
})

test('the keyboard is enough', async () => {
  const { app, page } = await start(`${APP}fixtures/broken-09-baud-mismatch`)
  await settled(page)
  const list = page.getByRole('listbox')
  for (let i = 0; i < 6 && !(await list.evaluate((e) => e === document.activeElement)); i++) await page.keyboard.press('Tab')
  await expect(list).toBeFocused()
  await page.keyboard.press('Enter') // the first finding: the error on the cable
  await expect(page.locator('.card h2')).toHaveText('gps_cable')
  await page.keyboard.press('ArrowDown')
  await expect(page.locator('.card h2')).toHaveText('gps_cable') // the arrows only move, Enter shows
  await page.keyboard.press('Enter')
  await expect(page.locator('.card h2')).toHaveText('gps')
  await page.keyboard.press('Escape')
  await expect(page.locator('.card')).toHaveCount(0)
  // The boxes on the map can be reached too.
  await page.locator('.react-flow__node[data-id="part:bridge"]').focus()
  await page.keyboard.press('Enter')
  await expect(page.locator('.card h2')).toHaveText('bridge')
  await app.close()
})

test('a click on the map tells about the thing', async () => {
  const { app, page } = await start(`${APP}fixtures/broken-14-ip-through-switch`)
  await settled(page)
  const title = page.locator('.card h2')
  await page.locator('[data-part="switch"] .head').click()
  await expect(title).toHaveText('switch')
  await page.locator('[data-port="lidar_rear.eth"]').click()
  await expect(title).toHaveText('lidar_rear')
  await expect(page.locator('.card details[open] summary')).toContainText('eth')
  await expect(page.locator('.mine')).toContainText('both use 192.168.1.201')
  // The line itself, not its name: a point on it, a little way from the port.
  await expect(page.locator('.react-flow__edge[data-id="link:front"]')).toHaveCount(1) // it is drawn after the boxes
  const eth = await page.locator('[data-port="lidar_front.eth"]').boundingBox()
  if (!eth) throw new Error('not on the page')
  await page.mouse.click(eth.x + eth.width + 14, eth.y + eth.height / 2)
  await expect(title).toHaveText('front')
  await page.locator('[data-label="link:rear"]').click()
  await expect(title).toHaveText('rear')
  await page.locator('[data-body="box"] .tab').click()
  await expect(title).toHaveText('box')
  // Unused ports come and go.
  const rows = page.locator('[data-part="switch"] li')
  await expect(rows).toHaveCount(2)
  await page.getByRole('button', { name: 'Show 7 unused ports' }).click()
  await expect(rows).toHaveCount(9)
  await page.mouse.click(420, 120) // the empty ground
  await expect(page.locator('.card')).toHaveCount(0)
  await app.close()
})

// A line is drawn only when the map knows the places of the ports. A choice makes the boxes anew, and the map forgot
// these places until it had measured the boxes again: for a moment there were no lines, and a click on one hit the empty
// map. Here the page learns 500 ms late that a box was measured, so the moment cannot be missed.
test('the lines stay on the map when something is chosen, also while the boxes are measured late', async () => {
  const { app, page } = await start(`${APP}fixtures/broken-14-ip-through-switch`)
  await page.addInitScript(() => {
    const Real = window.ResizeObserver
    window.ResizeObserver = class extends Real {
      constructor(tell: ResizeObserverCallback) {
        super((entries, observer) => { setTimeout(() => { tell(entries, observer) }, 500) })
      }
    }
  })
  await page.reload()
  await settled(page)
  const lines = page.locator('.react-flow__edge')
  await expect(lines).toHaveCount(2)
  await page.locator('[data-port="lidar_rear.eth"]').click()
  await expect(page.locator('.mine')).toContainText('both use 192.168.1.201')
  expect(await lines.count()).toBe(2) // at once: waiting for them would hide that they were gone
  const eth = await page.locator('[data-port="lidar_front.eth"]').boundingBox()
  if (!eth) throw new Error('not on the page')
  await page.mouse.click(eth.x + eth.width + 14, eth.y + eth.height / 2)
  await expect(page.locator('.card h2')).toHaveText('front')
  expect(await lines.count()).toBe(2)
  await app.close()
})

test('pictures: dark, a chosen part, an opened assembly, the key', async () => {
  const { app, page } = await start(`${APP}fixtures/ground-robot`)
  await settled(page)
  await page.emulateMedia({ colorScheme: 'dark' })
  await page.screenshot({ path: `${pictures}ground-robot-dark.png` })
  await page.locator('[data-finding]', { hasText: 'bosch-bmp388: the quotes' }).click()
  await page.waitForTimeout(300)
  await page.screenshot({ path: `${pictures}ground-robot-chosen-dark.png` })
  await page.emulateMedia({ colorScheme: 'light' })
  await page.getByRole('button', { name: 'How to read the map' }).click()
  await page.screenshot({ path: `${pictures}ground-robot-chosen.png` })
  await app.close()
  const team = await start(`${APP}fixtures/team`)
  await settled(team.page)
  await team.page.locator('[data-part="robot1"] .open').click()
  await team.page.getByRole('button', { name: 'Show everything' }).click()
  await team.page.waitForTimeout(300)
  await team.page.screenshot({ path: `${pictures}team-opened.png` })
  await team.app.close()
})

/** Signs that change what a person sees: in any text of the page, or in a word that is read out or shown at the mouse. */
const unseen = (page: Page) =>
  page.evaluate(() => {
    const signs = /[\u061c\u200b-\u200f\u2028-\u202e\u2060\u2066-\u2069\ufeff]/
    const all: string[] = []
    const nodes = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
    while (nodes.nextNode()) all.push(nodes.currentNode.textContent ?? '')
    for (const e of document.querySelectorAll('*')) for (const a of ['title', 'aria-label', 'placeholder', 'label', 'alt']) all.push(e.getAttribute(a) ?? '')
    return all.filter((t) => signs.test(t))
  })

test('signs that turn or hide letters are written out, wherever a text of the project stands', async () => {
  const { view, findings } = get('broken-09-baud-mismatch')
  const evil = 'photo_\u202egnp.exe\u200b\u2028'
  const seen = 'photo_[U+202E]gnp.exe[U+200B][U+2028]'
  const folder = test.info().outputPath('signs')
  mkdirSync(folder, { recursive: true })
  const values = <T extends { name: string; text: string }>(all: T[]) => all.map((v) => ({ ...v, name: `${v.name} ${evil}`, text: evil }))
  writeFileSync(
    `${folder}/view.json`,
    JSON.stringify({
      ...view,
      project: { ...view.project, name: evil, description: evil },
      parts: view.parts.map((p) => ({ ...p, label: evil, type_name: evil, summary: evil, settings: values(p.settings), ports: p.ports.map((x) => ({ ...x, label: evil, role: evil, values: values(x.values), not_known: [evil] })) })),
      links: view.links.map((l) => ({ ...l, label: evil, type_name: evil, summary: evil, settings: values(l.settings), lost_ends: [evil] })),
      variants: [evil],
      scenarios: [evil, 'other'],
    }),
  )
  writeFileSync(`${folder}/findings.json`, JSON.stringify({ ...findings, findings: findings.findings.map((f) => ({ ...f, text: evil, place: evil, variant: evil })) }))
  const { app, page, complaints } = await start(folder)
  await settled(page)
  await expect(page.locator('h1')).toHaveText(seen)
  await expect(page.locator('[data-finding="0"] .text')).toHaveText(seen)
  await expect(page.locator('.react-flow .part strong').first()).toHaveText(seen)
  expect(await unseen(page)).toEqual([])
  for (const place of ['[data-finding="0"]', '.react-flow .part .head', '.wire-label', '.bar .project']) {
    await page.locator(place).first().click()
    await expect(page.locator('.card')).toContainText(seen)
    await page.locator('.card details').evaluateAll((all) => { for (const d of all) (d as HTMLDetailsElement).open = true })
    expect(await unseen(page), place).toEqual([])
    if (place.includes('.part')) await page.screenshot({ path: `${pictures}signs.png` })
    await page.keyboard.press('Escape')
  }
  expect(complaints).toEqual([])
  await app.close()
})

test('a project from a stranger stays text, and the page is locked in', async () => {
  const { view, findings } = get('broken-09-baud-mismatch')
  const evil = '<img src=x onerror="document.title=1"><script>document.title=2</script>'
  const folder = test.info().outputPath('stranger')
  mkdirSync(folder, { recursive: true })
  writeFileSync(`${folder}/view.json`, JSON.stringify({ ...view, project: { ...view.project, name: evil }, parts: view.parts.map((p) => ({ ...p, label: evil, summary: evil })) }))
  writeFileSync(`${folder}/findings.json`, JSON.stringify({ ...findings, findings: findings.findings.map((f) => ({ ...f, text: evil })) }))
  const { app, page } = await start(folder)
  await settled(page)
  await expect(page.locator('h1')).toHaveText(evil)
  await page.locator('[data-finding="0"]').click()
  expect(await page.locator('img, #root script').count()).toBe(0)
  expect(await page.title()).toBe('MechMesh')

  const tries = await page.evaluate(async () => {
    const works = async (f: () => unknown) => {
      try {
        return Boolean(await f())
      } catch {
        return false
      }
    }
    return {
      node: 'require' in window || 'process' in window || 'Buffer' in window,
      // In a timer: code that Playwright runs directly may use eval, whatever the rules of the page are.
      // eslint-disable-next-line @typescript-eslint/no-implied-eval, @typescript-eslint/no-unsafe-call -- this must be refused
      eval: await works(() => new Promise((yes, no) => setTimeout(() => { try { yes(new Function('return 1')()) } catch { no(new Error('refused')) } }, 50))),
      network: await works(() => fetch('https://example.com/')),
      file: await works(() => fetch('mechmesh://app/../../package.json').then((r) => r.ok)),
      picture: await works(() => new Promise((yes, no) => { const i = new Image(); i.onload = yes; i.onerror = no; i.src = 'data:image/gif;base64,R0lGODlhAQABAAAAACw=' })),
      window: window.open('https://example.com/') !== null,
    }
  })
  expect(tries).toEqual({ node: false, eval: false, network: false, file: false, picture: false, window: false })
  // The bridge hands nothing of the shell to the page: taking the menu listener away gives nothing back.
  expect(await page.evaluate(() => typeof (window as unknown as { mechmesh: { onMenu(l: () => void): () => unknown } }).mechmesh.onMenu(() => undefined)())).toBe('undefined')
  await page.evaluate(() => { location.href = 'https://example.com/' })
  await page.waitForTimeout(300)
  expect(page.url()).toBe('mechmesh://app/index.html')
  expect(app.windows()).toHaveLength(1)
  const settings = await app.evaluate(({ BrowserWindow }) => {
    const w = BrowserWindow.getAllWindows()[0]?.webContents as unknown as { getLastWebPreferences(): Record<string, unknown> }
    const { contextIsolation, nodeIntegration, sandbox } = w.getLastWebPreferences()
    return { contextIsolation, nodeIntegration, sandbox }
  })
  expect(settings).toEqual({ contextIsolation: true, nodeIntegration: false, sandbox: true })
  await app.close()
})
