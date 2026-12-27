import { execFile, type ChildProcess, type ExecException } from 'node:child_process'
import { stat } from 'node:fs/promises'
import { basename, dirname, join, resolve } from 'node:path'
import type { Files } from '../shared/files.gen'
import type { Findings } from '../shared/findings.gen'
import type { SystemSource } from '../shared/source'
import type { SystemView } from '../shared/system-view.gen'
import type { Values } from '../shared/values.gen'
import * as fits from './answer-check.cjs'
import { findCore, findProgram, type Where } from './find-program'
import { onlyVariant } from './variant'

export interface Limits {
  /** How long the program may take. */
  milliseconds: number
  /** How large its answer may be. */
  bytes: number
}

/** The view of 300 parts is well under 1 MB, so this is room for a very large system. */
export const LIMITS: Limits = { milliseconds: 60_000, bytes: 64 * 1024 * 1024 }

/** What the program last said about the open project. `files` null: this program says nothing about them. */
export interface OpenProject {
  folder: string
  values: Values | null
  files: Files | null
}

/** One answer about a folder. */
export interface Read extends OpenProject {
  view: SystemView
  findings: Findings
}

/** Asks the `mechmesh` program about a project folder: `mechmesh view --core <library> <folder>`. */
export class ProgramSource implements SystemSource {
  private findings: Findings | null = null
  /** The programs that run. A new view that the page asked for ends the old one, but never one that an edit needs. */
  private readonly running = new Map<string, AbortController>()
  private last: OpenProject | null = null

  constructor(
    private readonly where: Where,
    /** The folder of the app itself. */
    private readonly appFolder: string,
    private readonly limits: Limits = LIMITS,
  ) {}

  async open(folder: string): Promise<SystemView> {
    const answer = await this.read(folder)
    this.take(answer)
    return answer.view
  }

  /**
   * Asks about a folder. What is open does not change: only `take` does that. `why`: the page wants to see it, or an
   * edit needs to know what became of it.
   */
  async read(folder: string, why: 'open' | 'again' = 'open'): Promise<Read> {
    const target = resolve(folder) // a full path, so it can never be read as an option
    // Before the first wait, so that of two readings always the newer one stays.
    const path = why === 'open' ? why : `${why} ${target}`
    this.running.get(path)?.abort()
    const running = new AbortController()
    this.running.set(path, running)
    try {
      await isProjectFolder(target)
      const { view, findings, values, files } = read(await this.run(target, running.signal))
      return { folder: target, view, findings, values: values ?? null, files: files ?? null }
    } finally {
      if (this.running.get(path) === running) this.running.delete(path)
    }
  }

  /** Makes this the open project. */
  take({ folder, findings, values, files }: Read) {
    this.findings = findings
    this.last = { folder, values, files }
  }

  project(): OpenProject | null {
    return this.last
  }

  /** An edit changed the open project: what `check` and `project` say must follow. */
  update(change: { findings?: Findings; values?: Values; files: Files }) {
    if (this.last === null) return
    if (change.findings) this.findings = change.findings
    this.last = { ...this.last, values: change.values ?? this.last.values, files: change.files }
  }

  check(variant?: string): Promise<Findings> {
    if (this.findings === null) return Promise.reject(new Error('Open a project first.'))
    return Promise.resolve(onlyVariant(this.findings, variant))
  }

  /** Ends every program that still runs. */
  stop() {
    for (const one of this.running.values()) one.abort()
  }

  private run(folder: string, signal: AbortSignal): Promise<Buffer> {
    const found = findProgram(this.where)
    if ('problem' in found) throw new Error(found.problem)
    const { program } = found
    const core = findCore(this.where, program, this.appFolder)
    const { milliseconds, bytes } = this.limits
    return new Promise((done, fail) => {
      // No shell: the folder is one argument, whatever signs its name holds.
      let child: ChildProcess
      try {
        child = execFile(
          program.file,
          [...program.args, 'view', ...(core === null ? [] : ['--core', core]), folder],
          {
            // Never the project folder: a stranger's project must not bring its own core library.
            cwd: dirname(program.args[0] ?? program.file),
            env: { ...this.where.env, ...program.env },
            encoding: 'buffer',
            timeout: milliseconds,
            maxBuffer: bytes,
            killSignal: 'SIGKILL',
            windowsHide: true,
            signal,
          },
          (error, stdout, stderr) => {
            if (error) fail(new Error(why(error, stderr.toString('utf8'), this.limits)))
            else done(stdout)
          },
        )
      } catch (e) {
        // Windows refuses some files at once, for example a file that is no program.
        fail(new Error(`The mechmesh program cannot be started (${(e as NodeJS.ErrnoException).code ?? 'unknown reason'}).`))
        return
      }
      child.stdin?.end()
    })
  }
}

async function isProjectFolder(folder: string) {
  const name = basename(folder) || folder
  const is = async (path: string) => stat(path).catch(() => null)
  if (!(await is(folder))?.isDirectory()) throw new Error(`There is no folder “${name}” any more.`)
  if (!(await is(join(folder, 'project.yaml')))?.isFile()) throw new Error(`There is no project.yaml in the folder “${name}”. Choose the folder that holds the project.yaml of your project.`)
}

/** What went wrong with the program, in words for people. */
function why(error: ExecException, said: string, { milliseconds, bytes }: Limits): string {
  if (error.code === 'ERR_CHILD_PROCESS_STDIO_MAXBUFFER') return `The answer of the mechmesh program is larger than ${Math.round(bytes / 1024 / 1024)} MB, so the app stopped it.`
  if (error.name === 'AbortError') return 'The check was stopped.'
  if (error.killed) return `The mechmesh program did not answer within ${Math.round(milliseconds / 1000)} seconds, so the app stopped it.`
  if (typeof error.code === 'string') return `The mechmesh program cannot be started (${error.code}).`
  const words = said.trim().slice(0, 600)
  return words ? `The mechmesh program could not do its work. It said: ${words}` : 'The mechmesh program stopped unexpectedly and said nothing.'
}

/** Reads the answer and checks its form, before anything of it is used. */
function read(bytes: Buffer): { view: SystemView; findings: Findings; values?: Values; files?: Files } {
  const bad = (what: string) => new Error(`The answer of the mechmesh program cannot be used: ${what}`)
  let data: unknown
  try {
    data = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes))
  } catch {
    throw bad('it is not JSON text in UTF-8.')
  }
  // `values` and `files` may stand beside them: a program that can edit sends them.
  const known = ['view', 'findings', 'values', 'files']
  if (typeof data !== 'object' || data === null || !['view', 'findings'].every((k) => Object.hasOwn(data, k)) || !Object.keys(data).every((k) => known.includes(k))) {
    throw bad('it must hold a view and findings, may hold values and files, and nothing else.')
  }
  const { view, findings, values, files } = data as Record<string, unknown>
  const parts = [[view, 'system-view-1', fits.view], [findings, 'findings-1', fits.findings], [values, 'values-1', fits.values], [files, 'files-1', fits.files]] as const
  for (const [part, form, check] of parts) {
    if (part === undefined) continue // only values and files can be missing: the two others were looked for above
    const has = (part as Record<string, unknown> | null)?.['form']
    if (typeof has === 'string' && has !== form) throw bad(`it has the form “${has.slice(0, 40)}”, but this app reads “${form}”. The app and the program do not have the same version.`)
    if (!check(part)) {
      const first = check.errors?.[0]
      throw bad(`it does not have the form ${form} (at “${first?.instancePath.slice(0, 120) || '/'}”: ${first?.message ?? 'not as it should be'}).`)
    }
  }
  return data as unknown as { view: SystemView; findings: Findings; values?: Values; files?: Files }
}
