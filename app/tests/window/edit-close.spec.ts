// An edit that is running when the app is closed goes on to its end: to stop it in the middle could leave a lock, or
// one of two files written. The page sends the edit through the bridge; nothing on the screen can do that yet.
import { existsSync, mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect, test } from '@playwright/test'
import { APP, start } from './open'

test('closing the window does not end a running edit', async () => {
  const root = resolve(APP, '../.cache/tmp/edit-close')
  rmSync(root, { recursive: true, force: true })
  const folder = resolve(root, 'project')
  mkdirSync(folder, { recursive: true })
  writeFileSync(resolve(folder, 'project.yaml'), 'format: 1\n')
  writeFileSync(resolve(folder, 'stand-in.json'), JSON.stringify({ fixture: 'team', edit: 'slow', delay: 15_000 }))
  const ended = resolve(folder, 'stand-in-ended')
  const { app, page } = await start(folder, { MECHMESH_USER_DATA: resolve(root, 'app-data') })
  await page.evaluate('void window.mechmesh.edit.apply([{ set: {} }])')
  await expect.poll(() => existsSync(resolve(folder, 'stand-in-calls.jsonl'))).toBe(true)

  // Not app.close(): that one waits for the pipes of the children too.
  const main = await app.evaluate(() => process.pid)
  const alive = (pid: number) => {
    try {
      process.kill(pid, 0)
      return true
    } catch {
      return false
    }
  }
  await app.evaluate(({ BrowserWindow }) => {
    setTimeout(() => BrowserWindow.getAllWindows()[0]?.close(), 100)
  })
  await expect.poll(() => alive(main), { timeout: 10_000 }).toBe(false)
  expect(existsSync(ended), 'the edit still runs when the app is gone').toBe(false)
  await expect.poll(() => existsSync(ended), { timeout: 40_000 }).toBe(true)
})
