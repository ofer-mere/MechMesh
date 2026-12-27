import { createHash } from 'node:crypto'
import { readFile } from 'node:fs/promises'
import { join, resolve } from 'node:path'
import type { WebContents } from 'electron'
import type { Answer as EditAnswer, NewAnswer, Patch, Result } from '../shared/edit.gen'
import type { Created, EditState, Fits, Library, Outcome, Outside } from '../shared/editing'
import type { Files } from '../shared/files.gen'
import * as checks from './answer-check.cjs'
import { start, type Ran } from './edit-run'
import { findCore, findProgram, type Where } from './find-program'
import type { FixtureSource } from './fixture-source'
import { History, type Direction } from './history'
import { LIMITS, type Limits, type OpenProject, type ProgramSource } from './program-source'

export interface EditTools {
  program: ProgramSource
  examples: FixtureSource
  /** What the window shows now. */
  shows: () => 'project' | 'example' | 'nothing'
  where: Where
  appFolder: string
  limits?: Limits
  history?: History
}

const LOOK_ONLY = 'This is a prepared example. It can only be looked at.'
const CHANGED = 'The file was changed outside. Earlier steps can no longer be undone here.'

/** Everything about changing a project, without a window: joinEdits gives it its channels. */
export class Edits {
  private readonly history: History
  private readonly limits: Limits
  /** The project and the files that the history fits. */
  private fitsTo = ''
  /** The folders with a writing program that has not ended yet. */
  private readonly writing = new Map<string, Promise<void>>()
  private lockedSeen: string | null = null
  /** The last reading or writing of each folder. The next one waits for it. */
  private readonly turns = new Map<string, Promise<unknown>>()

  constructor(private readonly tools: EditTools) {
    this.history = tools.history ?? new History()
    this.limits = tools.limits ?? LIMITS
  }

  /** Waits until no program writes into this folder. */
  async settled(folder: string) {
    await this.writing.get(resolve(folder))
  }

  /**
   * Reading and changing one project happen one after another, so that no view is made between the two files of an
   * edit, and no older view comes after a newer one. A program that outlived its time limit is not waited for: then
   * the call is refused.
   */
  reading<T>(folder: string, work: () => Promise<T>): Promise<T> {
    const at = resolve(folder)
    const next = (this.turns.get(at) ?? Promise.resolve()).then(() => {
      if (this.writing.has(at)) throw new Error('The mechmesh program is still working on the last change of this project. Try again when it has ended.')
      return work()
    })
    this.turns.set(
      at,
      next.catch(() => undefined),
    )
    return next
  }

  state(): EditState {
    const shows = this.tools.shows()
    const project = shows === 'project' ? this.tools.program.project() : null
    if (!project?.files) {
      const why = shows === 'example' ? LOOK_ONLY : shows === 'nothing' ? 'No project is open.' : 'This mechmesh program cannot change projects.'
      return { editable: false, why, values: null, undo: null, redo: null }
    }
    this.sync(project)
    return { editable: true, why: null, values: project.values, ...this.history.titles() }
  }

  /** `request` is what the page sent: `{ops}` and nothing else. It never names a folder, `made_for` or `take_back`. */
  apply(request: unknown): Promise<Outcome> {
    const only = typeof request === 'object' && request !== null && Object.keys(request).join() === 'ops'
    const ops = only ? (request as { ops: unknown }).ops : undefined
    // The names of the operations are not looked at: the program checks them.
    if (!Array.isArray(ops) || ops.length === 0) return Promise.reject(new Error('This request is not allowed: it must hold a list of operations, and nothing else.'))
    return this.change({ ops: ops as unknown[] })
  }

  undo(): Promise<Outcome> {
    return this.back('undo')
  }

  redo(): Promise<Outcome> {
    return this.back('redo')
  }

  private back(direction: Direction): Promise<Outcome> {
    let patch: Patch
    try {
      this.sync(this.project())
      const step = this.history.peek(direction)
      if (!step) throw new Error(`There is nothing to ${direction}.`)
      patch = step.patch
    } catch (e) {
      return Promise.reject(e as Error)
    }
    return this.change({ take_back: patch }, direction)
  }

  private change(body: { ops: unknown[] } | { take_back: Patch }, direction?: Direction): Promise<Outcome> {
    let folder: string
    try {
      folder = this.project().folder
    } catch (e) {
      return Promise.reject(e as Error)
    }
    return this.reading(folder, () => this.changeNow(folder, body, direction))
  }

  private async changeNow(folder: string, body: { ops: unknown[] } | { take_back: Patch }, direction?: Direction): Promise<Outcome> {
    const project = this.project()
    if (project.folder !== folder) return { kind: 'stale', undo: null, redo: null }
    this.sync(project)
    const request = { form: 'edit-1', made_for: project.files.files, ...body }
    const ran = await this.run(['edit'], [folder, '--request', '-'], { input: JSON.stringify(request), writes: true })
    const answer = this.answer(ran, checks.edit_Answer) as EditAnswer
    if (this.tools.shows() !== 'project' || this.tools.program.project()?.folder !== folder) return { kind: 'stale', undo: null, redo: null }
    if ('error' in answer) {
      if (answer.error.code === 'busy') this.lockedSeen = folder
      const reread = answer.error.code === 'changed-since' ? await this.reread(folder) : null
      return { kind: 'refused', refusal: answer.error, reread, ...this.history.titles() }
    }
    const { title, names, notes, gone, patch, result } = answer.ok
    this.tools.program.update(result)
    let kept = true
    if (direction) this.history.moved(direction, patch)
    else kept = this.history.push(title, patch)
    this.fitsTo = key(this.project())
    return { kind: 'done', done: { title, names, notes, gone, result }, kept, ...this.history.titles() }
  }

  /** Looks whether somebody else changed the files. null: nobody did, or a program of ours is writing them now. */
  async outside(): Promise<Outside | null> {
    if (this.tools.shows() !== 'project') return null
    const open = this.tools.program.project()
    if (!open || this.writing.has(open.folder)) return null
    return this.reading(open.folder, () => this.outsideNow(open.folder))
  }

  private async outsideNow(folder: string): Promise<Outside | null> {
    const project = this.tools.program.project()
    if (!project?.files || project.folder !== folder) return null
    const now = await Promise.all(Object.entries(project.files.files).map(async ([name, was]) => (await fingerprint(join(project.folder, name))) === was))
    if (now.every(Boolean) || this.tools.program.project() !== project) return null
    const result = await this.reread(project.folder)
    return { result, message: CHANGED, ...this.history.titles() }
  }

  async breakLock(): Promise<string> {
    const { folder } = this.project()
    if (this.lockedSeen !== folder) throw new Error('A lock can only be removed after a change was refused because of it.')
    const ran = await this.reading(folder, () => this.run(['edit'], [folder, '--break-lock'], { writes: true }))
    if (ran.code !== 0) throw new Error(said(ran))
    this.lockedSeen = null
    return ran.stdout.toString('utf8').trim().slice(0, 600)
  }

  async library(): Promise<Library> {
    let ran: Ran
    if (this.tools.shows() === 'example') ran = { code: 0, stdout: await this.tools.examples.library(), stderr: '' }
    else ran = await this.run(['library'], [this.project().folder])
    const answer = this.answer(ran, checks.library) as { ok: Library } | { error: { text: string } }
    if ('error' in answer) throw new Error(answer.error.text)
    return answer.ok
  }

  async fits(port: unknown, without?: unknown): Promise<Fits> {
    // A word that begins with a minus would be read as an option.
    const word = (x: unknown) => {
      if (typeof x !== 'string' || x === '' || x.startsWith('-')) throw new Error('This is no name of a thing.')
      return x
    }
    const words = [word(port), ...(without === undefined ? [] : ['--without', word(without)])]
    const ran = await this.run(['fits'], [this.project().folder, ...words])
    const answer = this.answer(ran, checks.fits) as { ok: Fits } | { error: { text: string } }
    if ('error' in answer) throw new Error(answer.error.text)
    return answer.ok
  }

  /** `mechmesh new` in a folder that the person chose in the system's dialog. */
  async create(folder: string): Promise<Created> {
    const target = resolve(folder)
    const ran = await this.run(['new', '--json'], [target], { writes: true, core: false })
    const answer = this.answer(ran, checks.edit_NewAnswer) as NewAnswer
    if ('error' in answer) return { refused: answer.error.text }
    return { folder: target, notes: answer.ok.notes }
  }

  private project(): OpenProject & { files: Files } {
    const shows = this.tools.shows()
    const project = this.tools.program.project()
    if (shows !== 'project' || !project?.files) throw new Error(this.state().why ?? LOOK_ONLY)
    return project as OpenProject & { files: Files }
  }

  /** The history fits one state of one project. After another one was read, it is gone. */
  private sync(project: OpenProject) {
    if (key(project) === this.fitsTo) return
    this.history.clear()
    this.fitsTo = key(project)
  }

  private async reread(folder: string): Promise<Result> {
    const view = await this.tools.program.open(folder)
    const findings = await this.tools.program.check()
    this.history.clear()
    const { values, files } = this.project()
    this.fitsTo = key(this.project())
    return { view, findings, values: values ?? { form: 'values-1', complete: false, things: [] }, files }
  }

  private async run(command: string[], rest: string[], options: { input?: string; writes?: boolean; core?: boolean } = {}): Promise<Ran> {
    const { where, appFolder } = this.tools
    const found = findProgram(where)
    if ('problem' in found) throw new Error(found.problem)
    const core = options.core === false ? null : findCore(where, found.program, appFolder)
    const args = [...command, ...(core === null ? [] : ['--core', core]), ...rest]
    const writes = options.writes ?? false
    const running = start({ program: found.program, args, env: where.env, input: options.input, ...this.limits, writes })
    if (writes) {
      // The folder stays locked until the program is gone, also when we have stopped waiting for its answer.
      const folder = rest[0] ?? ''
      this.writing.set(
        folder,
        running.ended.then(() => void this.writing.delete(folder)),
      )
    }
    return running.answer
  }

  /** Reads an answer and checks its form. Nothing of the answer goes into a message: it holds the text of the user. */
  private answer(ran: Ran, check: checks.Check): unknown {
    if (ran.code !== 0 && ran.code !== 1) throw new Error(said(ran))
    let data: unknown
    try {
      data = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(ran.stdout))
    } catch {
      throw new Error(ran.code === 0 ? 'The answer of the mechmesh program cannot be used: it is not JSON text in UTF-8.' : said(ran))
    }
    if (!check(data)) throw new Error('The answer of the mechmesh program cannot be used: it does not have the form that this app reads.')
    return data
  }
}

const said = (ran: Ran) => (ran.stderr ? `The mechmesh program could not do its work. It said: ${ran.stderr}` : 'The mechmesh program stopped unexpectedly and said nothing.')

const key = (project: OpenProject) => JSON.stringify([project.folder, project.files?.files])

async function fingerprint(path: string): Promise<string | null> {
  try {
    return `sha256:${createHash('sha256').update(await readFile(path)).digest('hex')}`
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === 'ENOENT') return null
    return 'unreadable' // never equal to a fingerprint, so the project is read again and the reason is shown
  }
}

type Channel = <T>(channel: string, call: (sender: WebContents, ...args: unknown[]) => Promise<T> | T) => void

/** The channels between the page and the edits. `chooseFolder` shows the system's dialog; `added` allows the folder. */
export function joinEdits(answer: Channel, tools: EditTools, chooseFolder: (sender: WebContents) => Promise<string | null>, added: (folder: string) => void): Edits {
  const edits = new Edits(tools)
  answer('edit-state', () => edits.state())
  answer('edit', (_sender, request) => edits.apply(request))
  answer('undo', () => edits.undo())
  answer('redo', () => edits.redo())
  answer('edit-outside', () => edits.outside())
  answer('break-lock', () => edits.breakLock())
  answer('library', () => edits.library())
  answer('fits', (_sender, port, without) => edits.fits(port, without))
  answer('new-project', async (sender) => {
    const folder = await chooseFolder(sender)
    if (folder === null) return null
    const made = await edits.create(folder)
    if ('folder' in made) added(made.folder)
    return made
  })
  return edits
}
