// Closing the window drops no change in silence, and never ends a program that writes: to stop it in the middle could
// leave a lock, or one of two files written. The page sends the edits through the bridge.
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect, test, type ElectronApplication, type Page } from '@playwright/test'
import { APP, start } from './open'

const alive = (pid: number) => {
  try {
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}
const lines = (file: string, word: string) => (existsSync(file) ? readFileSync(file, 'utf8').split('\n').filter((l) => l.includes(word)).length : 0)

async function opened(name: string, delay: number) {
  const root = resolve(APP, `../.cache/tmp/${name}`)
  rmSync(root, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 })
  const folder = resolve(root, 'project')
  mkdirSync(folder, { recursive: true })
  writeFileSync(resolve(folder, 'project.yaml'), 'format: 1\n')
  writeFileSync(resolve(folder, 'stand-in.json'), JSON.stringify({ fixture: 'team', edit: 'slow', delay }))
  const { app, page } = await start(folder, { MECHMESH_USER_DATA: resolve(root, 'app-data') })
  return { folder, app, page, main: await app.evaluate(() => process.pid) }
}
const send = (page: Page, count: number) =>
  page.evaluate(`window.mechmesh.edit.state().then(({ ok }) => { for (let i = 0; i < ${count}; i++) void window.mechmesh.edit.apply([{ set: {} }], ok.project) })`)
// Not app.close(): that one waits for the pipes of the children too.
const close = (app: ElectronApplication, how: 'close' | 'quit') =>
  app.evaluate(({ app: a, BrowserWindow }, by) => {
    setTimeout(() => {
      if (by === 'quit') a.quit()
      else BrowserWindow.getAllWindows()[0]?.close()
    }, 100)
  }, how)

for (const how of ['close', 'quit'] as const) {
  test(`three edits and ${how} at once: the window says that it waits, and all three are in the file`, async () => {
    const { folder, app, page, main } = await opened(`edit-${how}`, 1500)
    await send(page, 3)
    await close(app, how)
    await expect.poll(() => app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]?.getTitle())).toBe('MechMesh: 3 changes are still being saved')
    await expect.poll(() => alive(main), { timeout: 30_000 }).toBe(false)
    expect(lines(resolve(folder, 'project.yaml'), '# edit')).toBe(3)
  })
}

test('what only the page knows counts too: its number goes through the real bridge, and the window closes when it is 0', async () => {
  const { app, page, main } = await opened('edit-close-page', 100)
  // No part of the window sends edits yet, so this test takes the place of the store: the first answer counts.
  await page.addInitScript('window.count = { unfinished: 2, notMade: 0 }; window.asked = []; window.mechmesh.edit.onClosing((saving) => { window.asked.push(saving); return window.count })')
  await page.reload()
  await page.waitForSelector('.start li, .app')
  await close(app, 'close')
  await expect.poll(() => app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]?.getTitle())).toBe('MechMesh: 2 changes are still being saved')
  expect(alive(main)).toBe(true)
  // One change was not made: the window stays, and the page is told.
  await page.evaluate('window.count = { unfinished: 0, notMade: 1 }; void window.mechmesh.edit.report(window.count)')
  await expect.poll(() => page.evaluate('window.asked.at(-1)')).toBe(null)
  expect(await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0]?.getTitle())).toBe('MechMesh')
  const before = await page.evaluate<number>('window.count = { unfinished: 1, notMade: 1 }; window.asked.length')
  await close(app, 'close')
  await expect.poll(() => page.evaluate('window.asked.length')).toBeGreaterThan(before)
  expect(alive(main)).toBe(true)
  await page.evaluate('window.count = { unfinished: 0, notMade: 1 }; void window.mechmesh.edit.report(window.count)').catch(() => undefined)
  await expect.poll(() => alive(main), { timeout: 10_000 }).toBe(false)
})

test('"Close anyway" closes, says what is lost, and does not end the edit that runs', async () => {
  const { folder, app, page, main } = await opened('edit-close-anyway', 20_000)
  // The person's answers: first Wait, then Close anyway. The question of the system cannot be clicked by a test.
  await app.evaluate(({ dialog }) => {
    const seen: unknown[] = []
    Object.assign(globalThis, { seen })
    dialog.showMessageBox = ((_window: unknown, options: object) => {
      seen.push(options)
      return Promise.resolve({ response: seen.length === 1 ? 0 : 1, checkboxChecked: false })
    }) as unknown as typeof dialog.showMessageBox
  })
  const seen = () => app.evaluate(() => (globalThis as unknown as { seen: { message: string; buttons: string[]; defaultId: number }[] }).seen)
  await send(page, 2)
  await expect.poll(() => lines(resolve(folder, 'stand-in-calls.jsonl'), '"--request"')).toBe(1)
  await close(app, 'close')
  await expect.poll(async () => (await seen()).length, { timeout: 15_000 }).toBe(1)
  expect((await seen())[0]).toMatchObject({ message: '2 changes were not saved. Close anyway?', buttons: ['Wait', 'Close anyway'], defaultId: 0 })
  expect(alive(main)).toBe(true) // the answer was Wait
  await close(app, 'close')
  await expect.poll(() => alive(main), { timeout: 10_000 }).toBe(false)
  const ended = resolve(folder, 'stand-in-ended')
  expect(existsSync(ended), 'the edit still runs when the app is gone').toBe(false)
  await expect.poll(() => existsSync(ended), { timeout: 40_000 }).toBe(true)
  expect(lines(resolve(folder, 'project.yaml'), '# edit')).toBe(1)
})
