// What the tests of editing share: project folders for the stand-in, and the shell's side of editing without a window.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import type { EditBridge } from '../../src/shared/editing'
import type { Answer, Bridge } from '../../src/shared/source'
import { answerOf } from '../../src/shell/answer-of'
import { joinEdits } from '../../src/shell/edit-ipc'
import type { Where } from '../../src/shell/find-program'
import { FixtureSource } from '../../src/shell/fixture-source'
import type { History } from '../../src/shell/history'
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
export function shell(options: { bin?: string; milliseconds?: number; bytes?: number; choose?: () => string | null; history?: History } = {}) {
  const where: Where = { env: { ...process.env, MECHMESH_BIN: options.bin ?? STAND_IN, MECHMESH_CORE: '' }, beside: [] }
  const program = new ProgramSource(where, APP)
  const channels = new Map<string, (...args: unknown[]) => unknown>()
  const added: string[] = []
  const all = joinEdits(
    (channel, call) => {
      channels.set(channel, (...args) => call(null as never, ...args))
    },
    { program, examples: new FixtureSource(join(APP, 'fixtures')), where, appFolder: APP, history: options.history, limits: { milliseconds: options.milliseconds ?? LIMITS.milliseconds, bytes: options.bytes ?? LIMITS.bytes } },
    () => Promise.resolve(options.choose?.() ?? null),
    (folder) => added.push(folder),
  )
  /** As a page that always knows the number of the open project. */
  const now = () => all.state().project
  const edits = {
    all,
    state: () => all.state(),
    settled: (folder: string) => all.settled(folder),
    reading: <T>(folder: string, work: () => Promise<T>) => all.reading(folder, work),
    create: (folder: string) => all.create(folder),
    apply: (request: unknown, project: unknown = now()) => all.apply(request, project),
    undo: (project: unknown = now()) => all.undo(project),
    redo: (project: unknown = now()) => all.redo(project),
    late: (project: unknown = now()) => all.late(project),
    outside: (project: unknown = now()) => all.outside(project),
    breakLock: (project: unknown = now()) => all.breakLock(project),
    library: (project: unknown = now()) => all.library(project),
    fits: (port: unknown, without?: unknown, project: unknown = now()) => all.fits(port, without, project),
  }
  return { edits, program, channels, added, open: (folder: string) => all.open(folder) }
}

export type Shell = ReturnType<typeof shell>

/**
 * The page's bridge, with the shell behind it and no window. `hold` keeps back the next answer of one channel on its
 * way to the page: the shell has done the work already. `seen` holds what was asked, in the order of start and end.
 */
export function bridgeTo(s: Shell) {
  const seen: string[] = []
  const hold = new Map<string, Promise<void>>()
  const ask = async <T>(channel: string, call: () => unknown): Promise<Answer<T>> => {
    seen.push(`${channel}>`)
    const held = hold.get(channel)
    hold.delete(channel)
    try {
      const value = (await call()) as T
      await held
      return { ok: value }
    } catch (e) {
      return answerOf(e)
    } finally {
      seen.push(`<${channel}`)
    }
  }
  const to = <T>(channel: string, ...args: unknown[]) => ask<T>(channel, () => s.channels.get(channel)?.(...args))
  const edit: EditBridge = {
    state: () => to('edit-state'),
    apply: (ops, project, answers) => to('edit', answers === undefined ? { ops } : { ops, answers }, project),
    undo: (project) => to('undo', project),
    redo: (project) => to('redo', project),
    late: (project) => to('edit-late', project),
    outside: (project) => to('edit-outside', project),
    breakLock: (project) => to('break-lock', project),
    library: (project) => to('library', project),
    fits: (port, without, project) => to('fits', port, without, project),
    newProject: () => to('new-project'),
    closed: () => to('project-closed'),
    report: () => Promise.resolve({ ok: undefined }),
    onClosing: () => () => undefined,
  }
  const bridge = {
    edit,
    open: (folder: string) => ask('open', () => s.open(folder)),
    check: () => ask('check', () => s.program.check()),
    startPage: () => ask('start-page', () => ({ examples: [], runnable: [], recent: [], noProgram: null })),
  } as unknown as Bridge
  Object.assign(globalThis, { window: { mechmesh: bridge } })
  return { ...s, seen, hold }
}
