// The signs on the map with the real mechmesh program: what it says in its state is what the map shows.
// The program is MECHMESH_REAL_BIN. Without it, or on Windows, where parts in Python do not run, this test is skipped.
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect as plain, test } from '@playwright/test'
import { APP, settled, start } from './open'
import { press, signOf } from './scene'

const REAL = process.env['MECHMESH_REAL_BIN']
test.skip(REAL === undefined || process.platform === 'win32', 'This needs the real mechmesh program in MECHMESH_REAL_BIN, and Linux.')
const expect = plain.configure({ timeout: 30_000 })
test.setTimeout(120_000)

test('the real engine says that a part crashed and that a plug is out, and the map shows both', async () => {
  const REPO = resolve(APP, '..')
  const root = resolve(REPO, '.cache/tmp/signs-real')
  rmSync(root, { recursive: true, force: true })
  const folder = resolve(root, 'project')
  const data = resolve(root, 'app-data')
  mkdirSync(data, { recursive: true })
  cpSync(resolve(REPO, 'examples/first-run-python'), folder, { recursive: true })
  const file = resolve(folder, 'project.yaml')
  const change = (text: string, from: string, to: string) => {
    if (!text.includes(from)) throw new Error(`The example does not hold: ${from}`)
    return text.replace(from, to)
  }
  // The part writes each line to a file. The folder of that file does not exist, so it crashes at its first line.
  const crashing = change(readFileSync(file, 'utf8'), '{ type: mine/python-reader }', `{ type: mine/python-reader, settings: { copy_to: ${JSON.stringify(resolve(root, 'no-folder/lines.txt'))} } }`)
  writeFileSync(file, change(crashing, '{ duration: 10s }', '{ duration: 600s, events: [{ at: 1s, unplug: sensor.uart }, { at: 3s, restart: reader }, { at: 3s, plug_in: sensor.uart }] }'))

  const { app, page, complaints } = await start(folder, { MECHMESH_BIN: REAL ?? '', MECHMESH_USER_DATA: data, MECHMESH_CONFIG: resolve(root, 'config') })
  await settled(page)
  await app.evaluate(({ dialog }) => { dialog.showMessageBox = () => Promise.resolve({ response: 1, checkboxChecked: false }) })
  const READER = '.react-flow__node[data-id="part:reader"]'
  const PLUG = '[data-port="sensor.uart"]'
  await press(page, 'Run')
  await expect.poll(() => signOf(page, READER, '::after')).toMatch(/^✕ crashed at 0\.\d+ s$/)
  await expect.poll(() => signOf(page, PLUG, '::after')).toBe('⏏ pulled out')
  expect(await signOf(page, READER, '::after')).toMatch(/^✕ crashed at 0\.\d+ s$/)
  // At 3 s the plug is in and the part begins anew. It crashes again at the next line, so its sign has a new moment.
  await expect.poll(() => signOf(page, PLUG, '::after')).toBe('')
  await expect.poll(() => signOf(page, READER, '::after')).toMatch(/^✕ crashed at 3\.\d+ s$/)
  expect(complaints).toEqual([])
  await app.close()
})
