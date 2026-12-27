import { chmodSync, copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { delimiter, join, resolve } from 'node:path'
import { afterAll, describe, expect, it } from 'vitest'
import { findCore, findProgram, type Where } from '../../src/shell/find-program'
import { LIMITS, ProgramSource } from '../../src/shell/program-source'
import { recentFolders, remember } from '../../src/shell/recent'
import { fixtures, read } from '../fixtures'

const APP = resolve(__dirname, '../..')
const STAND_IN = join(APP, 'tests/stand-in/mechmesh.mjs')
const CACHE = resolve(APP, '../.cache/tmp') // never the temporary folder of the system
mkdirSync(CACHE, { recursive: true })
const root = mkdtempSync(join(CACHE, 'program-test-'))
afterAll(() => {
  rmSync(root, { recursive: true, force: true })
})

/** A project folder that tells the stand-in how to behave. */
function project(name: string, mode = 'ok', fixture = 'team'): string {
  const folder = join(root, name)
  mkdirSync(folder, { recursive: true })
  writeFileSync(join(folder, 'project.yaml'), 'format: 1\n')
  writeFileSync(join(folder, 'stand-in.json'), JSON.stringify({ fixture, mode }))
  return folder
}
const where = (env: NodeJS.ProcessEnv = {}): Where => ({ env: { ...process.env, MECHMESH_BIN: STAND_IN, MECHMESH_CORE: '', ...env }, beside: [] })
const source = (limits = LIMITS, env?: NodeJS.ProcessEnv) => new ProgramSource(where(env), APP, limits)
const fixture = (name: string) => {
  const f = fixtures.find((x) => x.name === name)
  if (!f) throw new Error(`no fixture ${name}`)
  return f
}

describe('ProgramSource', () => {
  it('gives the view and the findings of the program', async () => {
    const s = source()
    expect(await s.open(project('fine'))).toEqual(fixture('team').view)
    expect(await s.check()).toEqual(fixture('team').findings)
  })

  it('takes every fixture, so the check of the form fits the schemas', async () => {
    const s = source()
    for (const f of fixtures) expect(await s.open(project(`all-${f.name}`, 'ok', f.name))).toEqual(f.view)
  })

  it('gives the findings of one variant', async () => {
    const s = source()
    await s.open(project('variant', 'ok', 'broken-141-variant-sets-a-wrong-speed'))
    const all = await s.check()
    const variant = all.findings.find((f) => f.variant !== null)?.variant
    expect(variant).toBeTruthy()
    const some = await s.check(variant ?? '')
    expect(some.findings.length).toBeGreaterThan(0)
    expect(some.findings.every((f) => f.variant === variant)).toBe(true)
  })

  it('has nothing to check before a project is open', async () => {
    await expect(source().check()).rejects.toThrow('Open a project first.')
  })

  // Signs that a shell would read as something else.
  it('gives the folder to the program as one argument, without a shell', async () => {
    const folder = project('a b & c %PATH% $HOME ;d ^ ü (1)')
    await source().open(folder)
    const call = read(folder, 'stand-in-call.json') as { argv: string[]; cwd: string }
    expect(call.argv).toEqual(['view', '--core', resolve(APP, '../library'), folder])
    // The program does not start in the folder of the project: a stranger must not bring a core library.
    expect(call.cwd).toBe(join(APP, 'tests/stand-in'))
  })

  it.each([
    ['not-json', 'it is not JSON text in UTF-8'],
    ['not-utf8', 'it is not JSON text in UTF-8'],
    ['wrong-shape', 'it does not have the form system-view-1 (at “/parts”'],
    ['other-version', 'it has the form “system-view-2”, but this app reads “system-view-1”'],
    ['extra-key', 'it must hold a view and findings, may hold values and files, and nothing else'],
    ['wrong-values', 'it does not have the form values-1'],
    ['wrong-files', 'it does not have the form files-1'],
    ['fail', 'It said: mechmesh: the core library was not found'],
  ])('an answer of the kind %s gives a plain error', async (mode, words) => {
    const s = source()
    await expect(s.open(project(`bad-${mode}`, mode))).rejects.toThrow(words)
    await expect(s.check()).rejects.toThrow('Open a project first.')
  })

  it.each(['ok', 'old', 'values-only', 'files-only'])('accepts an answer of the kind %s, with and without values and files', async (mode) => {
    const s = source()
    expect(await s.open(project(mode, mode))).toEqual(fixture('team').view)
    expect(await s.check()).toEqual(fixture('team').findings)
  })

  it('still refuses another member beside values and files', async () => {
    await expect(source().open(project('values-files-extra', 'with-values-files-extra'))).rejects.toThrow('and nothing else')
  })

  it('a bad answer leaves the last good one', async () => {
    const s = source()
    const folder = project('later')
    await s.open(folder)
    project('later', 'wrong-shape')
    await expect(s.open(folder)).rejects.toThrow('does not have the form')
    expect(await s.check()).toEqual(fixture('team').findings)
  })

  const alive = (pid: number) => {
    try {
      process.kill(pid, 0)
      return true
    } catch {
      return false
    }
  }

  it('stops a program that does not answer', async () => {
    const folder = project('slow', 'slow')
    await expect(source({ ...LIMITS, milliseconds: 1500 }).open(folder)).rejects.toThrow('did not answer within 2 seconds')
    const { pid } = read(folder, 'stand-in-call.json') as { pid: number }
    await expect.poll(() => alive(pid)).toBe(false)
  })

  it('stops a program whose answer is too large', async () => {
    await expect(source({ ...LIMITS, bytes: 2 * 1024 * 1024 }).open(project('huge', 'huge'))).rejects.toThrow('larger than 2 MB')
  })

  it('a folder without a project.yaml is refused before anything is started', async () => {
    const folder = join(root, 'empty')
    mkdirSync(folder, { recursive: true })
    await expect(source().open(folder)).rejects.toThrow('There is no project.yaml in the folder “empty”')
    await expect(source().open(join(root, 'gone'))).rejects.toThrow('There is no folder “gone” any more.')
  })

  it('says so when there is no program', async () => {
    const s = source(LIMITS, { MECHMESH_BIN: join(root, 'nothing-here') })
    await expect(s.open(project('no-program'))).rejects.toThrow('there is no program there')
  })

  it('a file that is no program gives a plain error', async () => {
    const file = join(root, process.platform === 'win32' ? 'broken.exe' : 'broken')
    writeFileSync(file, 'this is no program')
    chmodSync(file, 0o755)
    await expect(source(LIMITS, { MECHMESH_BIN: file }).open(project('broken-program'))).rejects.toThrow(/The mechmesh program (cannot be started|could not do its work|stopped unexpectedly)/)
  })

  it.skipIf(process.platform === 'win32')('starts a program of its own', async () => {
    const at = join(root, 'starter/tests/stand-in')
    mkdirSync(at, { recursive: true })
    for (const name of ['mechmesh', 'mechmesh.mjs']) copyFileSync(join(APP, 'tests/stand-in', name), join(at, name))
    chmodSync(join(at, 'mechmesh'), 0o755)
    // The copy has no fixtures beside it, so it says that the folder has no answer. That shows that it ran.
    await expect(source(LIMITS, { MECHMESH_BIN: join(at, 'mechmesh') }).open(project('own', 'fail'))).rejects.toThrow('It said: mechmesh:')
  })
})

describe('finding the program', () => {
  const name = process.platform === 'win32' ? 'mechmesh.exe' : 'mechmesh'
  const put = (folder: string) => {
    mkdirSync(join(root, folder), { recursive: true })
    const file = join(root, folder, name)
    writeFileSync(file, '')
    chmodSync(file, 0o755)
    return file
  }
  const beside = put('beside')
  const onPath = put('on-path')
  const named = put('named')
  const PATH = ['', 'relative', join(root, 'nothing'), join(root, 'on-path')].join(delimiter)
  const at = (env: NodeJS.ProcessEnv, folders: string[] = [join(root, 'beside')]) => findProgram({ env, beside: folders })

  it('takes MECHMESH_BIN first, then the one beside the app, then the PATH', () => {
    expect(at({ MECHMESH_BIN: named, PATH })).toMatchObject({ program: { file: named } })
    expect(at({ PATH })).toMatchObject({ program: { file: beside } })
    expect(at({ PATH }, [])).toMatchObject({ program: { file: onPath } })
    expect(at({ PATH: join(root, 'nothing') }, [])).toMatchObject({ problem: expect.stringContaining('was not found') as string })
  })

  it('does not fall back when MECHMESH_BIN is wrong', () => {
    expect(at({ MECHMESH_BIN: join(root, 'typo'), PATH })).toMatchObject({ problem: expect.stringContaining('typo') as string })
    expect(at({ MECHMESH_BIN: join(root, 'x.cmd'), PATH })).toMatchObject({ problem: expect.stringContaining('.cmd') as string })
  })

  it('takes the core library from MECHMESH_CORE, else beside the program, else from the repository', () => {
    const program = { file: named, args: [], env: {} }
    expect(findCore({ env: { MECHMESH_CORE: root }, beside: [] }, program, APP)).toBe(root)
    expect(findCore({ env: {}, beside: [] }, program, APP)).toBe(resolve(APP, '../library'))
    expect(findCore({ env: {}, beside: [] }, program, join(root, 'no/app'))).toBeNull()
    mkdirSync(join(root, 'named/library'), { recursive: true })
    writeFileSync(join(root, 'named/library/library.yaml'), '')
    expect(findCore({ env: {}, beside: [] }, program, APP)).toBe(join(root, 'named', 'library'))
  })
})

describe('the remembered folders', () => {
  const file = join(root, 'data', 'recent-folders.json')
  it('keeps the last five, the newest first', async () => {
    expect(await recentFolders(file)).toEqual([])
    for (const n of [1, 2, 3, 4, 5, 6, 2]) await remember(file, join(root, `p${n}`))
    expect(await recentFolders(file)).toEqual([2, 6, 5, 4, 3].map((n) => join(root, `p${n}`)))
  })
  it('takes a damaged list as empty', async () => {
    writeFileSync(file, '{"not": "a list"')
    expect(await recentFolders(file)).toEqual([])
    writeFileSync(file, JSON.stringify([1, 'relative', join(root, 'ok')]))
    expect(await recentFolders(file)).toEqual([join(root, 'ok')])
    expect(readFileSync(file, 'utf8')).toContain('relative')
  })
})
