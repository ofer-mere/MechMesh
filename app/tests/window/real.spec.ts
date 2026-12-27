// The window with the real mechmesh program, not the stand-in.
// The program is MECHMESH_REAL_BIN, else .cache/bin/mechmesh.exe on Windows. Without either, these tests are skipped.
import { cpSync, existsSync, mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect, test, type Page } from '@playwright/test'
import { APP, pictures, settled, start } from './open'

const REPO = resolve(APP, '..')
const built = resolve(REPO, '.cache/bin/mechmesh.exe')
const named = process.env['MECHMESH_REAL_BIN'] ?? (process.platform === 'win32' ? built : undefined)
const REAL = named !== undefined && existsSync(named) ? named : undefined

test.skip(REAL === undefined, 'There is no real mechmesh program: build .cache/bin/mechmesh.exe, or name one in MECHMESH_REAL_BIN.')

/** A folder of one test, with a data folder of its own for the app. */
function ground(name: string) {
  const root = resolve(REPO, '.cache/tmp/real', name)
  rmSync(root, { recursive: true, force: true })
  mkdirSync(resolve(root, 'app-data'), { recursive: true })
  return { root, env: { MECHMESH_BIN: REAL ?? '', MECHMESH_USER_DATA: resolve(root, 'app-data') } }
}

/** Everything that the window shows of a project, as text, without the name of its folder. */
async function seen(page: Page) {
  await settled(page)
  const texts = (selector: string) => page.locator(selector).allInnerTexts()
  const all = async () => ({
    title: await page.locator('h1').innerText(),
    counts: await page.getByTestId('counts').innerText(),
    findings: await texts('[data-finding]'),
    // Each box and line: what it is, what it says, and where it stands.
    boxes: await page.locator('.react-flow__node').evaluateAll((all) => all.map((e) => `${e.getAttribute('data-id')} @ ${(e as HTMLElement).style.transform}: ${(e as HTMLElement).innerText}`).sort()),
    lines: await page.locator('[data-line]').evaluateAll((all) => all.map((e) => `${e.getAttribute('data-line')}: ${e.querySelector('path')?.getAttribute('d') ?? ''}`).sort()),
  })
  const closed = await all()
  // The card of every finding: what it says about the thing, and its values. A prepared example shows a value as text,
  // a real project as an input, so the values are read out of both forms.
  const cards: string[] = []
  const values: Record<string, string>[] = []
  for (let i = 0; i < closed.findings.length; i++) {
    await page.locator(`[data-finding="${i}"]`).click()
    const card = await page.locator('.card').evaluate((e) => {
      const words = (selector: string) =>
        [...e.querySelectorAll(selector)].map((x) => {
          const copy = x.cloneNode(true) as Element
          copy.querySelectorAll(x.closest('.mine') ? 'button' : '.plug').forEach((b) => { b.remove() })
          return copy.textContent
        })
      const values: Record<string, string> = {}
      for (const x of e.querySelectorAll('[data-fact], [data-field]')) {
        const name = [x.closest('details')?.querySelector('summary span')?.textContent, x.getAttribute('data-fact') ?? x.getAttribute('data-field')].filter(Boolean).join('.')
        const input = x.querySelector('input, select')
        const shown =
          input instanceof HTMLInputElement ? input.value || input.placeholder : input instanceof HTMLSelectElement ? input.value || (input.selectedOptions[0]?.textContent ?? '').replace(/^usual: |^not set$/, '') : x.querySelector('output, dd > span')?.textContent
        values[name] = (shown ?? '').replace(/^\[(.*)\]$/, '$1')
      }
      // "sits on" is an input in a real project, so it is among the values there.
      return { words: words('h2, .kind, .mine > div, .realism, .ends li, :scope > dl > div').filter((w) => !w.startsWith('sits on')), values }
    })
    cards.push(card.words.join(' | '))
    values.push(card.values)
  }
  return { ...closed, cards, values }
}

const PROJECTS = { arm: 'examples/arm', draft4: 'examples/draft4', 'ground-robot': 'examples/ground-robot', team: 'examples/team', 'remote-rover': 'app/samples/remote-rover' }

for (const [name, folder] of Object.entries(PROJECTS)) {
  test(`${name}: the real program shows what the prepared example shows`, async () => {
    const { env } = ground(name)
    const prepared = await start(`${APP}fixtures/${name}`, env)
    const expected = await seen(prepared.page)
    await prepared.app.close()

    const real = await start(resolve(REPO, folder), env)
    await settled(real.page)
    await expect(real.page.locator('.bar .file')).toHaveText(resolve(REPO, folder))
    await real.page.screenshot({ path: `${pictures}real-${name}.png` })
    const got = await seen(real.page)
    // The one wanted difference: the prepared answers name files from the repository on, the app gives the program a full
    // path, so the card about the whole project shows the full path of project.yaml.
    const root = `${REPO.replaceAll('\\', '/')}/`
    got.cards = got.cards.map((card) => card.replaceAll(root, ''))
    for (const part of ['title', 'counts', 'findings', 'boxes', 'lines', 'cards'] as const) expect.soft(got[part], part).toEqual(expected[part])
    // A card that can change values shows more of them, but none of the prepared ones is missing or different.
    expected.values.forEach((v, i) => { expect.soft(got.values[i], `values of card ${i}`).toMatchObject(v) })
    expect(expected.values.flatMap((v) => Object.keys(v)).length).toBeGreaterThan(0)
    console.log(`${name}: ${got.boxes.length} boxes, ${got.lines.length} lines, ${got.findings.length} findings; ${got.counts}`)
    expect(real.complaints).toEqual([])
    await real.app.close()
  })
}

/** A serial cable between two parts that need the same speed. The receiver sends at 38400 unless it is set. */
const cable = (baud: number) => `format: 1
kind: project
name: cable
libraries: { lib: core }
world: { start: "2026-06-01T10:00:00Z", seed: 1, origin: { latitude: 47.0deg, longitude: 8.0deg } }
bodies: { box: { motion: fixed } }
components:
  gps: { type: lib/gps-receiver, body: box, ports: { uart: { baud: ${baud} } } }
  bridge: { type: lib/serial-to-ethernet }
links:
  gps_cable: { cable: lib/serial-cable, ports: [gps.uart, bridge.serial] }
`

test('the real program: an error appears and goes away with check again; bad folders are explained', async () => {
  const { root, env } = ground('edit')
  const folder = resolve(root, 'cable')
  mkdirSync(folder)
  const write = (text: string) => {
    writeFileSync(resolve(folder, 'project.yaml'), text)
  }
  write(cable(115200))
  const { app, page, complaints } = await start(folder, env)
  await settled(page)
  const counts = page.getByTestId('counts')
  const again = page.getByRole('button', { name: 'Check again' })
  await expect(counts).toContainText('0 errors')

  write(cable(38400))
  await again.click()
  await expect(counts).toContainText('1 errors')
  const error = page.locator('[data-finding]', { hasText: 'baud must be the same everywhere' })
  await error.click()
  await expect(page.locator('.card h2')).toHaveText('gps_cable')
  await page.screenshot({ path: `${pictures}real-baud-error.png` })

  write(cable(115200))
  await again.click()
  await expect(counts).toContainText('0 errors')
  await expect(page.locator('.card h2')).toHaveText('gps_cable') // what was chosen stays chosen

  // A key written twice: the file cannot be read, so there is no map.
  write(cable(115200).replace('name: cable', 'name: cable\nname: again'))
  await again.click()
  await expect(page.getByText('There is no map yet')).toBeVisible()
  await expect(counts).toContainText('1 errors')
  await page.screenshot({ path: `${pictures}real-broken-file.png` })
  console.log(`broken file: ${(await page.locator('[data-finding]').allInnerTexts()).join(' | ').replaceAll('\n', ' ')}`)
  write(cable(115200))
  await again.click()
  await expect(page.locator('[data-part="gps"]')).toBeVisible()

  const empty = resolve(root, 'empty')
  cpSync(resolve(REPO, 'examples/arm'), empty, { recursive: true, filter: (from) => !from.endsWith('project.yaml') })
  await app.evaluate(({ dialog }, chosen) => {
    dialog.showOpenDialog = () => Promise.resolve({ canceled: false, filePaths: [chosen] })
  }, empty)
  await app.evaluate(({ Menu }) => {
    Menu.getApplicationMenu()?.getMenuItemById('open-folder')?.click()
  })
  await expect(page.locator('.problem')).toContainText('There is no project.yaml in the folder “empty”')
  await page.screenshot({ path: `${pictures}real-no-project.png` })
  expect(complaints).toEqual([])
  await app.close()
})
