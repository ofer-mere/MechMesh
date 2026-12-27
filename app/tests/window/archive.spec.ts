// The unpacked archive, as a person gets it. scripts/test-archive.sh unpacks it and names the folder in MECHMESH_ARCHIVE.
import { execFileSync } from 'node:child_process'
import { mkdirSync, readdirSync, readFileSync, rmSync } from 'node:fs'
import { resolve } from 'node:path'
import { _electron, expect as plain, test } from '@playwright/test'
import { APP, pictures, settled } from './open'

const HOME = process.env['MECHMESH_ARCHIVE'] ?? ''
test.skip(HOME === '', 'No archive is named in MECHMESH_ARCHIVE.')
const expect = plain.configure({ timeout: 30_000 })
test.describe.configure({ timeout: 120_000 })

test('the archive: the app starts, finds its own program, and runs the examples to their end', async () => {
  const data = resolve(APP, '../.cache/tmp/archive-data')
  rmSync(data, { recursive: true, force: true })
  mkdirSync(data, { recursive: true })
  mkdirSync(pictures, { recursive: true })
  // No name of a program, a library or a folder of ours: the archive must be enough. Its own folder is not the current one.
  const env = Object.fromEntries(Object.entries<string | undefined>({ ...process.env, MECHMESH_USER_DATA: data, MECHMESH_CONFIG: resolve(data, 'config') }).filter((e): e is [string, string] => e[1] !== undefined && !['MECHMESH_BIN', 'MECHMESH_CORE', 'ELECTRON_RUN_AS_NODE'].includes(e[0])))
  const extra = (process.env['MECHMESH_TEST_ARGS'] ?? '').split(' ').filter(Boolean)
  const app = await _electron.launch({ executablePath: resolve(HOME, 'mechmesh-app'), cwd: data, env, args: [...extra, `--user-data-dir=${data}`] })
  const page = await app.firstWindow()
  const button = (name: string) => page.locator('.run-bar').getByRole('button', { name, exact: true })
  expect(await app.evaluate(({ app: a }) => a.isPackaged)).toBe(true)

  // The prepared examples are there, and the one that runs is that of the archive.
  await expect(page.locator('.start li').first()).toBeVisible()
  await expect(page.locator('.runnable .path')).toHaveText(resolve(HOME, 'examples/first-run'))
  await page.locator('[data-runnable="first-run"]').click()
  await settled(page)
  await page.locator('[data-label="link:cable"]').click()
  await page.getByLabel('As fast as possible').check()
  await button('Run').click()
  await expect(page.getByTestId('phase')).toHaveText('Ended. Passed')
  await expect(page.locator('[data-row="sent"]').last()).toContainText('hello')
  await page.screenshot({ path: `${pictures}archive.png` })

  // The recording is the one that the program makes on the command line.
  const [run = ''] = readdirSync(resolve(data, 'runs'))
  const program = resolve(HOME, 'mechmesh')
  const run2 = resolve(data, 'plain')
  execFileSync(program, ['run', resolve(HOME, 'examples/first-run'), '--out', run2], { cwd: data, env })
  execFileSync(program, ['compare', resolve(data, 'runs', run), run2], { cwd: data, env })
  expect(readFileSync(resolve(data, 'runs', run, 'recording.jsonl'), 'utf8')).toBe(readFileSync(resolve(run2, 'recording.jsonl'), 'utf8'))

  // A part in Python finds its helper in the archive.
  execFileSync(program, ['trust', '--yes', resolve(HOME, 'examples/first-run-python')], { cwd: data, env })
  execFileSync(program, ['run', resolve(HOME, 'examples/first-run-python')], { cwd: data, env })
  await app.close()
})
