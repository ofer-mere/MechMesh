import { mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { countLine } from '../../src/map/words'
import { fixtures } from '../fixtures'
import { APP, pictures, settled, start } from './open'

const fixture = (name: string) => {
  const f = fixtures.find((x) => x.name === name)
  if (!f) throw new Error(`no fixture ${name}`)
  return f
}

/** Folders of one test: projects for the stand-in, and a data folder of its own for the app. */
function ground(name: string) {
  const root = resolve(APP, '../.cache/tmp/window', name)
  rmSync(root, { recursive: true, force: true })
  const data = resolve(root, 'app-data')
  mkdirSync(data, { recursive: true })
  const project = (folder: string, shows: string, mode = 'ok') => {
    const path = resolve(root, folder)
    mkdirSync(path, { recursive: true })
    writeFileSync(resolve(path, 'project.yaml'), 'format: 1\n')
    writeFileSync(resolve(path, 'stand-in.json'), JSON.stringify({ fixture: shows, mode }))
    return path
  }
  return { env: { MECHMESH_USER_DATA: data }, project }
}

/** The folder dialog of the system cannot be clicked by a test, so it answers by itself. null: closed. */
const dialogAnswers = (app: ElectronApplication, folder: string | null) =>
  app.evaluate(({ dialog }, chosen) => {
    dialog.showOpenDialog = () => Promise.resolve({ canceled: chosen === null, filePaths: chosen === null ? [] : [chosen] })
  }, folder)

const clickMenuNow = (app: ElectronApplication, id: string) =>
  app.evaluate(({ Menu }, item) => {
    Menu.getApplicationMenu()?.getMenuItemById(item)?.click()
  }, id)

/** A menu entry does nothing while a check is still running, so wait until the last one is over. */
async function clickMenu(app: ElectronApplication, id: string, page?: Page) {
  if (page) await expect(page.getByText('Checking…')).toHaveCount(0)
  await clickMenuNow(app, id)
}

const open = (page: Page) => page.getByRole('button', { name: 'Open a project folder…' })
const counts = (page: Page) => page.getByTestId('counts')
const countsOf = (name: string) => countLine(fixture(name).findings.counts)

test('open a folder, check again, and find it on the first page next time', async () => {
  const { env, project } = ground('open')
  const folder = project('my rover & co', 'ground-robot')
  let { app, page, complaints } = await start(undefined, env)
  await expect(open(page)).toBeEnabled()
  await expect(page.getByText('Opened before')).toHaveCount(0)

  await dialogAnswers(app, null) // closed without a choice: nothing happens
  await open(page).click()
  await expect(page.locator('.start')).toBeVisible()
  await expect(page.getByRole('alert')).toHaveCount(0)

  await dialogAnswers(app, folder)
  await open(page).click()
  await settled(page)
  await expect(counts(page)).toHaveText(countsOf('ground-robot'))
  expect(await page.locator('[data-part]').count()).toBe(fixture('ground-robot').view.parts.filter((p) => p.inside === null).length)
  expect(await page.locator('[data-finding]').count()).toBe(fixture('ground-robot').findings.findings.length)
  await expect(page.locator('.bar .file')).toHaveText(folder)
  await expect(page.getByText(/^Checked at /)).toBeVisible()
  await page.screenshot({ path: `${pictures}folder-open.png` })

  // The project "changes": the next check finds something else. What was chosen stays chosen.
  await page.locator('[data-part="switch"] .head').click()
  project('my rover & co', 'ground-robot')
  await page.getByRole('button', { name: 'Check again' }).click()
  await expect(page.locator('.card h2')).toHaveText('switch')
  project('my rover & co', 'broken-09-baud-mismatch')
  await page.getByRole('button', { name: 'Check again' }).click()
  await expect(counts(page)).toHaveText(countsOf('broken-09-baud-mismatch'))
  await expect(page.locator('h1')).toHaveText(fixture('broken-09-baud-mismatch').view.project.name ?? '')
  await expect(page.locator('.card')).toHaveCount(0) // the chosen part is gone, so the card is too

  // A check that fails: the reason is said, and the last map stays.
  project('my rover & co', 'ground-robot')
  await page.getByRole('button', { name: 'Check again' }).click()
  await expect(counts(page)).toHaveText(countsOf('ground-robot'))
  await page.getByRole('button', { name: 'Show everything' }).click()
  project('my rover & co', 'ground-robot', 'wrong-shape')
  await expect(page.getByRole('button', { name: 'Check again' })).toBeEnabled() // the check before is over
  await clickMenu(app, 'check-again', page)
  await expect(page.getByRole('alert')).toContainText('does not have the form system-view-1')
  await expect(page.getByRole('alert')).toContainText('What you see is from the last check.')
  await expect(counts(page)).toHaveText(countsOf('ground-robot'))
  await page.screenshot({ path: `${pictures}folder-check-failed.png` })
  await page.getByRole('alert').getByRole('button', { name: 'Close' }).click()
  await expect(page.getByRole('alert')).toHaveCount(0)

  await page.getByRole('button', { name: 'All projects' }).click()
  await expect(page.locator('[data-recent="my rover & co"]')).toBeVisible()
  expect(complaints).toEqual([])
  await app.close()

  // Next start: the folder is still there to choose.
  project('my rover & co', 'ground-robot')
  ;({ app, page, complaints } = await start(undefined, env))
  await page.screenshot({ path: `${pictures}start-with-recent.png` })
  await page.locator('[data-recent="my rover & co"]').click()
  await expect(counts(page)).toHaveText(countsOf('ground-robot'))
  expect(complaints).toEqual([])
  await app.close()
})

test('the menu opens a folder, also from an open project; a bad one is explained', async () => {
  const { env, project } = ground('menu')
  const { app, page, complaints } = await start(project('first', 'team'), env)
  await settled(page)
  await expect(counts(page)).toHaveText(countsOf('team'))

  await dialogAnswers(app, project('second', 'arm'))
  await clickMenu(app, 'open-folder', page)
  await expect(page.locator('h1')).toHaveText(fixture('arm').view.project.name ?? '')

  await dialogAnswers(app, resolve(APP, 'src')) // no project.yaml there
  await clickMenu(app, 'open-folder', page)
  await expect(page.getByRole('alert')).toContainText('There is no project.yaml in the folder “src”')
  await expect(page.locator('h1')).toHaveText(fixture('arm').view.project.name ?? '') // what was open stays

  await page.getByRole('button', { name: 'All projects' }).click()
  await dialogAnswers(app, project('third', 'team', 'fail'))
  await open(page).click()
  await expect(page.getByRole('alert')).toContainText('the core library was not found')
  await expect(page.locator('[data-recent]')).toHaveCount(2) // a folder that could not be opened is not remembered
  await page.screenshot({ path: `${pictures}start-error.png` })
  expect(complaints).toEqual([])
  await app.close()
})

test('a folder dropped on the window is opened; the page cannot name a folder itself', async () => {
  const { env, project } = ground('drop')
  const folder = project('dropped', 'arm')
  const { app, page, complaints } = await start(undefined, env)

  const refused = await page.evaluate(async (path) => {
    const bridge = (window as unknown as { mechmesh: { open(f: string): Promise<{ error?: string }>; droppedFolder(f: File): Promise<{ error?: string }> } }).mechmesh
    return [(await bridge.open(path)).error, (await bridge.droppedFolder(new File([], path))).error]
  }, folder)
  expect(refused).toEqual(['This folder was not chosen by you, so it is not opened.', 'Drop the folder of a project here, not a single file.'])

  const drop = async (path: string) => {
    const cdp = await page.context().newCDPSession(page)
    const data = { items: [], files: [path], dragOperationsMask: 1 }
    for (const type of ['dragEnter', 'dragOver', 'drop'] as const) await cdp.send('Input.dispatchDragEvent', { type, x: 500, y: 300, data })
    await cdp.detach()
  }
  await drop(resolve(folder, 'project.yaml'))
  await expect(page.getByRole('alert')).toContainText('not a single file')
  await drop(folder)
  await settled(page)
  await expect(counts(page)).toHaveText(countsOf('arm'))
  expect(page.url()).toBe('mechmesh://app/index.html')
  expect(complaints).toEqual([])
  await app.close()
})

test('without the program the first page says so, and the examples work', async () => {
  const { env } = ground('missing')
  const { app, page, complaints } = await start(undefined, { ...env, MECHMESH_BIN: resolve(APP, 'no-such-program') })
  await expect(page.getByText('Your own projects cannot be opened yet.')).toBeVisible()
  await expect(page.getByText('there is no program there')).toBeVisible()
  await expect(open(page)).toBeDisabled()
  await page.screenshot({ path: `${pictures}start-no-program.png` })
  await page.locator('[data-example="team"]').click()
  await expect(counts(page)).toHaveText(countsOf('team'))
  await expect(page.getByRole('button', { name: 'Check again' })).toHaveCount(0)
  expect(complaints).toEqual([])
  await app.close()
})
