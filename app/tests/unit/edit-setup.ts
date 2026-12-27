// What the tests of editing share: project folders for the stand-in, and the shell's side of editing without a window.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { joinEdits, type EditTools } from '../../src/shell/edit-ipc'
import type { Where } from '../../src/shell/find-program'
import { FixtureSource } from '../../src/shell/fixture-source'
import { LIMITS, ProgramSource } from '../../src/shell/program-source'

export const APP = resolve(__dirname, '../..')
export const STAND_IN = join(APP, 'tests/stand-in/mechmesh.mjs')
const CACHE = resolve(APP, '../.cache/tmp') // never the temporary folder of the system
mkdirSync(CACHE, { recursive: true })

export function ground(name: string) {
  const root = mkdtempSync(join(CACHE, `${name}-`))
  return {
    root,
    remove: () => {
      rmSync(root, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 })
    },
    /** A project folder that tells the stand-in how to behave. */
    project(folder: string, how: Record<string, unknown> = {}, yaml = 'format: 1\n'): string {
      const at = join(root, folder)
      mkdirSync(at, { recursive: true })
      if (!existsSync(join(at, 'project.yaml'))) writeFileSync(join(at, 'project.yaml'), yaml)
      writeFileSync(join(at, 'stand-in.json'), JSON.stringify({ fixture: 'team', ...how }))
      return at
    },
  }
}

export interface Call {
  argv: string[]
  cwd: string
  pid: number
  stdin: string
}
export const calls = (folder: string) =>
  readFileSync(join(folder, 'stand-in-calls.jsonl'), 'utf8')
    .trim()
    .split('\n')
    .map((line) => JSON.parse(line) as Call)

/** The shell's side of editing, with its channels as plain functions. */
export function shell(options: { bin?: string; milliseconds?: number; choose?: () => string | null } = {}) {
  const where: Where = { env: { ...process.env, MECHMESH_BIN: options.bin ?? STAND_IN, MECHMESH_CORE: '' }, beside: [] }
  const program = new ProgramSource(where, APP)
  const state: { shows: ReturnType<EditTools['shows']> } = { shows: 'nothing' }
  const channels = new Map<string, (...args: unknown[]) => unknown>()
  const added: string[] = []
  const edits = joinEdits(
    (channel, call) => {
      channels.set(channel, (...args) => call(null as never, ...args))
    },
    { program, examples: new FixtureSource(join(APP, 'fixtures')), shows: () => state.shows, where, appFolder: APP, limits: { ...LIMITS, milliseconds: options.milliseconds ?? LIMITS.milliseconds } },
    () => Promise.resolve(options.choose?.() ?? null),
    (folder) => added.push(folder),
  )
  const open = async (folder: string) => {
    const view = await program.open(folder)
    state.shows = 'project'
    return view
  }
  return { edits, program, channels, state, added, open }
}
